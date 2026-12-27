using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>The playing song's lyrics: synced lines that follow the playhead and seek on click, else plain text.</summary>
public sealed partial class LyricsView : UserControl
{
    private readonly DispatcherQueueTimer _clock;
    private List<LyricItem> _lines = [];
    private Lyrics? _lastLyrics;
    private CancellationTokenSource? _load;
    private string? _key;
    private int _current = -1;
    private bool _active;
    private bool _windowVisible = true;
    private bool _renderedRomanize;
    private bool _userScrolled;
    private long _ignoreScrollUntilTick;
    private ScrollViewer? _scroller;
    private bool _scrollerHooked;

    public LyricsView()
    {
        InitializeComponent();
        _clock = DispatcherQueue.CreateTimer();
        _clock.Interval = TimeSpan.FromMilliseconds(100);
        _clock.Tick += (_, _) => Follow();
        Loaded += (_, _) =>
        {
            Session.Daemon.TrackChanged += OnTrackChanged;
            Session.Daemon.StateChanged += OnStateChanged;
            Session.Daemon.PropertyChanged += OnDaemonChanged;
            Session.ConfigChanged += OnConfigChanged;
            OnTrackChanged();
            SyncClock();
        };
        Unloaded += (_, _) =>
        {
            Session.Daemon.TrackChanged -= OnTrackChanged;
            Session.Daemon.StateChanged -= OnStateChanged;
            Session.Daemon.PropertyChanged -= OnDaemonChanged;
            Session.ConfigChanged -= OnConfigChanged;
            _clock.Stop();
            _load?.Cancel();
        };
    }

    public double LineSize { get; set; } = 18;

    /// <summary>Only an active view follows the playing song, so hidden ones fetch nothing.</summary>
    public bool Active
    {
        get => _active;
        set
        {
            if (_active == value) return;
            _active = value;
            if (value && IsLoaded)
            {
                OnTrackChanged();
                if (_lines.Count > 0) Follow(forceScroll: !_userScrolled);
            }
            SyncClock();
        }
    }

    public void SetWindowVisible(bool visible)
    {
        _windowVisible = visible;
        SyncClock();
        if (visible && IsLoaded && _active && _lines.Count > 0 && Session.Daemon.Connected)
            Follow();
    }

    private void OnStateChanged()
    {
        SyncClock();
        if (IsLoaded && _active && _windowVisible && _lines.Count > 0 && Session.Daemon.Connected)
            Follow();
    }

    private void SyncClock()
    {
        var shouldRun = IsLoaded && _active && _windowVisible && _lines.Count > 0 && Session.Daemon.Connected && Session.Daemon.Playing;
        if (shouldRun && !_clock.IsRunning) _clock.Start();
        else if (!shouldRun && _clock.IsRunning) _clock.Stop();
    }

    private void OnConfigChanged()
    {
        if (!_active || _lastLyrics is null) return;
        ApplyLyrics(_lastLyrics);
    }

