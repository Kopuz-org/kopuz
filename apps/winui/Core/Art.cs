using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;

namespace Kopuz;

/// <summary>
/// Covers by key ("album:ID", "track:KEY", "artist:KEY", "playlist:ID", "catalog:ID", "station:ID", "account:ID"):
/// set <c>Art.Key</c> on an Image or ImageBrush and the daemon's bytes arrive there, cached with off-thread streaming.
/// </summary>
public static class Art
{
    private const long MaxCacheBytes = 48 * 1024 * 1024;
    private const int MinCacheEntries = 32;
    private const int MaxMissingEntries = 2048;
    private const int MaxBlurredEntries = 8;
    private static readonly SemaphoreSlim FetchGate = new(6, 6);
    private static readonly SemaphoreSlim DecodeGate = new(2, 2);
    private static readonly Dictionary<string, LinkedListNode<(string Key, BitmapImage Image, long Bytes)>> Cache = new(StringComparer.Ordinal);
    private static readonly LinkedList<(string Key, BitmapImage Image, long Bytes)> Order = new();
    private static long _cacheBytes;
    private static readonly Dictionary<string, Task<BitmapImage?>> Pending = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, CancellationTokenSource> InFlightCancels = new(StringComparer.Ordinal);
    private static readonly HashSet<string> Missing = new(StringComparer.Ordinal);
    /// <summary>Active target and caller counts per "key@size", so scrolled-past loads cancel before gRPC or decode.</summary>
    private static readonly Dictionary<string, int> WantedCounts = new(StringComparer.Ordinal);
    private static readonly ConditionalWeakTable<DependencyObject, ActiveTarget> TargetState = new();
    private static readonly List<WeakReference<DependencyObject>> Targets = new();
    private static readonly HashSet<DependencyObject> QueuedTargets = new(ReferenceEqualityComparer.Instance);
    private static readonly Dictionary<string, LinkedListNode<(string Key, WriteableBitmap Image)>> BlurredCache = new(StringComparer.Ordinal);
    private static readonly LinkedList<(string Key, WriteableBitmap Image)> BlurredOrder = new();
    private static bool _drainScheduled;
    private static int _generation;

    private sealed class ActiveTarget
    {
        public string? Id;
        public string? Key;
        public int Size;
        public int Attempt;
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

    /// <summary>Evicts least-recently-used cached covers down to <paramref name="maxBytes"/> (e.g., when hidden to tray).</summary>
    public static void Trim(long maxBytes)
    {
        while (_cacheBytes > maxBytes && Order.Last is { } last)
        {
            _cacheBytes = Math.Max(0, _cacheBytes - last.Value.Bytes);
            Cache.Remove(last.Value.Key);
            Order.RemoveLast();
        }
        if (maxBytes <= 16 * 1024 * 1024)
        {
            BlurredCache.Clear();
            BlurredOrder.Clear();
        }
        if (Targets.Count > 256) Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
    }

    /// <summary>Matches a versioned key ("album@7:abc@192") against an unversioned prefix ("album:abc") or substring.</summary>
    private static bool MatchesKey(string entry, string prefix)
    {
        if (entry.Contains(prefix, StringComparison.Ordinal)) return true;
        var colon = entry.IndexOf(':');
        if (colon <= 0) return false;
        var at = entry.IndexOf('@', 0, colon);
        if (at <= 0) return false;
        var normalized = string.Concat(entry.AsSpan(0, at), entry.AsSpan(colon));
        return normalized.Contains(prefix, StringComparison.Ordinal);
    }

