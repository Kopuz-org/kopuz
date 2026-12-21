using System.ComponentModel;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Kopuz.Controls;

/// <summary>Shuffle, previous, play, next, repeat and the seek bar, following the daemon's player state.</summary>
public sealed partial class Transport : UserControl
{
    private readonly DispatcherQueueTimer _clock;
    private readonly DispatcherQueueTimer _seek;
    private bool _updating;
    /// <summary>The track and playback token a pending seek was dragged on; dropped if playback changes by then.</summary>
    private string? _seekTrack;
    private ulong? _seekToken;

    public Transport()
    {
        InitializeComponent();
        _clock = DispatcherQueue.CreateTimer();
        _clock.Interval = TimeSpan.FromMilliseconds(250);
        _clock.Tick += (_, _) => UpdatePosition();
        _seek = DispatcherQueue.CreateTimer();
        _seek.Interval = TimeSpan.FromMilliseconds(220);
        _seek.IsRepeating = false;
        _seek.Tick += (_, _) =>
        {
            var daemon = Session.Daemon;
            if (daemon.Connected && daemon.Track?.Key == _seekTrack && daemon.PositionToken == _seekToken && SeekBar.IsEnabled)
                _ = daemon.TrySeekAsync((ulong)SeekBar.Value, _seekToken, reportError: true);
        };
        Loaded += OnLoaded;
        Unloaded += OnUnloaded;
    }

    public static readonly DependencyProperty ShowSeekProperty = DependencyProperty.Register(
        nameof(ShowSeek), typeof(bool), typeof(Transport),
        new PropertyMetadata(true, (target, args) => ((Transport)target).SeekRow.Visibility = (bool)args.NewValue ? Visibility.Visible : Visibility.Collapsed));

    public bool ShowSeek
    {
        get => (bool)GetValue(ShowSeekProperty);
        set => SetValue(ShowSeekProperty, value);
    }

    private void OnLoaded(object sender, RoutedEventArgs args)
    {
        Session.Daemon.StateChanged += Update;
        Session.ConfigChanged += Update;
        Session.Daemon.PropertyChanged += OnDaemonChanged;
        _clock.Start();
        Update();
    }

    private void OnUnloaded(object sender, RoutedEventArgs args)
    {
        Session.Daemon.StateChanged -= Update;
        Session.ConfigChanged -= Update;
        Session.Daemon.PropertyChanged -= OnDaemonChanged;
        _clock.Stop();
        _seek.Stop();
    }

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args) => Update();

    private void Update()
    {
        var daemon = Session.Daemon;
        var state = daemon.State;
        var connected = daemon.Connected;
        var row = connected ? daemon.Track : null;
        ToggleGlyph.Glyph = daemon.Playing ? "" : "";
        var toggleLabel = WireText.T(daemon.ToggleLabel);
        AutomationProperties.SetName(ToggleButton, toggleLabel);
        ToolTipService.SetToolTip(ToggleButton, $"{toggleLabel} (Ctrl+P)");
        ToggleButton.IsEnabled = PreviousButton.IsEnabled = NextButton.IsEnabled = daemon.CanTransport;
        ShuffleButton.IsEnabled = RepeatButton.IsEnabled = connected;
        var loop = state?.Queue?.Loop ?? LoopMode.None;
        ShuffleButton.IsChecked = state?.Queue?.Shuffle == true;
        RepeatButton.IsChecked = loop is LoopMode.Track or LoopMode.Queue;
        RepeatGlyph.Glyph = loop == LoopMode.Track ? "" : "";
        var repeatLabel = WireText.T(loop switch
        {
            LoopMode.Track => "Repeat one",
            LoopMode.Queue => "Repeat all",
            _ => "Repeat: off",
        });
        AutomationProperties.SetName(RepeatButton, repeatLabel);
        ToolTipService.SetToolTip(RepeatButton, repeatLabel);
        var shuffleLabel = WireText.T(ShuffleButton.IsChecked == true ? "Shuffle: on" : "Shuffle: off");
        AutomationProperties.SetName(ShuffleButton, shuffleLabel);
        ToolTipService.SetToolTip(ShuffleButton, shuffleLabel);

        var duration = row is { HasDurationMs: true } ? row.DurationMs : 0;
        _updating = true;
        SeekBar.Maximum = Math.Max(1, duration);
        SeekBar.IsEnabled = connected && row?.Seekable == true && duration > 0 && state?.Fading is null;
        if (_seek.IsRunning && (row?.Key != _seekTrack || !SeekBar.IsEnabled)) _seek.Stop();
        Duration.Text = duration > 0 ? Format.Duration(duration) : row is null ? "0:00" : "";
        _updating = false;
        UpdatePosition();
    }

    private void UpdatePosition()
    {
        if (_seek.IsRunning) return;
        var position = Session.Daemon.Track is null ? 0 : Math.Min(SeekBar.Maximum, Session.Daemon.PositionMs);
        _updating = true;
        SeekBar.Value = position;
        _updating = false;
        Elapsed.Text = Format.Duration((ulong)position);
    }

    private void OnSeekChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (_updating || !SeekBar.IsEnabled) return;
        Elapsed.Text = Format.Duration((ulong)args.NewValue);
        _seekTrack = Session.Daemon.Track?.Key;
        _seekToken = Session.Daemon.PositionToken;
        _seek.Stop();
        _seek.Start();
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

    private void OnShuffle(object sender, RoutedEventArgs args) =>
        Session.Daemon.SetMode(new SetMode { Shuffle = Session.Daemon.State?.Queue?.Shuffle != true });

    private void OnRepeat(object sender, RoutedEventArgs args) => Session.Daemon.SetMode(new SetMode
    {
        Loop = Session.Daemon.State?.Queue?.Loop switch
        {
            LoopMode.Queue => LoopMode.Track,
            LoopMode.Track => LoopMode.None,
            _ => LoopMode.Queue,
        },
    });
}