    // On reconnect the track can arrive before Connected does, and the same track raises no TrackChanged again.
    private void OnDaemonChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) OnTrackChanged();
    }

    private void OnTrackChanged()
    {
        if (!_active) return;
        var track = Session.Daemon.Connected ? Session.Daemon.Track : null;
        var key = track?.Key;
        if (key == _key && (_lastLyrics is not null || _load is not null))
        {
            if (_lastLyrics is not null && _renderedRomanize != (Session.Config?.RomanizeLyrics == true))
                ApplyLyrics(_lastLyrics);
            else
                SyncClock();
            return;
        }
        _key = key;
        _ = LoadAsync(track);
    }

    private void Show(string? message, bool loading = false, bool canRetry = false)
    {
        Empty.Visibility = message is null ? Visibility.Collapsed : Visibility.Visible;
        EmptyText.Text = message is null ? "" : WireText.T(message);
        LoadingRing.IsActive = loading;
        LoadingRing.Visibility = loading ? Visibility.Visible : Visibility.Collapsed;
        EmptyGlyph.Visibility = loading ? Visibility.Collapsed : Visibility.Visible;
        RetryButton.Visibility = canRetry ? Visibility.Visible : Visibility.Collapsed;
        if (canRetry) RetryButton.Content = WireText.T("Retry");
        if (message is not null)
        {
            Synced.Visibility = PlainScroller.Visibility = ResumeSyncButton.Visibility = Visibility.Collapsed;
        }
    }

    private async Task LoadAsync(TrackInfo? track)
    {
        _load?.Cancel();
        _lines = [];
        _lastLyrics = null;
        _current = -1;
        _userScrolled = false;
        ResumeSyncButton.Visibility = Visibility.Collapsed;
        Synced.ItemsSource = null;
        SyncClock();

        if (track is null)
        {
            Show(Session.Daemon.Connected ? "Play a song to see its lyrics." : "Connect to Kopuz to see lyrics.");
            return;
        }
        if (track.Kind == TrackKind.Radio)
        {
            Show("Lyrics aren't available for radio streams.");
            return;
        }

        Show("Looking for lyrics…", loading: true);
        using var request = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _load = request;
        try
        {
            var lyrics = await Session.Daemon.Api.GetLyricsAsync(new TrackRef { Key = track.Key }, cancellationToken: request.Token);
            if (request.IsCancellationRequested) return;
            _lastLyrics = lyrics;
            ApplyLyrics(lyrics);
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            if (error.StatusCode == StatusCode.NotFound) Show("No lyrics for this song.");
            else Show(Session.DescribeError(error), canRetry: true);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException)
        {
        }
        finally
        {
            if (ReferenceEquals(_load, request)) _load = null;
        }
    }

    private void ApplyLyrics(Lyrics lyrics)
    {
        _renderedRomanize = Session.Config?.RomanizeLyrics == true;
        _lines = BuildLines(lyrics.Synced);
        _current = -1;
        if (_lines.Count > 0)
        {
            Show(null);
            Synced.ItemsSource = _lines;
            Synced.Visibility = Visibility.Visible;
            HookScroller();
            Follow(forceScroll: !_userScrolled);
            SyncClock();
            return;
        }

        var romanize = Session.Config?.RomanizeLyrics == true;
        var plain = FormatPlainLyrics(lyrics, romanize);
        if (!string.IsNullOrWhiteSpace(plain))
        {
            Show(null);
            Plain.Text = plain;
            Plain.FontSize = Math.Max(14, LineSize - 2);
            Plain.LineHeight = Math.Max(22, Plain.FontSize * 1.6);
            PlainScroller.Visibility = Visibility.Visible;
            PlainScroller.ChangeView(null, 0, null, true);
            SyncClock();
            return;
        }
        Show("No lyrics for this song.");
        SyncClock();
    }

    private void HookScroller()
    {
        if (_scrollerHooked) return;
        _scroller ??= FindScroller(Synced);
        if (_scroller is null) return;
        _scrollerHooked = true;
        _scroller.ViewChanged += (_, args) =>
        {
            if (Environment.TickCount64 < _ignoreScrollUntilTick) return;
            if (!args.IsIntermediate && !_userScrolled && _lines.Count > 0)
            {
                _userScrolled = true;
                ResumeSyncText.Text = WireText.T("Resume sync");
                ResumeSyncButton.Visibility = Visibility.Visible;
            }
        };
    }

    /// <summary>Synced lines in order, with a note filling over any instrumental break of five seconds or more, the intro included.</summary>
    private List<LyricItem> BuildLines(IEnumerable<LyricLine> synced)
    {
        var romanize = Session.Config?.RomanizeLyrics == true;
        var lines = synced.OrderBy(line => line.StartMs).ToList();
        var items = new List<LyricItem>();
        var main = lines.Where(line => !line.Background).ToList();
        if (main.Count > 0 && main[0].StartMs >= 5000)
            items.Add(new LyricItem(new LyricLine { StartMs = 0, Text = "" }, LineSize, false, main[0].StartMs));
        for (var at = 0; at < lines.Count; at++)
        {
            var line = lines[at];
            items.Add(new LyricItem(line, LineSize, romanize));
            if (line.Background) continue;
            var next = lines.Skip(at + 1).FirstOrDefault(other => !other.Background);
            if (next is null) continue;
            if (line.HasEndMs)
            {
                if (next.StartMs >= line.EndMs + 5000)
                    items.Add(new LyricItem(new LyricLine { StartMs = line.EndMs, Text = "" }, LineSize, false, next.StartMs));
            }
            else if (next.StartMs >= line.StartMs + 12000)
            {
                // Standard LRC omits end timestamps; fill obvious long instrumental breaks.
                items.Add(new LyricItem(new LyricLine { StartMs = line.StartMs + 5000, Text = "" }, LineSize, false, next.StartMs));
            }
        }
        // Gaps land after background lines that start inside them; Follow needs the items in time order.
        return items.OrderBy(item => item.Line.StartMs).ToList();
    }

    private void Follow(bool forceScroll = false)
    {
        if (_lines.Count == 0) return;
        var position = (long)Session.Daemon.PositionMs - Offset();
        var index = _lines.FindLastIndex(item => (long)item.Line.StartMs <= position);
        for (var at = 0; at < _lines.Count; at++)
        {
            var item = _lines[at];
            var line = item.Line;
            var stillActive = at == index
                || (!line.Background && line.HasEndMs && (long)line.StartMs <= position && position <= (long)line.EndMs);
            if (stillActive && (line.Chunks.Count > 1 || item.Interlude))
                item.Position = position;
            item.Current = stillActive;
            item.Past = !stillActive && at < index;
        }
        if (index == _current && !forceScroll) return;
        _current = index;
        if (index < 0 || _userScrolled) return;
        ScrollToLine(index);
    }

    private void ScrollToLine(int index)
    {
        HookScroller();
        _ignoreScrollUntilTick = Environment.TickCount64 + 600;
        if (Synced.ContainerFromIndex(index) is UIElement container && _scroller?.Content is UIElement content)
        {
            var top = container.TransformToVisual(content).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
            _scroller.ChangeView(null, Math.Max(0, top - _scroller.ViewportHeight / 3), null, global::Kopuz.Theme.ReduceAnimations);
        }
        else
        {
            Synced.ScrollIntoView(_lines[index], ScrollIntoViewAlignment.Leading);
        }
    }

    private static ScrollViewer? FindScroller(DependencyObject root)
    {
        for (var index = 0; index < Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(root); index++)
        {
            var child = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(root, index);
            if (child is ScrollViewer found) return found;
            if (FindScroller(child) is { } deeper) return deeper;
        }
        return null;
    }

    /// <summary>How far behind the playhead the heard audio is: the measured output latency, or the user's own offset.</summary>
    private static long Offset()
    {
        var config = Session.Config;
        if (config?.LyricsOffsetAuto == true) return Session.Daemon.State is { HasOutputLatencyMs: true } state ? (long)state.OutputLatencyMs : 0;
        return config?.LyricsOffsetMs ?? 0;
    }

    private void OnResumeSync(object sender, RoutedEventArgs args)
    {
        _userScrolled = false;
        ResumeSyncButton.Visibility = Visibility.Collapsed;
        Follow(forceScroll: true);
    }

    private void OnRetry(object sender, RoutedEventArgs args)
    {
        _key = null;
        OnTrackChanged();
    }

    private static string? FormatPlainLyrics(Lyrics lyrics, bool romanize)
    {
        if (!lyrics.HasPlain || string.IsNullOrWhiteSpace(lyrics.Plain)) return null;
        if (!romanize || lyrics.PlainRomanized.Count == 0 || !lyrics.PlainRomanized.Any(l => !string.IsNullOrWhiteSpace(l)))
            return lyrics.Plain;
        var origLines = lyrics.Plain.Replace("\r\n", "\n").Split('\n');
        var sb = new System.Text.StringBuilder(lyrics.Plain.Length * 2);
        for (var i = 0; i < origLines.Length; i++)
        {
            if (i > 0) sb.Append('\n');
            sb.Append(origLines[i]);
            if (i < lyrics.PlainRomanized.Count && !string.IsNullOrWhiteSpace(lyrics.PlainRomanized[i]))
            {
                sb.Append('\n');
                sb.Append(lyrics.PlainRomanized[i]);
            }
        }
        return sb.ToString();
    }

    private void OnLineClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is not LyricItem item || Session.Daemon.Track?.Seekable != true) return;
        _userScrolled = false;
        ResumeSyncButton.Visibility = Visibility.Collapsed;
        Session.Daemon.Seek(item.Line.StartMs);
    }
}
