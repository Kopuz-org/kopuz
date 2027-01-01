using Grpc.Core;
using Kopuz.V1;

namespace Kopuz;

/// <summary>Loads SponsorBlock segments for seek-bar markers when daemon-side skipping is enabled.</summary>
internal static class SponsorBlock
{
    private static string? _trackKey;
    private static List<SponsorSegments.Types.Segment> _segments = [];
    private static CancellationTokenSource? _fetch;
    private static bool _lastEnabled;

    public static event Action? SegmentsChanged;

    public static IReadOnlyList<SponsorSegments.Types.Segment> Segments => _segments;

    public static string? TrackKey => _trackKey;

    public static bool Enabled => Session.Config?.SkipSponsors == true;

    public static void SyncConfig()
    {
        var enabled = Enabled;
        if (enabled == _lastEnabled) return;
        _lastEnabled = enabled;
        if (!enabled)
        {
            var previous = Interlocked.Exchange(ref _fetch, null);
            try { previous?.Cancel(); } catch (ObjectDisposedException) { }
            _segments = [];
            SegmentsChanged?.Invoke();
        }
        else if (Session.Daemon.Track is { } track)
        {
            _ = LoadAsync(track);
        }
    }

    public static async Task LoadAsync(TrackInfo? track)
    {
        _lastEnabled = Enabled;
        var previous = Interlocked.Exchange(ref _fetch, null);
        try { previous?.Cancel(); } catch (ObjectDisposedException) { }
        _segments = [];
        _trackKey = track?.Key;
        SegmentsChanged?.Invoke();
        if (!Enabled || track is null || !Session.Daemon.Connected) return;

        var cts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _fetch = cts;
        try
        {
            var result = await Session.Daemon.Api.GetSponsorSegmentsAsync(new TrackRef { Key = track.Key }, cancellationToken: cts.Token);
            if (!cts.IsCancellationRequested && Enabled && _trackKey == track.Key)
            {
                _segments = MergeSegments(result.Items);
                SegmentsChanged?.Invoke();
            }
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
        finally
        {
            Interlocked.CompareExchange(ref _fetch, null, cts);
            cts.Dispose();
        }
    }

    private static List<SponsorSegments.Types.Segment> MergeSegments(IEnumerable<SponsorSegments.Types.Segment> items)
    {
        var ordered = items
            .Where(s => s.EndMs > s.StartMs + 250)
            .OrderBy(s => s.StartMs)
            .ThenByDescending(s => s.EndMs)
            .ToList();
        var merged = new List<SponsorSegments.Types.Segment>(ordered.Count);
        foreach (var seg in ordered)
        {
            if (merged.Count == 0 || seg.StartMs > merged[^1].EndMs)
            {
                merged.Add(new SponsorSegments.Types.Segment { StartMs = seg.StartMs, EndMs = seg.EndMs });
            }
            else if (seg.EndMs > merged[^1].EndMs)
            {
                merged[^1].EndMs = seg.EndMs;
            }
        }
        return merged;
    }
}
