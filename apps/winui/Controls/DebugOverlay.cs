using System.Text;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>Live diagnostics overlay toggled with Ctrl+Shift+D or from Settings -> About.</summary>
public sealed class DebugOverlay : Grid
{
    private readonly Border _card = new();
    private readonly TextBlock _body = UiText.Skip(new TextBlock
    {
        Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
        TextWrapping = TextWrapping.Wrap,
        IsTextSelectionEnabled = true,
    });

    private readonly DispatcherQueueTimer _timer;

    public DebugOverlay()
    {
        Visibility = Visibility.Collapsed;
        HorizontalAlignment = HorizontalAlignment.Right;
        VerticalAlignment = VerticalAlignment.Top;
        Margin = new Thickness(0, 56, 16, 0);
        MaxWidth = 420;
        Canvas.SetZIndex(this, 18);

        _card.Padding = new Thickness(16);
        _card.CornerRadius = (CornerRadius)Application.Current.Resources["OverlayCornerRadius"];
        _card.Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorTertiaryBrush");
        _card.BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush");
        _card.BorderThickness = new Thickness(1);

        var copy = new Button { Content = WireText.T("Copy"), Padding = new Thickness(10, 4, 10, 4) };
        copy.Click += (_, _) =>
        {
            if (Actions.TryCopyText(_body.Text)) Session.Notify("Copied diagnostics", InfoBarSeverity.Success);
        };
        var close = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(6), Content = new FontIcon { Glyph = "\uE711", FontSize = 12 } };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(close, WireText.T("Close debug overlay"));
        close.Click += (_, _) => Hide();

        var header = new Grid { ColumnSpacing = 8 };
        header.ColumnDefinitions.Add(new ColumnDefinition());
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.Children.Add(new TextBlock { Text = WireText.T("Debug overlay"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
        Grid.SetColumn(copy, 1);
        Grid.SetColumn(close, 2);
        header.Children.Add(copy);
        header.Children.Add(close);

        _card.Child = new StackPanel { Spacing = 8, Children = { header, _body } };
        Children.Add(_card);

        _timer = DispatcherQueue.CreateTimer();
        _timer.Interval = TimeSpan.FromMilliseconds(500);
        _timer.Tick += (_, _) => Refresh();
        Loaded += (_, _) => { global::Kopuz.Theme.Changed += ApplyThemeBrushes; ApplyThemeBrushes(); };
        Unloaded += (_, _) =>
        {
            _timer.Stop();
            global::Kopuz.Theme.Changed -= ApplyThemeBrushes;
        };
    }

    public void SetTopOffset(double top) => Margin = new Thickness(0, Math.Max(16, top), 16, 0);

    private void ApplyThemeBrushes()
    {
        _card.Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorTertiaryBrush");
        _card.BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush");
    }

    public void Toggle()
    {
        if (Visibility == Visibility.Visible) Hide();
        else Show();
    }

    public void Show()
    {
        ApplyThemeBrushes();
        Visibility = Visibility.Visible;
        Refresh();
        _timer.Start();
    }

    public void Hide()
    {
        _timer.Stop();
        Visibility = Visibility.Collapsed;
    }

    private void Refresh()
    {
        var daemon = Session.Daemon;
        var state = daemon.State;
        var track = daemon.Track;
        var sb = new StringBuilder();
        sb.AppendLine($"Daemon: {(daemon.Connected ? "connected" : "disconnected")} ({Daemon.PipeName})");
        sb.AppendLine($"Source: {Session.Source?.Name ?? "none"} ({Session.Source?.Id ?? "-"})");
        sb.AppendLine($"Look/Theme: {Session.Window.Look} / {Session.Config?.Theme ?? "default"} ({Session.Window.Theme})");
        sb.AppendLine($"Locale: {WireText.ActiveLocale}");
        if (state?.Output is { } route)
            sb.AppendLine($"Output: {route.Name} ({route.Kind}, default={route.SystemDefault})");
        if (state is { HasOutputLatencyMs: true })
            sb.AppendLine($"Latency: {state.OutputLatencyMs} ms");
        if (state?.External is { HasDevice: true } ext)
            sb.AppendLine($"External: {ext.Kind} -> {ext.Device}");
        sb.AppendLine($"Playback: {(daemon.Playing ? "playing" : "paused")} @ {Format.Duration(daemon.PositionMs)} | speed {state?.Speed ?? 1.0f:0.##}x");
        if (track is not null)
        {
            var specs = Format.Join(
                track.HasFormat ? track.Format : null,
                track.BitDepth > 0 ? $"{track.BitDepth}-bit" : null,
                track.Khz > 0 ? $"{track.Khz / 1000.0:0.#} kHz" : null,
                track.Bitrate > 0 ? $"{track.Bitrate} kbps" : null);
            sb.AppendLine(specs.Length > 0 ? $"Track: {track.Title} [{track.Key}] ({specs})" : $"Track: {track.Title} [{track.Key}]");
        }
        else
        {
            sb.AppendLine("Track: none");
        }
        _body.Text = sb.ToString().TrimEnd();
    }
}
