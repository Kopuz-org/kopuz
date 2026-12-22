using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace Kopuz;

/// <summary>
/// Covers by key ("album:ID", "track:KEY", "artist:KEY", "playlist:ID", "catalog:ID", "station:ID", "account:ID"):
/// set <c>Art.Key</c> on an Image or ImageBrush and the daemon's bytes arrive there, DPI-scaled and byte-budget cached.
/// </summary>
public static class Art
{
    private const long MaxCacheBytes = 64 * 1024 * 1024;
    private const int MaxMissingEntries = 2048;
    private static readonly SemaphoreSlim Concurrency = new(8, 8);
    private static readonly Dictionary<string, LinkedListNode<(string Key, BitmapImage Image, long Bytes)>> Cache = new();
    private static readonly LinkedList<(string Key, BitmapImage Image, long Bytes)> Order = new();
    private static long _cacheBytes;
    private static readonly Dictionary<string, Task<BitmapImage?>> Pending = new();
    private static readonly HashSet<string> Missing = new();
    private static int _generation;

    private static readonly List<WeakReference<DependencyObject>> Targets = new();
    private static readonly ConditionalWeakTable<DependencyObject, object> RegisteredTargets = new();
    private static readonly ConditionalWeakTable<DependencyObject, CancellationTokenSource> TargetLoads = new();

    public static readonly DependencyProperty KeyProperty = DependencyProperty.RegisterAttached(
        "Key", typeof(string), typeof(Art), new PropertyMetadata(null, OnKeyChanged));

    public static readonly DependencyProperty SizeProperty = DependencyProperty.RegisterAttached(
        "Size", typeof(int), typeof(Art), new PropertyMetadata(168, OnSizeChanged));

    public static string? GetKey(DependencyObject target) => (string?)target.GetValue(KeyProperty);
    public static void SetKey(DependencyObject target, string? value) => target.SetValue(KeyProperty, value);
    public static int GetSize(DependencyObject target) => (int)target.GetValue(SizeProperty);
    public static void SetSize(DependencyObject target, int value) => target.SetValue(SizeProperty, value);

    private static string Key(string kind, ArtworkRef? artwork, string id) => $"{kind}@{artwork?.Version ?? 0}:{id}";
    public static string? For(TrackInfo? track) => track?.Artwork is null ? null : Key("track", track.Artwork, track.Key);
    public static string? For(AlbumInfo? album) => album?.Artwork is null ? null : Key("album", album.Artwork, album.Id);
    public static string? For(ArtistInfo? artist) => artist is null || artist.Key.Length == 0 || artist.Artwork is null ? null : Key("artist", artist.Artwork, artist.Key);
    public static string? For(PlaylistInfo? playlist) => playlist?.Artwork is null ? null : Key("playlist", playlist.Artwork, playlist.Id);
    public static string? For(CatalogItem? item) => item?.Artwork is null ? null : item.Track is { } track ? For(track) : Key("catalog", item.Artwork, item.Id);
    public static string? For(RadioStationInfo? station) => station?.Artwork is null ? null : Key("station", station.Artwork, station.Id);

    public static string? For(ArtworkRef? artwork)
    {
        if (artwork?.Target is not { } t) return null;
        return t.EntityCase switch
        {
            ArtworkTarget.EntityOneofCase.Track => Key("track", artwork, t.Track),
            ArtworkTarget.EntityOneofCase.Album => Key("album", artwork, t.Album),
            ArtworkTarget.EntityOneofCase.ArtistKey => Key("artist", artwork, t.ArtistKey),
            ArtworkTarget.EntityOneofCase.Playlist => Key("playlist", artwork, t.Playlist),
            ArtworkTarget.EntityOneofCase.Catalog => Key("catalog", artwork, t.Catalog),
            ArtworkTarget.EntityOneofCase.Station => Key("station", artwork, t.Station),
            ArtworkTarget.EntityOneofCase.Account => Key("account", artwork, t.Account),
            _ => null,
        };
    }

