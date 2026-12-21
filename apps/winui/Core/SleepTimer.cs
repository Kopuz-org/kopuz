using Kopuz.V1;
using Microsoft.UI.Dispatching;

namespace Kopuz;

/// <summary>
/// Pauses playback after a while or when the playing song ends, as GPUI's sleep timer does. It lives in the app, not the
/// daemon: closing Kopuz cancels it.
/// </summary>
internal static class SleepTimer
{
    public static readonly int[] Minutes = [5, 15, 30, 45, 60];

    private static DispatcherQueueTimer? _timer;
    private static DateTime? _deadline;
    private static bool _endOfTrack;
    private static bool _endedPending;
    private static string? _track;
    private static ulong? _token;
    private static bool _following;

    public static event Action? Changed;

    public static bool Armed => _deadline is not null || _endOfTrack;

    public static bool EndOfTrack => _endOfTrack;

    public static TimeSpan? Left => _deadline is { } deadline ? deadline - DateTime.Now : null;

    /// <summary>What the menu says: "Sleep timer", "Sleep timer · 12 min left" or "Sleep timer · end of song".</summary>
    public static string Label => _endOfTrack ? WireText.T("Sleep timer · end of song")
        : Left is { } left ? WireText.F("Sleeping in { $minutes } min", Math.Max(1, (int)Math.Ceiling(left.TotalMinutes)).ToString())
        : WireText.T("Sleep timer");

    public static void After(int minutes)
    {
        Cancel(notify: false);
        _deadline = DateTime.Now.AddMinutes(minutes);
        _timer ??= CreateTimer();
        _timer.Interval = TimeSpan.FromMinutes(minutes);
        _timer.Start();
        Changed?.Invoke();
    }

    public static void AtEndOfTrack()
    {
        Cancel(notify: false);
        _endOfTrack = true;
        _track = Session.Daemon.Track?.Key;
        _token = Session.Daemon.PositionToken;
        if (!_following)
        {
            Session.Daemon.StateChanged += OnStateChanged;
            _following = true;
        }
        Changed?.Invoke();
    }

    public static void Cancel() => Cancel(notify: true);

    private static void Cancel(bool notify)
    {
        _timer?.Stop();
        _deadline = null;
        _endOfTrack = false;
        _endedPending = false;
        _track = null;
        _token = null;
        if (notify) Changed?.Invoke();
    }

    private static DispatcherQueueTimer CreateTimer()
    {
        var timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
        timer.IsRepeating = false;
        timer.Tick += (_, _) => Fire();
        return timer;
    }

    private static void OnStateChanged()
    {
        if (!_endOfTrack || !Session.Daemon.Connected) return;
        var state = Session.Daemon.State;
        var now = Session.Daemon.Track?.Key;
        if (now is null) return;
        var token = Session.Daemon.PositionToken;
        // Armed with nothing loaded: the first song to start is the one to finish.
        if (_track is null)
        {
            _track = now;
            _token = token;
            return;
        }
        _token ??= token;
        var newPlayback = token is not null && token != _token;
        var ended = state?.Phase == Phase.Ended;
        if (now != _track || newPlayback || (ended && Session.Daemon.Playing) || (_endedPending && Session.Daemon.Playing))
        {
            Fire();
        }
        else if (ended)
        {
            // Queue ended with playback already stopped; keep the guard armed in case pending autoplay starts another track.
            _endedPending = true;
        }
    }

    private static void Fire()
    {
        Cancel(notify: false);
        if (Session.Daemon.Playing) Session.Daemon.Pause();
        Session.Notify("Sleep timer ended. Playback paused.");
        Changed?.Invoke();
    }
}
