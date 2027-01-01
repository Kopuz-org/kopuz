using System.ComponentModel;
using Kopuz.V1;

namespace Kopuz;

/// <summary>
/// Mirrors and controls the daemon's sleep timer so playback pauses on the daemon's clock across frontends.
/// </summary>
internal static class SleepTimer
{
    public static readonly int[] Minutes = [5, 15, 30, 45, 60];

    private static bool _subscribed;
    private static V1.SleepTimer? _last;

    private static event Action? ChangedHandlers;

    public static event Action? Changed
    {
        add
        {
            EnsureSubscribed();
            ChangedHandlers += value;
        }
        remove => ChangedHandlers -= value;
    }

    private static V1.SleepTimer? Current =>
        Session.Daemon?.Connected == true ? Session.Daemon.State?.Sleep : null;

    public static bool Armed =>
        Current is { KindCase: not V1.SleepTimer.KindOneofCase.None };

    public static bool EndOfTrack =>
        Current?.KindCase == V1.SleepTimer.KindOneofCase.EndOfTrack;

    public static int? SelectedMinutes
    {
        get
        {
            if (Current is not { KindCase: V1.SleepTimer.KindOneofCase.Deadline } sleep) return null;
            var durationMs = sleep.Deadline.DurationMs;
            if (durationMs == 0) return null;
            return Math.Max(1, (int)Math.Round(durationMs / 60_000.0));
        }
    }

    public static TimeSpan? Left
    {
        get
        {
            if (Current is not { KindCase: V1.SleepTimer.KindOneofCase.Deadline } sleep) return null;
            var nowMs = Session.Daemon.DaemonNowMs;
            var remMs = sleep.Deadline.AtMs > nowMs ? sleep.Deadline.AtMs - nowMs : 0;
            return TimeSpan.FromMilliseconds(remMs);
        }
    }

    /// <summary>What the menu says: "Sleep timer", "Sleeping in 12 min" or "Sleep timer · end of song".</summary>
    public static string Label => EndOfTrack ? WireText.T("Sleep timer · end of song")
        : Left is { } left ? WireText.F("Sleeping in { $minutes } min", Math.Max(1, (int)Math.Ceiling(left.TotalMinutes)).ToString())
        : WireText.T("Sleep timer");

    /// <summary>Short badge for the player bar when armed.</summary>
    public static string ShortLabel => EndOfTrack ? WireText.T("End of song")
        : Left is { } left
            ? (left.TotalMinutes >= 1 ? $"{Math.Max(1, (int)Math.Ceiling(left.TotalMinutes))}m" : $"{Math.Max(1, (int)Math.Ceiling(left.TotalSeconds))}s")
            : "";

    public static void After(int minutes)
    {
        EnsureSubscribed();
        if (!Session.Daemon.Connected) return;
        Session.Daemon.SetSleepTimer(new SetSleepTimer { AfterMs = (ulong)minutes * 60_000UL });
    }

    public static void AtEndOfTrack()
    {
        EnsureSubscribed();
        if (!Session.Daemon.Connected) return;
        Session.Daemon.SetSleepTimer(new SetSleepTimer { EndOfTrack = new Unit() });
    }

    public static void Cancel()
    {
        EnsureSubscribed();
        if (!Session.Daemon.Connected) return;
        Session.Daemon.SetSleepTimer(new SetSleepTimer());
    }

    private static void EnsureSubscribed()
    {
        if (_subscribed || Session.Daemon is null) return;
        _subscribed = true;
        _last = Current?.Clone();
        Session.Daemon.StateChanged += OnStateChanged;
        Session.Daemon.PropertyChanged += OnPropertyChanged;
    }

    private static void OnPropertyChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) OnStateChanged();
    }

    private static void OnStateChanged()
    {
        var current = Current;
        if (Equals(current, _last)) return;
        _last = current?.Clone();
        ChangedHandlers?.Invoke();
    }
}
