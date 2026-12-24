using System.ComponentModel;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Data;
using Microsoft.UI.Xaml.Input;

namespace Kopuz.Controls;

public sealed partial class VolumeControl : UserControl
{
    private readonly DispatcherQueueTimer _send;
    private bool _updating;
    private bool _dragging;
    private double _wheelResidual;
    private double _pendingValue;

    public VolumeControl()
    {
        InitializeComponent();
        var converter = new PercentThumbConverter();
        VolumeSlider.ThumbToolTipValueConverter = converter;
        FlyoutSlider.ThumbToolTipValueConverter = converter;

        VolumeSlider.AddHandler(PointerPressedEvent, new PointerEventHandler((_, _) => _dragging = true), true);
        VolumeSlider.AddHandler(PointerReleasedEvent, new PointerEventHandler((_, _) => EndDrag(VolumeSlider.Value)), true);
        VolumeSlider.AddHandler(PointerCaptureLostEvent, new PointerEventHandler((_, _) => EndDrag(VolumeSlider.Value)), true);
        FlyoutSlider.AddHandler(PointerPressedEvent, new PointerEventHandler((_, _) => _dragging = true), true);
        FlyoutSlider.AddHandler(PointerReleasedEvent, new PointerEventHandler((_, _) => EndDrag(FlyoutSlider.Value)), true);
        FlyoutSlider.AddHandler(PointerCaptureLostEvent, new PointerEventHandler((_, _) => EndDrag(FlyoutSlider.Value)), true);

        _send = DispatcherQueue.CreateTimer();
        _send.Interval = TimeSpan.FromMilliseconds(90);
        _send.IsRepeating = false;
        _send.Tick += (_, _) => CommitVolume(_pendingValue);

        PointerWheelChanged += OnWheel;
        Loaded += (_, _) =>
        {
            Session.Daemon.StateChanged += Update;
            Session.ConfigChanged += Update;
            Session.Daemon.PropertyChanged += OnDaemonChanged;
            Shortcuts.Changed += Update;
            global::Kopuz.Theme.Changed += Update;
            Update();
        };
        Unloaded += (_, _) =>
        {
            Session.Daemon.StateChanged -= Update;
            Session.ConfigChanged -= Update;
            Session.Daemon.PropertyChanged -= OnDaemonChanged;
            Shortcuts.Changed -= Update;
            global::Kopuz.Theme.Changed -= Update;
            _send.Stop();
            _dragging = false;
        };
    }

    public static readonly DependencyProperty CompactProperty = DependencyProperty.Register(
        nameof(Compact), typeof(bool), typeof(VolumeControl),
        new PropertyMetadata(false, (target, args) => ((VolumeControl)target).ApplyCompact((bool)args.NewValue)));

    public bool Compact
    {
        get => (bool)GetValue(CompactProperty);
        set => SetValue(CompactProperty, value);
    }

    public double SliderWidth
    {
        get => VolumeSlider.Width;
        set => VolumeSlider.Width = value;
    }

    public void RefreshLanguage() => Update();

    private void ApplyCompact(bool compact)
    {
        InlinePanel.Visibility = compact ? Visibility.Collapsed : Visibility.Visible;
        CompactButton.Visibility = compact ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) Update();
    }

    private void Update()
    {
        var state = Session.Daemon.State;
        var connected = Session.Daemon.Connected;
        MuteButton.IsEnabled = VolumeSlider.IsEnabled = CompactButton.IsEnabled = FlyoutMuteButton.IsEnabled = FlyoutSlider.IsEnabled = connected;
        var muted = state?.Muted == true;
        var volume = state?.Volume ?? 1;
        var percent = (int)Math.Round(Math.Clamp(volume, 0, 1) * 100);
        var glyph = muted ? "\uE74F"
            : volume <= 0.001 ? "\uE992"
            : volume < 0.34 ? "\uE993"
            : volume < 0.67 ? "\uE994"
            : "\uE995";
        var tint = muted
            ? global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush")
            : global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush");

        VolumeGlyph.Glyph = CompactGlyph.Glyph = FlyoutGlyph.Glyph = glyph;
        VolumeGlyph.Foreground = CompactGlyph.Foreground = FlyoutGlyph.Foreground = tint;

        var muteLabel = WireText.T(muted ? "Unmute" : "Mute");
        var shortcut = Shortcuts.Text("mute");
        var muteTip = shortcut is { Length: > 0 } ? $"{muteLabel} ({shortcut})" : muteLabel;
        AutomationProperties.SetName(MuteButton, muteLabel);
        ToolTipService.SetToolTip(MuteButton, muteTip);
        AutomationProperties.SetName(FlyoutMuteButton, muteLabel);
        ToolTipService.SetToolTip(FlyoutMuteButton, muteTip);

        var volumeTip = muted ? $"{WireText.T("Volume")} · {WireText.T("Muted")}" : $"{WireText.T("Volume")} · {percent}%";
        AutomationProperties.SetName(CompactButton, volumeTip);
        ToolTipService.SetToolTip(CompactButton, volumeTip);

        if (_dragging || _send.IsRunning || state is null) return;
        FlyoutPercent.Text = $"{percent}%";
        _updating = true;
        VolumeSlider.Value = percent;
        FlyoutSlider.Value = percent;
        _updating = false;
    }

    /// <summary>The wheel nudges the volume by the step the Kopuz settings choose, smoothing precision wheel deltas.</summary>
    private void OnWheel(object sender, PointerRoutedEventArgs args)
    {
        if (!VolumeSlider.IsEnabled) return;
        var step = Session.Config?.VolumeScrollStep is > 0 and var configured ? (configured <= 1 ? configured * 100 : configured) : 5;
        var delta = args.GetCurrentPoint(this).Properties.MouseWheelDelta;
        _wheelResidual += (delta / 120.0) * step;
        var whole = Math.Truncate(_wheelResidual);
        if (Math.Abs(whole) >= 1)
        {
            _wheelResidual -= whole;
            var next = Math.Clamp(VolumeSlider.Value + whole, 0, 100);
            SetBothSliders(next);
            QueueVolume(next);
        }
        args.Handled = true;
    }

    private void OnMute(object sender, RoutedEventArgs args) => Session.Daemon.SetMuted(Session.Daemon.State?.Muted != true);

    private void OnVolumeChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (_updating || !VolumeSlider.IsEnabled) return;
        SetBothSliders(args.NewValue);
        QueueVolume(args.NewValue);
    }

    private void OnFlyoutVolumeChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (_updating || !FlyoutSlider.IsEnabled) return;
        SetBothSliders(args.NewValue);
        QueueVolume(args.NewValue);
    }

    private void SetBothSliders(double value)
    {
        _updating = true;
        VolumeSlider.Value = value;
        FlyoutSlider.Value = value;
        FlyoutPercent.Text = $"{(int)Math.Round(value)}%";
        _updating = false;
    }

    private void QueueVolume(double value)
    {
        _pendingValue = value;
        _send.Stop();
        _send.Start();
    }

    private void EndDrag(double value)
    {
        if (!_dragging) return;
        _dragging = false;
        _send.Stop();
        CommitVolume(value);
    }

    private static void CommitVolume(double value) => Session.Daemon.SetVolume((float)(Math.Clamp(value, 0, 100) / 100.0));

    private sealed class PercentThumbConverter : IValueConverter
    {
        public object Convert(object value, Type targetType, object parameter, string language) =>
            value is double d ? $"{(int)Math.Round(d)}%" : "0%";

        public object ConvertBack(object value, Type targetType, object parameter, string language) =>
            throw new NotSupportedException();
    }
}