    /// <summary>Invalidates cached covers matching a key prefix (or all covers when null) and reloads visible targets.</summary>
    public static void Clear(string? keyPrefix = null)
    {
        if (keyPrefix is null)
        {
            _generation++;
            CancelAllInFlight();
            Cache.Clear();
            Order.Clear();
            BlurredCache.Clear();
            BlurredOrder.Clear();
            _cacheBytes = 0;
            Missing.Clear();
            Pending.Clear();
            QueuedTargets.Clear();
        }
        else
        {
            foreach (var entry in Cache.Keys.Where(k => MatchesKey(k, keyPrefix)).ToList())
            {
                if (Cache.Remove(entry, out var node))
                {
                    _cacheBytes = Math.Max(0, _cacheBytes - node.Value.Bytes);
                    Order.Remove(node);
                }
            }
            foreach (var entry in BlurredCache.Keys.Where(k => MatchesKey(k, keyPrefix)).ToList())
            {
                if (BlurredCache.Remove(entry, out var node)) BlurredOrder.Remove(node);
            }
            Missing.RemoveWhere(k => MatchesKey(k, keyPrefix));
            foreach (var entry in Pending.Keys.Where(k => MatchesKey(k, keyPrefix)).ToList())
            {
                Pending.Remove(entry);
                CancelInFlight(entry);
            }
        }

        Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
        if (Session.WindowClosed) return;
        var seen = new HashSet<DependencyObject>(ReferenceEqualityComparer.Instance);
        foreach (var weak in Targets.ToList())
        {
            if (weak.TryGetTarget(out var target) && seen.Add(target) && GetKey(target) is { Length: > 0 } key)
            {
                if (target is FrameworkElement { IsLoaded: false }) continue;
                if (keyPrefix is not null && !MatchesKey(key, keyPrefix)) continue;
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
            if (Targets.Count > 512) Targets.RemoveAll(weak => !weak.TryGetTarget(out _));
            Targets.Add(new WeakReference<DependencyObject>(target));
            if (target is FrameworkElement fe)
            {
                fe.Unloaded += OnTargetUnloaded;
                fe.Loaded += OnTargetLoaded;
            }
        }

        state.Attempt++;
        if (string.IsNullOrEmpty(key))
        {
            state.Key = null;
            SetWanted(state, null);
            QueuedTargets.Remove(target);
            Apply(target, null);
            return;
        }

        var px = BucketSize(GetSize(target), ScaleFor(target));
        var id = $"{key}@{px}";

        // Zero-allocation synchronous cache hit fast path — no flicker, no async state machine during scrolling.
        if (Cache.TryGetValue(id, out var cached))
        {
            state.Key = key;
            state.Size = px;
            SetWanted(state, null);
            QueuedTargets.Remove(target);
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
            state.Key = key;
            state.Size = px;
            SetWanted(state, null);
            QueuedTargets.Remove(target);
            Apply(target, null);
            return;
        }

        Apply(target, null);
        state.Key = key;
        state.Size = px;
        SetWanted(state, id);

        // Coalesce cache misses at Low priority so rows recycled during fast scroll never start wasted gRPC loads.
        QueuedTargets.Add(target);
        ScheduleDrain(target);
    }

    private static void ScheduleDrain(DependencyObject target)
    {
        if (_drainScheduled) return;
        var queue = target.DispatcherQueue ?? Session.Window?.DispatcherQueue;
        if (queue is null)
        {
            DrainQueuedTargets();
            return;
        }
        _drainScheduled = true;
        if (!queue.TryEnqueue(DispatcherQueuePriority.Normal, DrainQueuedTargets))
        {
            _drainScheduled = false;
            DrainQueuedTargets();
        }
    }

    private static void DrainQueuedTargets()
    {
        _drainScheduled = false;
        if (QueuedTargets.Count == 0 || Session.WindowClosed)
        {
            QueuedTargets.Clear();
            return;
        }
        var batch = QueuedTargets.ToArray();
        QueuedTargets.Clear();
        foreach (var target in batch)
        {
            if (!TargetState.TryGetValue(target, out var state) || state.Id is not { } id || state.Key is not { } key)
                continue;
            if (Cache.TryGetValue(id, out var cached))
            {
                SetWanted(state, null);
                if (!ReferenceEquals(Order.First, cached))
                {
                    Order.Remove(cached);
                    Order.AddFirst(cached);
                }
                if (GetKey(target) == key) Apply(target, cached.Value.Image);
                continue;
            }
            if (Missing.Contains(id) || !Session.Daemon.Connected)
            {
                SetWanted(state, null);
                continue;
            }
            _ = LoadIntoAsync(target, state, state.Attempt, key, state.Size, id);
        }
    }

    private static void OnTargetLoaded(object sender, RoutedEventArgs args)
    {
        if (sender is DependencyObject target && GetKey(target) is { Length: > 0 } key)
            BindTarget(target, key);
    }

    private static void OnTargetUnloaded(object sender, RoutedEventArgs args)
    {
        if (sender is DependencyObject target)
        {
            QueuedTargets.Remove(target);
            if (TargetState.TryGetValue(target, out var state))
            {
                state.Attempt++;
                SetWanted(state, null);
            }
            // Release BitmapImage from offscreen/cached pages so GPU surfaces can be reclaimed once evicted.
            Apply(target, null);
        }
    }

    private static void IncrementWanted(string id) =>
        WantedCounts[id] = WantedCounts.TryGetValue(id, out var next) ? next + 1 : 1;

    private static void DecrementWanted(string id)
    {
        if (!WantedCounts.TryGetValue(id, out var count)) return;
        if (count <= 1)
        {
            WantedCounts.Remove(id);
            CancelInFlight(id);
        }
        else
        {
            WantedCounts[id] = count - 1;
        }
    }

    private static void SetWanted(ActiveTarget state, string? nextId)
    {
        var prev = state.Id;
        if (prev == nextId) return;
        if (prev is not null) DecrementWanted(prev);
        state.Id = nextId;
        if (nextId is not null) IncrementWanted(nextId);
    }

    private static bool IsWanted(string id) => WantedCounts.TryGetValue(id, out var count) && count > 0;

    private static void CancelInFlight(string id)
    {
        Pending.Remove(id);
        if (InFlightCancels.Remove(id, out var cts))
        {
            try { cts.Cancel(); }
            catch (ObjectDisposedException) { }
        }
    }

    private static void CancelAllInFlight()
    {
        foreach (var cts in InFlightCancels.Values)
        {
            try { cts.Cancel(); }
            catch (ObjectDisposedException) { }
        }
        InFlightCancels.Clear();
    }

    private static double ScaleFor(DependencyObject? target)
    {
        if (target is UIElement { XamlRoot.RasterizationScale: > 0 } element)
            return Math.Clamp(element.XamlRoot.RasterizationScale, 1.0, 2.0);
        if (Session.XamlRoot is { RasterizationScale: > 0 } root)
            return Math.Clamp(root.RasterizationScale, 1.0, 2.0);
        return 1.0;
    }

    /// <summary>XAML Art.Size values carry 2x physical pixel hints (80 for 40dp rows, 320 for 168dp tiles); scale to actual DPI.</summary>
    private static int BucketSize(int raw, double scale = 2.0)
    {
        var effective = raw <= 48 ? raw : (int)Math.Ceiling(raw * 0.5 * Math.Clamp(scale, 1.0, 2.0));
        return Math.Max(32, effective) switch
        {
            <= 48 => 48,
            <= 64 => 64,
            <= 96 => 96,
            <= 128 => 128,
            <= 192 => 192,
            <= 256 => 256,
            <= 320 => 320,
            <= 480 => 480,
            <= 640 => 640,
            _ => 840,
        };
    }

    private static async Task LoadIntoAsync(DependencyObject target, ActiveTarget state, int attempt, string key, int px, string id)
    {
        var image = await LoadCoreAsync(key, px, id, default);
        if (state.Attempt == attempt && state.Id == id)
        {
            SetWanted(state, null);
            if (GetKey(target) == key && image is not null && (target is not FrameworkElement fe || fe.IsLoaded))
                Apply(target, image);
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

    public static async Task<BitmapImage?> LoadAsync(string key, int size, CancellationToken callerToken = default)
    {
        var px = BucketSize(size, ScaleFor(null));
        var id = $"{key}@{px}";
        if (Cache.TryGetValue(id, out var node))
        {
            if (!ReferenceEquals(Order.First, node))
            {
                Order.Remove(node);
                Order.AddFirst(node);
            }
            return node.Value.Image;
        }
        if (Missing.Contains(id) || !Session.Daemon.Connected) return null;
        IncrementWanted(id);
        try { return await LoadCoreAsync(key, px, id, callerToken); }
        finally { DecrementWanted(id); }
    }

    /// <summary>Decodes and softly blurs a tiny cover thumbnail off-thread, avoiding per-frame AcrylicBrush blur inside ScrollViewers.</summary>
    public static async Task<WriteableBitmap?> LoadBlurredAsync(string key, int size = 48, int radius = 4, CancellationToken callerToken = default)
    {
        var cacheKey = $"{key}@{size}b{radius}";
        if (BlurredCache.TryGetValue(cacheKey, out var cached))
        {
            if (!ReferenceEquals(BlurredOrder.First, cached))
            {
                BlurredOrder.Remove(cached);
                BlurredOrder.AddFirst(cached);
            }
            return cached.Value.Image;
        }
        if (!Session.Daemon.Connected || Request(key, size) is not { } request) return null;
        var generation = _generation;
        try
        {
            using var linked = callerToken == default
                ? CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime)
                : CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime, callerToken);
            var (stream, _) = await FetchStreamOffThreadAsync(request, cacheKey, generation, checkWanted: false, linked.Token).ConfigureAwait(false);
            if (stream is null) return null;
            byte[] pixels;
            uint w, h;
            using (stream)
            {
                stream.Position = 0;
                using var ras = stream.AsRandomAccessStream();
                var decoder = await BitmapDecoder.CreateAsync(ras).AsTask(linked.Token).ConfigureAwait(false);
                w = (uint)Math.Max(16, size);
                h = (uint)Math.Max(16, size);
                var transform = new BitmapTransform
                {
                    ScaledWidth = w,
                    ScaledHeight = h,
                    InterpolationMode = BitmapInterpolationMode.Fant,
                };
                var data = await decoder.GetPixelDataAsync(
                    BitmapPixelFormat.Bgra8,
                    BitmapAlphaMode.Premultiplied,
                    transform,
                    ExifOrientationMode.IgnoreExifOrientation,
                    ColorManagementMode.DoNotColorManage).AsTask(linked.Token).ConfigureAwait(false);
                pixels = data.DetachPixelData();
                BoxBlurBgra(pixels, (int)w, (int)h, radius);
                BoxBlurBgra(pixels, (int)w, (int)h, radius);
            }
            if (generation != _generation || linked.IsCancellationRequested || Session.WindowClosed) return null;

            var tcs = new TaskCompletionSource<WriteableBitmap?>(TaskCreationOptions.RunContinuationsAsynchronously);
            var queue = Session.Window?.DispatcherQueue;
            if (queue is null || !queue.TryEnqueue(() =>
            {
                if (generation != _generation || Session.WindowClosed)
                {
                    tcs.SetResult(null);
                    return;
                }
                if (BlurredCache.TryGetValue(cacheKey, out var existing))
                {
                    tcs.SetResult(existing.Value.Image);
                    return;
                }
                var bmp = new WriteableBitmap((int)w, (int)h);
                using (var dst = bmp.PixelBuffer.AsStream())
                    dst.Write(pixels, 0, pixels.Length);
                bmp.Invalidate();
                var node = BlurredOrder.AddFirst((cacheKey, bmp));
                BlurredCache[cacheKey] = node;
                while (BlurredOrder.Count > MaxBlurredEntries && BlurredOrder.Last is { } last)
                {
                    BlurredCache.Remove(last.Value.Key);
                    BlurredOrder.RemoveLast();
                }
                tcs.SetResult(bmp);
            }))
            {
                return null;
            }
            return await tcs.Task;
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException or COMException or ArgumentException)
        {
            return null;
        }
    }

    private static void BoxBlurBgra(byte[] pixels, int width, int height, int radius)
    {
        if (radius <= 0 || width <= 1 || height <= 1) return;
        var temp = new byte[pixels.Length];
        var window = radius * 2 + 1;

        for (var y = 0; y < height; y++)
        {
            var row = y * width * 4;
            int sb = 0, sg = 0, sr = 0, sa = 0;
            for (var dx = -radius; dx <= radius; dx++)
            {
                var idx = row + Math.Clamp(dx, 0, width - 1) * 4;
                sb += pixels[idx];
                sg += pixels[idx + 1];
                sr += pixels[idx + 2];
                sa += pixels[idx + 3];
            }
            for (var x = 0; x < width; x++)
            {
                var dst = row + x * 4;
                temp[dst] = (byte)(sb / window);
                temp[dst + 1] = (byte)(sg / window);
                temp[dst + 2] = (byte)(sr / window);
                temp[dst + 3] = (byte)(sa / window);
                var remove = row + Math.Clamp(x - radius, 0, width - 1) * 4;
                var add = row + Math.Clamp(x + radius + 1, 0, width - 1) * 4;
                sb += pixels[add] - pixels[remove];
                sg += pixels[add + 1] - pixels[remove + 1];
                sr += pixels[add + 2] - pixels[remove + 2];
                sa += pixels[add + 3] - pixels[remove + 3];
            }
        }

        for (var x = 0; x < width; x++)
        {
            int sb = 0, sg = 0, sr = 0, sa = 0;
            for (var dy = -radius; dy <= radius; dy++)
            {
                var idx = (Math.Clamp(dy, 0, height - 1) * width + x) * 4;
                sb += temp[idx];
                sg += temp[idx + 1];
                sr += temp[idx + 2];
                sa += temp[idx + 3];
            }
            for (var y = 0; y < height; y++)
            {
                var dst = (y * width + x) * 4;
                pixels[dst] = (byte)(sb / window);
                pixels[dst + 1] = (byte)(sg / window);
                pixels[dst + 2] = (byte)(sr / window);
                pixels[dst + 3] = (byte)(sa / window);
                var remove = (Math.Clamp(y - radius, 0, height - 1) * width + x) * 4;
                var add = (Math.Clamp(y + radius + 1, 0, height - 1) * width + x) * 4;
                sb += temp[add] - temp[remove];
                sg += temp[add + 1] - temp[remove + 1];
                sr += temp[add + 2] - temp[remove + 2];
                sa += temp[add + 3] - temp[remove + 3];
            }
        }
    }

    private static Task<BitmapImage?> LoadCoreAsync(string key, int size, string id, CancellationToken callerToken)
    {
        if (Pending.TryGetValue(id, out var pending)) return pending;
        var load = ReadAsync(key, size, id, _generation, callerToken);
        if (!load.IsCompleted) Pending[id] = load;
        return load;
    }

    private static async Task<BitmapImage?> ReadAsync(string key, int size, string id, int generation, CancellationToken callerToken)
    {
        bool Stale() => generation != _generation || Session.WindowClosed;
        CancellationTokenSource? fetchCts = null;
        try
        {
            if (Request(key, size) is not { } request) return null;
            fetchCts = callerToken == default
                ? CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime)
                : CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime, callerToken);
            InFlightCancels[id] = fetchCts;

            // Stream bytes completely off the UI thread with zero extra copy.
            var (stream, notFound) = await FetchStreamOffThreadAsync(request, id, generation, checkWanted: true, fetchCts.Token);
            using (stream)
            {
                if (Stale()) return null;
                if (notFound)
                {
                    RememberMissing(id);
                    return null;
                }
                if (stream is null || stream.Length == 0) return null;
                if (!IsWanted(id)) return null;

                var decodeAcquired = false;
                try
                {
                    await DecodeGate.WaitAsync(fetchCts.Token);
                    decodeAcquired = true;
                    if (Stale() || !IsWanted(id)) return null;

                    stream.Position = 0;
                    using var ras = stream.AsRandomAccessStream();
                    var image = new BitmapImage
                    {
                        DecodePixelWidth = size,
                        DecodePixelType = DecodePixelType.Physical,
                    };
                    await image.SetSourceAsync(ras);
                    if (Stale()) return null;

                    var w = image.PixelWidth > 0 ? image.PixelWidth : size;
                    var h = image.PixelHeight > 0 ? image.PixelHeight : size;
                    var approxBytes = Math.Max(4096L, (long)w * h * 4L);
                    if (Cache.Remove(id, out var existing))
                    {
                        _cacheBytes = Math.Max(0, _cacheBytes - existing.Value.Bytes);
                        Order.Remove(existing);
                    }
                    var node = Order.AddFirst((id, image, approxBytes));
                    Cache[id] = node;
                    _cacheBytes += approxBytes;
                    while (_cacheBytes > MaxCacheBytes && Order.Count > MinCacheEntries && Order.Last is { } last)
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
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException or COMException or ArgumentException)
        {
            return null;
        }
        finally
        {
            if (fetchCts is not null)
            {
                var owned = InFlightCancels.TryGetValue(id, out var current) && ReferenceEquals(current, fetchCts);
                if (owned)
                {
                    InFlightCancels.Remove(id);
                    if (generation == _generation) Pending.Remove(id);
                }
                fetchCts.Dispose();
            }
            else if (generation == _generation)
            {
                Pending.Remove(id);
            }
        }
    }

    private static async Task<(MemoryStream? Stream, bool NotFound)> FetchStreamOffThreadAsync(
        ArtworkRequest request, string id, int generation, bool checkWanted, CancellationToken token)
    {
        var acquired = false;
        MemoryStream? buffer = null;
        try
        {
            await FetchGate.WaitAsync(token).ConfigureAwait(false);
            acquired = true;
            if (generation != _generation || token.IsCancellationRequested) return (null, false);
            if (checkWanted && !IsWantedSnapshot(id)) return (null, false);

            using var response = Session.Daemon.Api.GetArtwork(request, cancellationToken: token);
            buffer = new MemoryStream(16 * 1024);
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(token).ConfigureAwait(false))
            {
                if (buffer.Length + chunk.Data.Length > 12 * 1024 * 1024)
                {
                    buffer.Dispose();
                    return (null, false);
                }
                chunk.Data.WriteTo(buffer);
            }
            if (generation != _generation || token.IsCancellationRequested)
            {
                buffer.Dispose();
                return (null, false);
            }
            if (buffer.Length == 0)
            {
                buffer.Dispose();
                return (null, true);
            }
            var result = buffer;
            buffer = null;
            return (result, false);
        }
        catch (RpcException error)
        {
            buffer?.Dispose();
            return (null, generation == _generation && !token.IsCancellationRequested
                && error.StatusCode is StatusCode.NotFound or StatusCode.InvalidArgument);
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
            buffer?.Dispose();
            return (null, false);
        }
        catch
        {
            buffer?.Dispose();
            throw;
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