    public static void ClearMissing() => Missing.Clear();

    /// <summary>Invalidates cached covers matching a key prefix (or all covers when null) and reloads visible targets.</summary>
    public static void Clear(string? keyPrefix = null)
    {
        if (keyPrefix is null)
        {
            _generation++;
            Cache.Clear();
            Order.Clear();
            _cacheBytes = 0;
            Missing.Clear();
            Pending.Clear();
        }
        else
        {
            foreach (var entry in Cache.Keys.Where(k => k.Contains(keyPrefix, StringComparison.Ordinal)).ToList())
            {
                if (Cache.Remove(entry, out var node))
                {
                    _cacheBytes = Math.Max(0, _cacheBytes - node.Value.Bytes);
                    Order.Remove(node);
                }
            }
            Missing.RemoveWhere(k => k.Contains(keyPrefix, StringComparison.Ordinal));
            foreach (var entry in Pending.Keys.Where(k => k.Contains(keyPrefix, StringComparison.Ordinal)).ToList())
                Pending.Remove(entry);
        }

        Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
        var seen = new HashSet<DependencyObject>(ReferenceEqualityComparer.Instance);
        foreach (var weak in Targets.ToList())
        {
            if (weak.TryGetTarget(out var target) && seen.Add(target) && GetKey(target) is { Length: > 0 } key)
            {
                if (keyPrefix is not null && !key.Contains(keyPrefix, StringComparison.Ordinal)) continue;
                Apply(target, null);
                _ = LoadIntoAsync(target, key);
            }
        }
    }

    private static void OnSizeChanged(DependencyObject target, DependencyPropertyChangedEventArgs args)
    {
        if (GetKey(target) is { Length: > 0 } key) _ = LoadIntoAsync(target, key);
    }

    private static void OnKeyChanged(DependencyObject target, DependencyPropertyChangedEventArgs args)
    {
        CancelTargetLoad(target);
        Apply(target, null);
        if (!RegisteredTargets.TryGetValue(target, out _))
        {
            RegisteredTargets.Add(target, new object());
            if (Targets.Count > 4096) Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
            Targets.Add(new WeakReference<DependencyObject>(target));
            if (target is FrameworkElement fe)
                fe.Unloaded += OnTargetUnloaded;
        }
        if (args.NewValue is string { Length: > 0 } key) _ = LoadIntoAsync(target, key);
    }

    private static void OnTargetUnloaded(object sender, RoutedEventArgs args)
    {
        if (sender is DependencyObject target) CancelTargetLoad(target);
    }

    private static void CancelTargetLoad(DependencyObject target)
    {
        if (TargetLoads.TryGetValue(target, out var prev))
        {
            TargetLoads.Remove(target);
            try { prev.Cancel(); }
            catch (ObjectDisposedException) { }
            prev.Dispose();
        }
    }

    private static int PhysicalBucket(DependencyObject target)
    {
        var raw = Math.Max(32, GetSize(target));
        // Existing XAML uses 2x pixel hints like 80 for 40dp or 840 for 420dp; cap at reasonable physical size.
        var scale = (target as FrameworkElement)?.XamlRoot?.RasterizationScale ?? 1.0;
        var scaled = (int)Math.Ceiling(raw * Math.Min(scale, 1.5));
        return scaled switch
        {
            <= 96 => 96,
            <= 160 => 160,
            <= 320 => 320,
            <= 512 => 512,
            _ => 840,
        };
    }

