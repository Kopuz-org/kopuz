using System.ComponentModel;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Shapes;

namespace Kopuz.Controls;

/// <summary>Shuffle, previous, play, next, repeat and the seek bar, following the daemon's player state.</summary>
public sealed partial class Transport : UserControl
{
    private readonly DispatcherQueueTimer _clock;
    private readonly DispatcherQueueTimer _seek;
    private bool _updating;
    private bool _scrubbing;
    private bool _showRemaining;
    private bool _active = true;
    private string? _lastElapsedText;
    private string? _lastDurationText;
    private double _lastBufferedWidth = -1;
    private Visibility _lastBufferedVis = Visibility.Collapsed;
    private ulong? _pendingSeekMs;
    private long _pendingSeekUntilTick;
    private int _seekId;
    /// <summary>The track and playback token a pending seek was dragged on; dropped if playback changes by then.</summary>
    private string? _seekTrack;
    private ulong? _seekToken;

    public Transport()
    {
        InitializeComponent();
        SeekBar.ThumbToolTipValueConverter = new DurationThumbConverter();
        SeekBar.AddHandler(PointerPressedEvent, new PointerEventHandler(OnSeekPointerPressed), true);
        SeekBar.AddHandler(PointerReleasedEvent, new PointerEventHandler(OnSeekPointerReleased), true);
        SeekBar.AddHandler(PointerCaptureLostEvent, new PointerEventHandler(OnSeekPointerReleased), true);
        SeekBar.SizeChanged += (_, _) =>
        {
            RenderSponsorSegments();
            SyncClock();
        };

        _clock = DispatcherQueue.CreateTimer();
        _clock.Interval = TimeSpan.FromMilliseconds(250);
        _clock.Tick += (_, _) => UpdatePosition();
        _seek = DispatcherQueue.CreateTimer();
        _seek.Interval = TimeSpan.FromMilliseconds(180);
        _seek.IsRepeating = false;
        _seek.Tick += (_, _) => CommitSeek();

        Loaded += OnLoaded;
        Unloaded += OnUnloaded;
    }

    public static readonly DependencyProperty ShowSeekProperty = DependencyProperty.Register(
        nameof(ShowSeek), typeof(bool), typeof(Transport),
        new PropertyMetadata(true, (target, args) =>
        {
            var transport = (Transport)target;
            transport.SeekRow.Visibility = (bool)args.NewValue ? Visibility.Visible : Visibility.Collapsed;
            transport.SyncClock();
        }));

    public bool ShowSeek
    {
        get => (bool)GetValue(ShowSeekProperty);
        set => SetValue(ShowSeekProperty, value);
    }

    /// <summary>False for hidden hosts (closed Now Playing or Mini Player) so their 250ms clock stops completely.</summary>
    public bool Active
    {
        get => _active;
        set
        {
            if (_active == value) return;
            _active = value;
            if (_active && IsLoaded) Update();
            else SyncClock();
        }
    }

    private void OnLoaded(object sender, RoutedEventArgs args)
    {
        Session.Daemon.StateChanged += Update;
        Session.ConfigChanged += Update;
        Session.Daemon.PropertyChanged += OnDaemonChanged;
        Shortcuts.Changed += Update;
        SponsorBlock.SegmentsChanged += RenderSponsorSegments;
        Update();
    }

    private void OnUnloaded(object sender, RoutedEventArgs args)
    {
        Session.Daemon.StateChanged -= Update;
        Session.ConfigChanged -= Update;
        Session.Daemon.PropertyChanged -= OnDaemonChanged;
        Shortcuts.Changed -= Update;
        SponsorBlock.SegmentsChanged -= RenderSponsorSegments;
        _clock.Stop();
        _seek.Stop();
        _scrubbing = false;
        _pendingSeekMs = null;
    }

