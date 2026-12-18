using System.ComponentModel;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Kopuz.Controls;

public sealed partial class VolumeControl : UserControl
{
    private readonly DispatcherQueueTimer _send;
    private bool _updating;

    public VolumeControl()
    {
        InitializeComponent();
        _send = DispatcherQueue.CreateTimer();
        _send.Interval = TimeSpan.FromMilliseconds(120);
        _send.IsRepeating = false;
        _send.Tick += (_, _) => Session.Daemon.SetVolume((float)(VolumeSlider.Value / 100));
        PointerWheelChanged += OnWheel;
        Loaded += (_, _) =>
        {
            Session.Daemon.StateChanged += Update;
            Session.ConfigChanged += Update;
            Session.Daemon.PropertyChanged += OnDaemonChanged;
            Update();
        };
        Unloaded += (_, _) =>
        {
            Session.Daemon.StateChanged -= Update;
            Session.ConfigChanged -= Update;
            Session.Daemon.PropertyChanged -= OnDaemonChanged;
        };
    }

    public double SliderWidth
    {
        get => VolumeSlider.Width;
        set => VolumeSlider.Width = value;
    }

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) Update();
    }

    private void Update()
    {
        var state = Session.Daemon.State;
        var connected = Session.Daemon.Connected;
        MuteButton.IsEnabled = VolumeSlider.IsEnabled = connected;
        var muted = state?.Muted == true;
        var volume = state?.Volume ?? 1;
        VolumeGlyph.Glyph = muted || volume <= 0 ? "" : volume < .34 ? "" : volume < .67 ? "" : "";
        var label = WireText.T(muted ? "Unmute" : "Mute");
        AutomationProperties.SetName(MuteButton, label);
        ToolTipService.SetToolTip(MuteButton, label);
        if (_send.IsRunning || state is null) return;
        _updating = true;
        VolumeSlider.Value = Math.Round(volume * 100);
        _updating = false;
    }

    /// <summary>The wheel nudges the volume by the step the Kopuz settings choose.</summary>
    private void OnWheel(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs args)
    {
        if (!VolumeSlider.IsEnabled) return;
        var step = Session.Config?.VolumeScrollStep is > 0 and var configured ? (configured <= 1 ? configured * 100 : configured) : 5;
        var delta = args.GetCurrentPoint(this).Properties.MouseWheelDelta;
        VolumeSlider.Value = Math.Clamp(VolumeSlider.Value + Math.Sign(delta) * step, 0, 100);
        args.Handled = true;
    }

    private void OnMute(object sender, RoutedEventArgs args) => Session.Daemon.SetMuted(Session.Daemon.State?.Muted != true);

    private void OnVolumeChanged(object sender, RangeBaseValueChangedEventArgs args)
    {
        if (_updating || !VolumeSlider.IsEnabled) return;
        _send.Stop();
        _send.Start();
    }
}
