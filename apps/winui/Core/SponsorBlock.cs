using Grpc.Core;
using Kopuz.V1;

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
                Session.Notify("Kopuz couldn't save the SponsorBlock choice; it holds until you close the app.", Microsoft.UI.Xaml.Controls.InfoBarSeverity.Warning);
            }
            if (!value)
            {
                // A fetch still in flight would bring the segments back.
                _fetch?.Cancel();
                _segments = [];
                Skipped.Clear();
                Pending.Clear();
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
        _fetch?.Cancel();
        _fetch?.Dispose();
        _fetch = null;
        _segments = [];
        Skipped.Clear();
        Pending.Clear();
        _trackKey = track?.Key;
        if (!Enabled || track is null || !Session.Daemon.Connected) return;

        var cts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _fetch = cts;
        try
        {
            var result = await Session.Daemon.Api.GetSponsorSegmentsAsync(new TrackRef { Key = track.Key }, cancellationToken: cts.Token);
            if (!cts.IsCancellationRequested && Enabled && _trackKey == track.Key)
            {
                Interlocked.Increment(ref _generation);
                _segments = result.Items
                    .GroupBy(s => s.StartMs)
                    .Select(group => group.OrderByDescending(s => s.EndMs).First())
                    .OrderBy(s => s.StartMs)
                    .ToList();
            }
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
        finally
        {
            if (ReferenceEquals(_fetch, cts)) _fetch = null;
            cts.Dispose();
        }
    }

    public static void Tick(Daemon daemon)
    {
        if (!Enabled || !daemon.Connected || !daemon.Playing || _segments.Count == 0) return;
        if (daemon.Track?.Key != _trackKey) return;
        var pos = daemon.PositionMs;
        foreach (var seg in _segments)
        {
            if (seg.EndMs <= seg.StartMs + 250) continue;
            if (pos >= seg.StartMs && pos + 250 < seg.EndMs && !Skipped.Contains(seg.StartMs) && Pending.Add(seg.StartMs))
            {
                _ = SkipAsync(daemon, seg, _trackKey, Volatile.Read(ref _generation), daemon.PositionToken);
                return;
            }
        }
    }

    /// <summary>Records and announces a skip only once the seek lands; a failed one is retried on a later tick.</summary>
    private static async Task SkipAsync(Daemon daemon, SponsorSegments.Types.Segment seg, string? trackKey, long generation, ulong? playbackToken)
    {
        var landed = playbackToken is { } token
            ? await daemon.TrySeekAsync(seg.EndMs, token)
            : await daemon.TrySeekAsync(seg.EndMs);
        if (generation != Volatile.Read(ref _generation) || trackKey != _trackKey || !Pending.Remove(seg.StartMs)) return;
        if (!landed) return;
        Skipped.Add(seg.StartMs);
        Session.Notify("Skipped non-music segment");
    }
}