    private static async Task LoadIntoAsync(DependencyObject target, string key)
    {
        CancelTargetLoad(target);
        CancellationTokenSource cts;
        try { cts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime); }
        catch (ObjectDisposedException) { return; }
        TargetLoads.AddOrUpdate(target, cts);
        try
        {
            var px = PhysicalBucket(target);
            var image = await LoadAsync(key, px, cts.Token);
            if (!cts.IsCancellationRequested && GetKey(target) == key) Apply(target, image);
        }
        catch (OperationCanceledException)
        {
        }
    }

    private static void Apply(DependencyObject target, ImageSource? source)
    {
        switch (target)
        {
            case Image image:
                image.Source = source;
                break;
            case ImageBrush brush:
                brush.ImageSource = source;
                break;
        }
    }

    public static Task<BitmapImage?> LoadAsync(string key, int size, CancellationToken callerToken = default)
    {
        var id = $"{key}@{size}";
        if (Cache.TryGetValue(id, out var node))
        {
            Order.Remove(node);
            Order.AddFirst(node);
            return Task.FromResult<BitmapImage?>(node.Value.Image);
        }
        if (Missing.Contains(id) || !Session.Daemon.Connected) return Task.FromResult<BitmapImage?>(null);
        if (Pending.TryGetValue(id, out var pending)) return pending;
        var load = ReadAsync(key, size, id, _generation, callerToken);
        if (!load.IsCompleted) Pending[id] = load;
        return load;
    }

    private static async Task<BitmapImage?> ReadAsync(string key, int size, string id, int generation, CancellationToken callerToken)
    {
        bool Stale() => generation != _generation;
        var acquired = false;
        try
        {
            if (Request(key, size) is not { } request) return null;
            using var linked = callerToken == default
                ? CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime)
                : CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime, callerToken);
            await Concurrency.WaitAsync(linked.Token);
            acquired = true;
            if (Stale() || linked.IsCancellationRequested) return null;

            using var response = Session.Daemon.Api.GetArtwork(request, cancellationToken: linked.Token);
            using var stream = new InMemoryRandomAccessStream();
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(linked.Token))
            {
                if (stream.Size + (ulong)chunk.Data.Length > 12 * 1024 * 1024) return null;
                var bytes = chunk.Data.Span.ToArray();
                await stream.WriteAsync(bytes.AsBuffer());
            }
            if (Stale()) return null;
            if (stream.Size == 0)
            {
                RememberMissing(id);
                return null;
            }
            stream.Seek(0);
            var image = new BitmapImage
            {
                DecodePixelWidth = size,
                DecodePixelType = DecodePixelType.Physical,
            };
            await image.SetSourceAsync(stream);
            if (Stale()) return null;
            var approxBytes = Math.Max(4096L, (long)Math.Max(size, image.PixelWidth) * Math.Max(size, image.PixelHeight) * 4L);
            var node = Order.AddFirst((id, image, approxBytes));
            Cache[id] = node;
            _cacheBytes += approxBytes;
            while (_cacheBytes > MaxCacheBytes && Order.Count > 24 && Order.Last is { } last)
            {
                _cacheBytes = Math.Max(0, _cacheBytes - last.Value.Bytes);
                Cache.Remove(last.Value.Key);
                Order.RemoveLast();
            }
            return image;
        }
        catch (RpcException error)
        {
            if (!Stale() && error.StatusCode is StatusCode.NotFound or StatusCode.InvalidArgument) RememberMissing(id);
            return null;
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException or COMException or ArgumentException)
        {
            return null;
        }
        finally
        {
            if (acquired) Concurrency.Release();
            if (!Stale()) Pending.Remove(id);
        }
    }

    private static void RememberMissing(string id)
    {
        if (Missing.Count >= MaxMissingEntries) Missing.Clear();
        Missing.Add(id);
    }

    private static ArtworkRequest? Request(string key, int size)
    {
        var split = key.IndexOf(':');
        if (split < 1) return null;
        var value = key[(split + 1)..];
        var kind = key[..split];
        if (kind.IndexOf('@') is var at and > 0) kind = kind[..at];
        var request = new ArtworkRequest { Hq = size > 320 };
        switch (kind)
        {
            case "track": request.Track = value; break;
            case "album": request.Album = value; break;
            case "artist": request.ArtistKey = value; break;
            case "playlist": request.Playlist = value; break;
            case "catalog": request.Catalog = value; break;
            case "station": request.Station = value; break;
            case "account": request.Account = value; break;
            default: return null;
        }
        return request;
    }
}
