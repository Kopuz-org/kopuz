using Grpc.Core;
using Kopuz.V1;

namespace Kopuz;

/// <summary>Opt-in SponsorBlock skipping for non-music segments on supported sources.</summary>
internal static class SponsorBlock
{
    private static readonly string FlagPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kopuz", "WinUI", "sponsorblock");

    private static string? _trackKey;
    private static List<SponsorSegments.Types.Segment> _segments = [];
    private static readonly HashSet<ulong> Skipped = [];
    private static CancellationTokenSource? _fetch;

    public static bool Enabled
    {
        get
        {
            try { return File.ReadAllText(FlagPath).Trim() == "on"; }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return false; }
        }
        set
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FlagPath)!);
                File.WriteAllText(FlagPath, value ? "on" : "off");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
            }
            if (!value)
            {
                _segments = [];
                Skipped.Clear();
            }
            else if (Session.Daemon.Track is { } track)
            {
                _ = LoadAsync(track);
            }
        }
    }

    public static async Task LoadAsync(TrackInfo? track)
    {
        _fetch?.Cancel();
        _fetch?.Dispose();
        _fetch = null;
        _segments = [];
        Skipped.Clear();
        _trackKey = track?.Key;
        if (!Enabled || track is null || !Session.Daemon.Connected) return;

        var cts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _fetch = cts;
        try
        {
            var result = await Session.Daemon.Api.GetSponsorSegmentsAsync(new TrackRef { Key = track.Key }, cancellationToken: cts.Token);
            if (!cts.IsCancellationRequested && _trackKey == track.Key)
                _segments = result.Items.OrderBy(s => s.StartMs).ToList();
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
            if (pos >= seg.StartMs && pos + 250 < seg.EndMs && Skipped.Add(seg.StartMs))
            {
                daemon.Seek(seg.EndMs);
                Session.Notify("Skipped non-music segment");
                return;
            }
        }
    }
}
