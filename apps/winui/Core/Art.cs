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
/// set <c>Art.Key</c> on an Image or ImageBrush and the daemon's bytes arrive there, cached with off-thread streaming.
/// </summary>
public static class Art
{
    private const long MaxCacheBytes = 128 * 1024 * 1024;
    private const int MaxMissingEntries = 2048;
    private static readonly SemaphoreSlim FetchGate = new(6, 6);
    private static readonly SemaphoreSlim DecodeGate = new(2, 2);
    private static readonly Dictionary<string, LinkedListNode<(string Key, BitmapImage Image, long Bytes)>> Cache = new(StringComparer.Ordinal);
    private static readonly LinkedList<(string Key, BitmapImage Image, long Bytes)> Order = new();
    private static long _cacheBytes;
    private static readonly Dictionary<string, Task<BitmapImage?>> Pending = new(StringComparer.Ordinal);
    private static readonly HashSet<string> Missing = new(StringComparer.Ordinal);
    /// <summary>Active target counts per "key@size", so queued loads for scrolled-past rows bail out before hitting gRPC or decoding.</summary>
    private static readonly Dictionary<string, int> WantedCounts = new(StringComparer.Ordinal);
    private static readonly ConditionalWeakTable<DependencyObject, ActiveTarget> TargetState = new();
    private static readonly List<WeakReference<DependencyObject>> Targets = new();
    private static int _generation;

