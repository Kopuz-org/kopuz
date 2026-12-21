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
/// Covers by key ("album:ID", "track:KEY", "artist:KEY", "playlist:ID", "catalog:ID", "station:ID"):
/// set <c>Art.Key</c> on an Image or ImageBrush and the daemon's bytes arrive there, cached.
/// </summary>
public static class Art
{
    private const int CacheSize = 360;
    private static readonly Dictionary<string, LinkedListNode<(string Key, BitmapImage Image)>> Cache = new();
    private static readonly LinkedList<(string Key, BitmapImage Image)> Order = new();
    private static readonly Dictionary<string, Task<BitmapImage?>> Pending = new();
    private static readonly HashSet<string> Missing = new();
    /// <summary>Bumped by <see cref="Clear"/>; a load started before it may not write back into the cache.</summary>
    private static int _generation;
    /// <summary>Every image showing a cover, so <see cref="Clear"/> can read the covers they show again.</summary>
    private static readonly List<WeakReference<DependencyObject>> Targets = new();

    public static readonly DependencyProperty KeyProperty = DependencyProperty.RegisterAttached(
        "Key", typeof(string), typeof(Art), new PropertyMetadata(null, OnKeyChanged));

    public static readonly DependencyProperty SizeProperty = DependencyProperty.RegisterAttached(
        "Size", typeof(int), typeof(Art), new PropertyMetadata(256));

    public static string? GetKey(DependencyObject target) => (string?)target.GetValue(KeyProperty);
    public static void SetKey(DependencyObject target, string? value) => target.SetValue(KeyProperty, value);
    public static int GetSize(DependencyObject target) => (int)target.GetValue(SizeProperty);
    public static void SetSize(DependencyObject target, int value) => target.SetValue(SizeProperty, value);

    // The artwork version rides in the kind ("track@3:KEY"), so a changed cover is a new key and a new cache entry.
    private static string Key(string kind, ArtworkRef? artwork, string id) => $"{kind}@{artwork?.Version ?? 0}:{id}";
    public static string? For(TrackInfo? track) => track?.Artwork is null ? null : Key("track", track.Artwork, track.Key);
    public static string? For(AlbumInfo? album) => album?.Artwork is null ? null : Key("album", album.Artwork, album.Id);
    public static string? For(ArtistInfo? artist) => artist is null || artist.Key.Length == 0 ? null : Key("artist", artist.Artwork, artist.Key);
    public static string? For(PlaylistInfo? playlist) => playlist?.Artwork is null ? null : Key("playlist", playlist.Artwork, playlist.Id);
    public static string? For(CatalogItem? item) => item?.Artwork is null ? null : item.Track is { } track ? For(track) : Key("catalog", item.Artwork, item.Id);
    public static string? For(RadioStationInfo? station) => station?.Artwork is null ? null : Key("station", station.Artwork, station.Id);

    /// <summary>Forgets what is cached, so changed covers are read again.</summary>
    public static void Clear()
    {
        _generation++;
        Cache.Clear();
        Order.Clear();
        Missing.Clear();
        Pending.Clear();
        // Setting the same key again raises no change, so what is on screen is reloaded here.
        Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
        var seen = new HashSet<DependencyObject>(ReferenceEqualityComparer.Instance);
        foreach (var weak in Targets.ToList())
            if (weak.TryGetTarget(out var target) && seen.Add(target) && GetKey(target) is { Length: > 0 } key)
                _ = LoadIntoAsync(target, key);
    }

    private static void OnKeyChanged(DependencyObject target, DependencyPropertyChangedEventArgs args)
    {
        Apply(target, null);
        if (args.OldValue is null)
        {
            if (Targets.Count > 4096) Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
            Targets.Add(new WeakReference<DependencyObject>(target));
        }
        if (args.NewValue is string { Length: > 0 } key) _ = LoadIntoAsync(target, key);
    }

    private static async Task LoadIntoAsync(DependencyObject target, string key)
    {
        var size = GetSize(target);
        var image = await LoadAsync(key, size);
        if (image is not null && GetKey(target) == key) Apply(target, image);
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

    public static Task<BitmapImage?> LoadAsync(string key, int size)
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
        var load = ReadAsync(key, size, id, _generation);
        Pending[id] = load;
        return load;
    }

    private static async Task<BitmapImage?> ReadAsync(string key, int size, string id, int generation)
    {
        bool Stale() => generation != _generation;
        try
        {
            if (Request(key, size) is not { } request) return null;
            using var response = Session.Daemon.Api.GetArtwork(request, cancellationToken: Session.Lifetime);
            using var stream = new InMemoryRandomAccessStream();
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(Session.Lifetime))
            {
                if (stream.Size + (ulong)chunk.Data.Length > 12 * 1024 * 1024) return null;
                await stream.WriteAsync(chunk.Data.ToByteArray().AsBuffer());
            }
            if (Stale()) return null;
            if (stream.Size == 0)
            {
                Missing.Add(id);
                return null;
            }
            stream.Seek(0);
            var image = new BitmapImage { DecodePixelWidth = size, DecodePixelType = DecodePixelType.Logical };
            await image.SetSourceAsync(stream);
            if (Stale()) return null;
            var node = Order.AddFirst((id, image));
            Cache[id] = node;
            while (Order.Count > CacheSize && Order.Last is { } last)
            {
                Cache.Remove(last.Value.Key);
                Order.RemoveLast();
            }
            return image;
        }
        catch (RpcException error)
        {
            if (!Stale() && error.StatusCode is StatusCode.NotFound or StatusCode.InvalidArgument) Missing.Add(id);
            return null;
        }
        catch (Exception error) when (error is OperationCanceledException or System.Runtime.InteropServices.COMException)
        {
            return null;
        }
        finally
        {
            if (!Stale()) Pending.Remove(id);
        }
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
            default: return null;
        }
        return request;
    }
}
