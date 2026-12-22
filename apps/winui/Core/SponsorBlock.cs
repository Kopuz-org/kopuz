using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>Opt-in SponsorBlock skipping for non-music segments on supported sources.</summary>
internal static class SponsorBlock
{
    private static readonly string FlagPath = Path.Combine(App.SettingsPath, "sponsorblock");

    private static string? _trackKey;
    private static List<SponsorSegments.Types.Segment> _segments = [];
    private static readonly HashSet<ulong> Skipped = [];
    /// <summary>Segments whose seek is in flight, so a tick does not send it twice before the first lands.</summary>
    private static readonly HashSet<ulong> Pending = [];
    private static CancellationTokenSource? _fetch;
    private static long _generation;
    private static bool? _enabled;

    public static event Action? SegmentsChanged;

    public static IReadOnlyList<SponsorSegments.Types.Segment> Segments => _segments;

    public static string? TrackKey => _trackKey;

    private static bool ReadFlag()
    {
        try { return File.ReadAllText(FlagPath).Trim() == "on"; }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return false; }
    }

    /// <summary>Read from disk once; after that the session's choice holds even when saving it failed.</summary>
    public static bool Enabled
    {
        get => _enabled ??= ReadFlag();
        set
        {
            _enabled = value;
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FlagPath)!);
                File.WriteAllText(FlagPath, value ? "on" : "off");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
                Session.Notify("Kopuz couldn't save the SponsorBlock choice; it holds until you close the app.", InfoBarSeverity.Warning);
            }
            if (!value)
            {
                // A fetch still in flight would bring the segments back.
                var previous = Interlocked.Exchange(ref _fetch, null);
                try { previous?.Cancel(); } catch (ObjectDisposedException) { }
                _segments = [];
                Skipped.Clear();
                Pending.Clear();
                SegmentsChanged?.Invoke();
            }
            else if (Session.Daemon.Track is { } track)
            {
                _ = LoadAsync(track);
            }
        }
    }

    public static async Task LoadAsync(TrackInfo? track)
    {
        Interlocked.Increment(ref _generation);
        var previous = Interlocked.Exchange(ref _fetch, null);
        try { previous?.Cancel(); } catch (ObjectDisposedException) { }
        _segments = [];
        Skipped.Clear();
        Pending.Clear();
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
                Interlocked.Increment(ref _generation);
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

    public static void Tick(Daemon daemon)
    {
        if (!Enabled || !daemon.Connected || !daemon.Playing || _segments.Count == 0) return;
        if (daemon.Track is not { } track || track.Key != _trackKey || !track.Seekable) return;
        var pos = daemon.PositionMs;
        var duration = track.HasDurationMs ? track.DurationMs : 0;
        foreach (var seg in _segments)
        {
            var end = duration > 0 ? Math.Min(seg.EndMs, duration > 300 ? duration - 300 : duration) : seg.EndMs;
            if (end <= seg.StartMs + 250) continue;
            if (pos >= seg.StartMs && pos + 250 < end && !Skipped.Contains(seg.StartMs) && Pending.Add(seg.StartMs))
            {
                _ = SkipAsync(daemon, seg.StartMs, end, _trackKey, Volatile.Read(ref _generation), daemon.PositionToken);
                return;
            }
        }
    }

    /// <summary>Records and announces a skip once the seek lands, offering an Undo button back to the segment start.</summary>
    private static async Task SkipAsync(Daemon daemon, ulong startMs, ulong targetEndMs, string? trackKey, long generation, ulong? playbackToken)
    {
        var landed = playbackToken is { } token
            ? await daemon.TrySeekAsync(targetEndMs, token)
            : await daemon.TrySeekAsync(targetEndMs);
        if (generation != Volatile.Read(ref _generation) || trackKey != _trackKey || !Pending.Remove(startMs)) return;
        if (!landed) return;
        Skipped.Add(startMs);
        Session.Notify("Skipped non-music segment", InfoBarSeverity.Informational, "Undo", () =>
        {
            if (daemon.Connected && daemon.Track?.Key == trackKey)
                _ = daemon.TrySeekAsync(startMs, daemon.PositionToken, reportError: true);
        });
    }
}