    public void RefreshLanguage() => Update();

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args) => Update();

    private void SyncClock()
    {
        var shouldRun = _active && IsLoaded && ShowSeek && ActualWidth > 0 && Session.Daemon.Connected
            && (Session.Daemon.Playing || _pendingSeekMs is not null) && !_scrubbing;
        if (shouldRun && !_clock.IsRunning) _clock.Start();
        else if (!shouldRun && _clock.IsRunning) _clock.Stop();
    }

    private static string WithShortcut(string label, string shortcutId) =>
        Shortcuts.Text(shortcutId) is { Length: > 0 } key ? $"{label} ({key})" : label;

    private void Update()
    {
        if (!_active)
        {
            SyncClock();
            return;
        }
        var daemon = Session.Daemon;
        var state = daemon.State;
        var connected = daemon.Connected;
        var row = connected ? daemon.Track : null;
        ToggleGlyph.Glyph = daemon.Playing ? "\uE769" : "\uE768";
        var toggleLabel = WireText.T(daemon.ToggleLabel);
        AutomationProperties.SetName(ToggleButton, toggleLabel);
        ToolTipService.SetToolTip(ToggleButton, WithShortcut(toggleLabel, "toggle"));

        var prevLabel = WireText.T("Previous song");
        AutomationProperties.SetName(PreviousButton, prevLabel);
        ToolTipService.SetToolTip(PreviousButton, WithShortcut(prevLabel, "previous"));

        var nextLabel = WireText.T("Next song");
        AutomationProperties.SetName(NextButton, nextLabel);
        ToolTipService.SetToolTip(NextButton, WithShortcut(nextLabel, "next"));

        ToggleButton.IsEnabled = PreviousButton.IsEnabled = NextButton.IsEnabled = daemon.CanTransport;
        ShuffleButton.IsEnabled = RepeatButton.IsEnabled = connected;
        var loop = state?.Queue?.Loop ?? LoopMode.None;
        ShuffleButton.IsChecked = state?.Queue?.Shuffle == true;
        RepeatButton.IsChecked = loop is LoopMode.Track or LoopMode.Queue;
        RepeatGlyph.Glyph = loop == LoopMode.Track ? "\uE8ED" : "\uE8EE";
        var repeatLabel = WireText.T(loop switch
        {
            LoopMode.Track => "Repeat one",
            LoopMode.Queue => "Repeat all",
            _ => "Repeat: off",
        });
        AutomationProperties.SetName(RepeatButton, repeatLabel);
        ToolTipService.SetToolTip(RepeatButton, WithShortcut(repeatLabel, "repeat"));
        var shuffleLabel = WireText.T(ShuffleButton.IsChecked == true ? "Shuffle: on" : "Shuffle: off");
        AutomationProperties.SetName(ShuffleButton, shuffleLabel);
        ToolTipService.SetToolTip(ShuffleButton, WithShortcut(shuffleLabel, "shuffle"));

        var duration = row is { HasDurationMs: true } ? row.DurationMs : 0;
        var isLive = row is not null && (row.Kind == TrackKind.Radio || (!row.Seekable && duration == 0));
        var isLoading = connected && state?.Intent?.Loading is not null;

        _updating = true;
        SeekBar.Maximum = Math.Max(1, duration);
        SeekBar.IsEnabled = connected && row?.Seekable == true && duration > 0 && state?.Fading is null;
        LoadingBar.IsIndeterminate = isLoading;
        LoadingBar.Visibility = isLoading ? Visibility.Visible : Visibility.Collapsed;
        LiveBadge.Visibility = isLive ? Visibility.Visible : Visibility.Collapsed;
        DurationButton.Visibility = isLive ? Visibility.Collapsed : Visibility.Visible;
        LiveText.Text = WireText.T("LIVE");
        if (_seek.IsRunning && (row?.Key != _seekTrack || !SeekBar.IsEnabled))
        {
            _seek.Stop();
            _scrubbing = false;
            _pendingSeekMs = null;
        }
        if (_pendingSeekMs is not null && row?.Key != _seekTrack) _pendingSeekMs = null;
        _updating = false;
        UpdatePosition();
        RenderSponsorSegments();
        SyncClock();
    }

    private void UpdatePosition()
    {
        var daemon = Session.Daemon;
        var row = daemon.Connected ? daemon.Track : null;
        var duration = row is { HasDurationMs: true } ? row.DurationMs : 0;

        if (!_scrubbing && !_seek.IsRunning)
        {
            var position = row is null ? 0 : Math.Min(SeekBar.Maximum, daemon.PositionMs);
            if (_pendingSeekMs is { } pending)
            {
                if (Environment.TickCount64 > _pendingSeekUntilTick || Math.Abs((long)position - (long)pending) < 1500)
                {
                    _pendingSeekMs = null;
                    SyncClock();
                }
                else
                {
                    position = Math.Min(SeekBar.Maximum, pending);
                }
            }
            _updating = true;
            SeekBar.Value = position;
            _updating = false;
            UpdateTimeLabels((ulong)position, duration, row is not null);
        }
        else
        {
            UpdateTimeLabels((ulong)SeekBar.Value, duration, row is not null);
        }

        // Buffered range indicator under the seek bar track.
        if (duration > 0 && daemon.BufferedMs > 0 && SeekBar.ActualWidth > 0)
        {
            var share = Math.Clamp((double)daemon.BufferedMs / duration, 0, 1);
            var targetWidth = Math.Round(SeekBar.ActualWidth * share);
            if (_lastBufferedWidth != targetWidth)
            {
                _lastBufferedWidth = targetWidth;
                BufferedTrack.Width = targetWidth;
            }
            if (_lastBufferedVis != Visibility.Visible)
            {
                _lastBufferedVis = Visibility.Visible;
                BufferedTrack.Visibility = Visibility.Visible;
            }
        }
        else
        {
            if (_lastBufferedWidth != 0)
            {
                _lastBufferedWidth = 0;
                BufferedTrack.Width = 0;
            }
            if (_lastBufferedVis != Visibility.Collapsed)
            {
                _lastBufferedVis = Visibility.Collapsed;
                BufferedTrack.Visibility = Visibility.Collapsed;
            }
        }
    }

    private void UpdateTimeLabels(ulong positionMs, ulong durationMs, bool hasTrack)
    {
        var elapsed = Format.Duration(positionMs);
        if (!string.Equals(_lastElapsedText, elapsed, StringComparison.Ordinal))
        {
            _lastElapsedText = elapsed;
            Elapsed.Text = elapsed;
        }
        if (durationMs > 0)
        {
            string durText;
            if (_showRemaining)
            {
                var remaining = durationMs > positionMs ? durationMs - positionMs : 0;
                durText = $"-{Format.Duration(remaining)}";
            }
            else
            {
                durText = Format.Duration(durationMs);
            }
            if (!string.Equals(_lastDurationText, durText, StringComparison.Ordinal))
            {
                _lastDurationText = durText;
                Duration.Text = durText;
            }
            if (!DurationButton.IsEnabled) DurationButton.IsEnabled = true;
        }
        else
        {
            var durText = hasTrack ? "" : "0:00";
            if (!string.Equals(_lastDurationText, durText, StringComparison.Ordinal))
            {
                _lastDurationText = durText;
                Duration.Text = durText;
            }
            if (DurationButton.IsEnabled) DurationButton.IsEnabled = false;
        }
    }

    private void RenderSponsorSegments()
    {
        SponsorCanvas.Children.Clear();
        var row = Session.Daemon.Connected ? Session.Daemon.Track : null;
        var duration = row is { HasDurationMs: true } ? row.DurationMs : 0;
        var width = SeekBar.ActualWidth;
        if (row is null || duration == 0 || width <= 0 || SponsorBlock.TrackKey != row.Key || SponsorBlock.Segments.Count == 0)
            return;

        var brush = global::Kopuz.Theme.Brush("SystemFillColorCautionBrush");
        foreach (var seg in SponsorBlock.Segments)
        {
            var start = Math.Clamp((double)seg.StartMs / duration, 0, 1) * width;
            var end = Math.Clamp((double)seg.EndMs / duration, 0, 1) * width;
            var rectWidth = Math.Max(3, end - start);
            var marker = new Rectangle
            {
                Width = rectWidth,
                Height = 6,
                RadiusX = 2,
                RadiusY = 2,
                Fill = brush,
                Opacity = 0.75,
            };
            Canvas.SetLeft(marker, start);
            SponsorCanvas.Children.Add(marker);
        }
    }

    private void OnSeekPointerPressed(object sender, PointerRoutedEventArgs args)
    {
        if (!SeekBar.IsEnabled) return;
        _scrubbing = true;
        _seek.Stop();
        SyncClock();
    }

    private void OnSeekPointerReleased(object sender, PointerRoutedEventArgs args)
    {
        if (!_scrubbing) return;
        _scrubbing = false;
        _seek.Stop();
        CommitSeek();
        SyncClock();
    }

    private void OnSeekChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (_updating || !SeekBar.IsEnabled) return;
        var row = Session.Daemon.Track;
        var duration = row is { HasDurationMs: true } ? row.DurationMs : 0;
        UpdateTimeLabels((ulong)args.NewValue, duration, row is not null);
        _seekTrack = row?.Key;
        _seekToken = Session.Daemon.PositionToken;
        if (!_scrubbing)
        {
            // Keyboard / wheel seek: debounce briefly before sending to daemon.
            _seek.Stop();
            _seek.Start();
        }
    }

    private void CommitSeek() => _ = CommitSeekAsync();

    private async Task CommitSeekAsync()
    {
        var daemon = Session.Daemon;
        var target = (ulong)SeekBar.Value;
        var track = _seekTrack ?? daemon.Track?.Key;
        var token = _seekToken ?? daemon.PositionToken;
        if (!daemon.Connected || daemon.Track?.Key != track || daemon.PositionToken != token || !SeekBar.IsEnabled)
            return;
        var seekId = ++_seekId;
        _pendingSeekMs = target;
        _pendingSeekUntilTick = Environment.TickCount64 + 1200;
        SyncClock();
        var ok = await daemon.TrySeekAsync(target, token, reportError: true);
        if (!ok && seekId == _seekId && IsLoaded)
        {
            _pendingSeekMs = null;
            UpdatePosition();
            SyncClock();
        }
    }

    private void OnDurationClick(object sender, RoutedEventArgs args)
    {
        _showRemaining = !_showRemaining;
        UpdatePosition();
    }

    /// <summary>Windows fills the play button with the accent; Kopuz outlines it, as the GPUI player bar does.</summary>
    public void ApplyLook(bool kopuz)
    {
        if (kopuz)
        {
            ToggleButton.Style = (Style)Application.Current.Resources["SubtleButton"];
            ToggleButton.Width = ToggleButton.Height = 44;
            ToggleButton.CornerRadius = new CornerRadius(22);
            ToggleButton.BorderThickness = new Thickness(1.5);
            ToggleButton.BorderBrush = global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush");
            ToggleGlyph.FontSize = 18;
        }
        else
        {
            ToggleButton.Style = (Style)Application.Current.Resources["PlayButton"];
            ToggleButton.ClearValue(BorderThicknessProperty);
            ToggleButton.ClearValue(BorderBrushProperty);
            ToggleGlyph.FontSize = 16;
        }
    }

    private void OnToggle(object sender, RoutedEventArgs args) => Session.Daemon.Toggle();
    private void OnNext(object sender, RoutedEventArgs args) => Session.Daemon.Next();
    private void OnPrevious(object sender, RoutedEventArgs args) => Session.Daemon.Previous();

    private void OnShuffle(object sender, RoutedEventArgs args)
    {
        var next = Session.Daemon.State?.Queue?.Shuffle != true;
        ShuffleButton.IsChecked = next;
        Session.Daemon.SetMode(new SetMode { Shuffle = next });
    }

    private void OnRepeat(object sender, RoutedEventArgs args)
    {
        var next = Session.Daemon.State?.Queue?.Loop switch
        {
            LoopMode.Queue => LoopMode.Track,
            LoopMode.Track => LoopMode.None,
            _ => LoopMode.Queue,
        };
        // Keep the toggle checked through the Queue -> Track transition instead of flashing unchecked.
        RepeatButton.IsChecked = next is LoopMode.Track or LoopMode.Queue;
        RepeatGlyph.Glyph = next == LoopMode.Track ? "\uE8ED" : "\uE8EE";
        Session.Daemon.SetMode(new SetMode { Loop = next });
    }

    private sealed class DurationThumbConverter : IValueConverter
    {
        public object Convert(object value, Type targetType, object parameter, string language) =>
            value is double d and >= 0 ? Format.Duration((ulong)d) : "0:00";

        public object ConvertBack(object value, Type targetType, object parameter, string language) =>
            throw new NotSupportedException();
    }
}
