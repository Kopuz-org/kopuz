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
    private static DispatcherQueueTimer? _endedGrace;
    private static DateTime? _deadline;
    private static int? _selectedMinutes;
    private static bool _endOfTrack;
    private static bool _endedPending;
    private static string? _track;
    private static ulong? _token;
    private static bool _following;

    public static event Action? Changed;

    public static bool Armed => _deadline is not null || _endOfTrack;

    public static bool EndOfTrack => _endOfTrack;

    public static int? SelectedMinutes => _deadline is not null ? _selectedMinutes : null;

    public static TimeSpan? Left => _deadline is { } deadline ? deadline - DateTime.Now : null;

    /// <summary>What the menu says: "Sleep timer", "Sleeping in 12 min" or "Sleep timer · end of song".</summary>
    public static string Label => _endOfTrack ? WireText.T("Sleep timer · end of song")
        : Left is { } left ? WireText.F("Sleeping in { $minutes } min", Math.Max(1, (int)Math.Ceiling(left.TotalMinutes)).ToString())
        : WireText.T("Sleep timer");

    /// <summary>Short badge for the player bar when armed.</summary>
    public static string ShortLabel => _endOfTrack ? WireText.T("End of song")
        : Left is { } left
            ? (left.TotalMinutes >= 1 ? $"{Math.Max(1, (int)Math.Ceiling(left.TotalMinutes))}m" : $"{Math.Max(1, (int)Math.Ceiling(left.TotalSeconds))}s")
            : "";

    public static void After(int minutes)
    {
        Cancel(notify: false);
        _selectedMinutes = minutes;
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
        _endedGrace?.Stop();
        _deadline = null;
        _selectedMinutes = null;
        _endOfTrack = false;
        _endedPending = false;
        _track = null;
        _token = null;
        if (notify) Changed?.Invoke();
    }

    private static DispatcherQueueTimer CreateTimer()
    {
        var queue = Session.Window?.DispatcherQueue ?? DispatcherQueue.GetForCurrentThread();
        var timer = queue.CreateTimer();
        timer.IsRepeating = false;
        timer.Tick += (_, _) => Fire();
        return timer;
    }

    private static void OnStateChanged()
    {
        if (!_endOfTrack || !Session.Daemon.Connected) return;
        var state = Session.Daemon.State;
        var now = Session.Daemon.Track?.Key;
        var token = Session.Daemon.PositionToken;
        var ended = state?.Phase == Phase.Ended;
        // Queue ended cleanly and nothing is playing: disarm without stranding the badge forever.
        if (now is null)
        {
            if (_track is not null)
            {
                Cancel(notify: false);
                Changed?.Invoke();
            }
            return;
        }
        // Armed with nothing loaded: the first song to start is the one to finish.
        if (_track is null)
        {
            _track = now;
            _token = token;
            return;
        }
        _token ??= token;
        var newPlayback = token is not null && token != _token;
        if (now != _track || newPlayback || (ended && Session.Daemon.Playing) || (_endedPending && Session.Daemon.Playing))
        {
            Fire();
        }
        else if (ended && !Session.Daemon.Playing)
        {
            // Keep the guard briefly in case daemon autoplay starts a follow-up track asynchronously.
            _endedPending = true;
            if (_endedGrace is null)
            {
                var queue = Session.Window?.DispatcherQueue ?? DispatcherQueue.GetForCurrentThread();
                _endedGrace = queue.CreateTimer();
                _endedGrace.Interval = TimeSpan.FromSeconds(3);
                _endedGrace.IsRepeating = false;
                _endedGrace.Tick += (_, _) =>
                {
                    if (!_endOfTrack || !_endedPending) return;
                    Cancel(notify: false);
                    Session.Notify("Sleep timer ended. Playback paused.");
                    Changed?.Invoke();
                };
            }
            _endedGrace.Stop();
            _endedGrace.Start();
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