    private sealed class ActiveTarget
    {
        public string? Id;
    }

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
                BindTarget(target, key);
            }
        }
    }

    private static void OnSizeChanged(DependencyObject target, DependencyPropertyChangedEventArgs args)
    {
        if (GetKey(target) is { Length: > 0 } key) BindTarget(target, key);
    }

    private static void OnKeyChanged(DependencyObject target, DependencyPropertyChangedEventArgs args)
    {
        BindTarget(target, args.NewValue as string);
    }

    private static void BindTarget(DependencyObject target, string? key)
    {
        if (!TargetState.TryGetValue(target, out var state))
        {
            state = new ActiveTarget();
            TargetState.Add(target, state);
            if (Targets.Count > 4096) Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
            Targets.Add(new WeakReference<DependencyObject>(target));
            if (target is FrameworkElement fe)
                fe.Unloaded += OnTargetUnloaded;
        }

        if (string.IsNullOrEmpty(key))
        {
            SetWanted(state, null);
            Apply(target, null);
            return;
        }

        var px = BucketSize(GetSize(target));
        var id = $"{key}@{px}";

        // Zero-allocation synchronous cache hit fast path — no flicker, no async state machine during scrolling.
        if (Cache.TryGetValue(id, out var cached))
        {
            SetWanted(state, null);
            if (!ReferenceEquals(Order.First, cached))
            {
                Order.Remove(cached);
                Order.AddFirst(cached);
            }
            Apply(target, cached.Value.Image);
            return;
        }

        if (Missing.Contains(id) || !Session.Daemon.Connected)
        {
            SetWanted(state, null);
            Apply(target, null);
            return;
        }

        Apply(target, null);
        SetWanted(state, id);
        _ = LoadIntoAsync(target, state, key, px, id);
    }

    private static void OnTargetUnloaded(object sender, RoutedEventArgs args)
    {
        if (sender is DependencyObject target && TargetState.TryGetValue(target, out var state))
            SetWanted(state, null);
    }

    private static void SetWanted(ActiveTarget state, string? nextId)
    {
        var prev = state.Id;
        if (prev == nextId) return;
        if (prev is not null && WantedCounts.TryGetValue(prev, out var count))
        {
            if (count <= 1) WantedCounts.Remove(prev);
            else WantedCounts[prev] = count - 1;
        }
        state.Id = nextId;
        if (nextId is not null)
            WantedCounts[nextId] = WantedCounts.TryGetValue(nextId, out var next) ? next + 1 : 1;
    }

    private static bool IsWanted(string id) => WantedCounts.TryGetValue(id, out var count) && count > 0;

    /// <summary>XAML Art.Size values already carry 2x physical pixel hints (80 for 40dp rows, 320 for 168dp tiles, 464/840 for hero/NowPlaying).</summary>
    private static int BucketSize(int raw) => Math.Max(32, raw) switch
    {
        <= 96 => 96,
        <= 160 => 160,
        <= 320 => 320,
        <= 512 => 512,
        _ => 840,
    };

    private static async Task LoadIntoAsync(DependencyObject target, ActiveTarget state, string key, int px, string id)
    {
        var image = await LoadCoreAsync(key, px, id, checkWanted: true, default);
        if (state.Id == id)
        {
            SetWanted(state, null);
            if (GetKey(target) == key && image is not null) Apply(target, image);
        }
    }

    private static void Apply(DependencyObject target, ImageSource? source)
    {
        switch (target)
        {
            case Image image:
                if (!ReferenceEquals(image.Source, source)) image.Source = source;
                break;
            case ImageBrush brush:
                if (!ReferenceEquals(brush.ImageSource, source)) brush.ImageSource = source;
                break;
        }
    }

    public static Task<BitmapImage?> LoadAsync(string key, int size, CancellationToken callerToken = default)
    {
        var px = BucketSize(size);
        var id = $"{key}@{px}";
        if (Cache.TryGetValue(id, out var node))
        {
            if (!ReferenceEquals(Order.First, node))
            {
                Order.Remove(node);
                Order.AddFirst(node);
            }
            return Task.FromResult<BitmapImage?>(node.Value.Image);
        }
        if (Missing.Contains(id) || !Session.Daemon.Connected) return Task.FromResult<BitmapImage?>(null);
        return LoadCoreAsync(key, px, id, checkWanted: false, callerToken);
    }

    private static Task<BitmapImage?> LoadCoreAsync(string key, int size, string id, bool checkWanted, CancellationToken callerToken)
    {
        if (Pending.TryGetValue(id, out var pending)) return pending;
        var load = ReadAsync(key, size, id, _generation, checkWanted, callerToken);
        if (!load.IsCompleted) Pending[id] = load;
        return load;
    }

    private static async Task<BitmapImage?> ReadAsync(string key, int size, string id, int generation, bool checkWanted, CancellationToken callerToken)
    {
        bool Stale() => generation != _generation || Session.WindowClosed;
        try
        {
            if (Request(key, size) is not { } request) return null;

            // Stream bytes completely off the UI thread so chunk arrival never wakes or starves UI layout/scrolling.
            var (bytes, notFound) = await FetchBytesOffThreadAsync(request, id, generation, checkWanted, callerToken);
            if (Stale()) return null;
            if (notFound)
            {
                RememberMissing(id);
                return null;
            }
            if (bytes is null || bytes.Length == 0) return null;
            if (checkWanted && !IsWanted(id)) return null;

            var decodeAcquired = false;
            try
            {
                await DecodeGate.WaitAsync(Session.Lifetime);
                decodeAcquired = true;
                if (Stale() || (checkWanted && !IsWanted(id))) return null;

                using var stream = new InMemoryRandomAccessStream();
                await stream.WriteAsync(bytes.AsBuffer());
                stream.Seek(0);
                var image = new BitmapImage
                {
                    DecodePixelWidth = size,
                    DecodePixelType = DecodePixelType.Physical,
                };
                await image.SetSourceAsync(stream);
                if (Stale()) return null;

                var w = image.PixelWidth > 0 ? image.PixelWidth : size;
                var h = image.PixelHeight > 0 ? image.PixelHeight : size;
                var approxBytes = Math.Max(4096L, (long)w * h * 4L);
                var node = Order.AddFirst((id, image, approxBytes));
                Cache[id] = node;
                _cacheBytes += approxBytes;
                while (_cacheBytes > MaxCacheBytes && Order.Count > 48 && Order.Last is { } last)
                {
                    _cacheBytes = Math.Max(0, _cacheBytes - last.Value.Bytes);
                    Cache.Remove(last.Value.Key);
                    Order.RemoveLast();
                }
                return image;
            }
            finally
            {
                if (decodeAcquired) DecodeGate.Release();
            }
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException or COMException or ArgumentException)
        {
            return null;
        }
        finally
        {
            if (generation == _generation) Pending.Remove(id);
        }
    }

    private static async Task<(byte[]? Bytes, bool NotFound)> FetchBytesOffThreadAsync(
        ArtworkRequest request, string id, int generation, bool checkWanted, CancellationToken callerToken)
    {
        var acquired = false;
        try
        {
            using var linked = callerToken == default
                ? CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime)
                : CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime, callerToken);

            await FetchGate.WaitAsync(linked.Token).ConfigureAwait(false);
            acquired = true;
            if (generation != _generation || linked.IsCancellationRequested) return (null, false);
            if (checkWanted && !IsWantedSnapshot(id)) return (null, false);

            using var response = Session.Daemon.Api.GetArtwork(request, cancellationToken: linked.Token);
            using var buffer = new MemoryStream(16 * 1024);
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(linked.Token).ConfigureAwait(false))
            {
                if (buffer.Length + chunk.Data.Length > 12 * 1024 * 1024) return (null, false);
                chunk.Data.WriteTo(buffer);
            }
            if (generation != _generation) return (null, false);
            if (buffer.Length == 0) return (null, true);
            return (buffer.ToArray(), false);
        }
        catch (RpcException error)
        {
            return (null, generation == _generation && error.StatusCode is StatusCode.NotFound or StatusCode.InvalidArgument);
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
            return (null, false);
        }
        finally
        {
            if (acquired) FetchGate.Release();
        }
    }

    private static bool IsWantedSnapshot(string id)
    {
        // Fast non-locking peek: if scrolled past, skip gRPC; false positives are harmless and checked again on UI thread.
        try { return WantedCounts.TryGetValue(id, out var count) && count > 0; }
        catch { return true; }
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
