using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Kopuz.Controls;

public enum SidePane { None, Queue, Lyrics }

/// <summary>The bar under every page: what plays, the transport, volume, and the side pane and player toggles.</summary>
public sealed partial class PlayerBar : UserControl
{
    private readonly DispatcherQueueTimer _sleepClock;
    private bool _kopuz;
    private bool _subscribed;
    private int _quickGeneration;
    private CancellationTokenSource? _quickLoad;

    public PlayerBar()
    {
        InitializeComponent();
        _sleepClock = DispatcherQueue.CreateTimer();
        _sleepClock.Interval = TimeSpan.FromSeconds(1);
        _sleepClock.Tick += (_, _) => UpdatePills();
        Loaded += (_, _) =>
        {
            if (!_subscribed)
            {
                _subscribed = true;
                Session.Daemon.TrackChanged += Update;
                Session.Daemon.PropertyChanged += OnDaemonPropertyChanged;
                Session.FavoritesChanged += UpdateFavorite;
                Session.SourceChanged += UpdateDevices;
                Session.Daemon.StateChanged += OnStateChanged;
                Session.PluginsChanged += OnPluginsChanged;
                SleepTimer.Changed += UpdatePills;
                Shortcuts.Changed += UpdateShortcutTooltips;
                global::Kopuz.Theme.Changed += OnThemeChanged;
            }
            ApplyLook(_kopuz);
            Update();
            UpdateDevices();
            UpdatePills();
            UpdateShortcutTooltips();
            _ = RefreshQuickAvailabilityAsync();
        };
        Unloaded += (_, _) =>
        {
            _sleepClock.Stop();
            _quickGeneration++;
            _quickLoad?.Cancel();
            if (!_subscribed) return;
            _subscribed = false;
            Session.Daemon.TrackChanged -= Update;
            Session.Daemon.PropertyChanged -= OnDaemonPropertyChanged;
            Session.FavoritesChanged -= UpdateFavorite;
            Session.SourceChanged -= UpdateDevices;
            Session.Daemon.StateChanged -= OnStateChanged;
            Session.PluginsChanged -= OnPluginsChanged;
            SleepTimer.Changed -= UpdatePills;
            Shortcuts.Changed -= UpdateShortcutTooltips;
            global::Kopuz.Theme.Changed -= OnThemeChanged;
        };
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        CoverButton.PointerEntered += (_, _) => ExpandHint.Opacity = Session.Daemon.Track is null ? 0 : 1;
        CoverButton.PointerExited += (_, _) => ExpandHint.Opacity = 0;
    }

    private void OnDaemonPropertyChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected))
        {
            Update();
            UpdateDevices();
            _ = RefreshQuickAvailabilityAsync();
        }
    }

    private void OnPluginsChanged() => _ = RefreshQuickAvailabilityAsync();

    private void OnStateChanged()
    {
        Update();
        UpdateDevices();
        UpdatePills();
    }

    private void OnThemeChanged() => ApplyLook(_kopuz);

    /// <summary>The Kopuz look draws the bar flat on the page with an outlined play button, as the GPUI app does.</summary>
    public void ApplyLook(bool kopuz)
    {
        _kopuz = kopuz;
        Root.Background = kopuz ? new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent) : global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush");
        TransportBar.ApplyLook(kopuz);
        UpdateDevices();
    }

    public bool BorderOnTop
    {
        set => Root.BorderThickness = value ? new Thickness(0, 1, 0, 0) : new Thickness(0, 0, 0, 1);
    }

    public void SetPane(SidePane pane)
    {
        QueueToggle.IsChecked = pane == SidePane.Queue;
        LyricsToggle.IsChecked = pane == SidePane.Lyrics;
    }

    private void ApplyWidth(double width)
    {
        if (width <= 0) return;
        Volume.Compact = width < 1040;
        MiniButton.Visibility = width < 780 ? Visibility.Collapsed : Visibility.Visible;
        FavoriteButton.Visibility = width < 660 || !Session.FavoritesKnown ? Visibility.Collapsed : Visibility.Visible;
        LeftColumn.MinWidth = width < 760 ? 130 : 180;
        RightColumn.Width = width < 860 ? GridLength.Auto : new GridLength(1, GridUnitType.Star);
        UpdatePills();
    }

    internal void RefreshLanguage()
    {
        Update();
        UpdateDevices();
        UpdatePills();
        UpdateShortcutTooltips();
        TransportBar.RefreshLanguage();
        Volume.RefreshLanguage();
    }

    private static string WithShortcut(string label, string id) =>
        Shortcuts.Text(id) is { Length: > 0 } key ? $"{label} ({key})" : label;

    private void UpdateShortcutTooltips()
    {
        ToolTipService.SetToolTip(LyricsToggle, WithShortcut(WireText.T("Lyrics"), "lyrics"));
        ToolTipService.SetToolTip(QueueToggle, WithShortcut(WireText.T("Up next"), "queue"));
        ToolTipService.SetToolTip(MiniButton, WithShortcut(WireText.T("Mini player"), "mini"));
        ToolTipService.SetToolTip(ExpandButton, WithShortcut(WireText.T("Now playing"), "now-playing"));
    }

    private void Update()
    {
        var track = Session.Daemon.Connected ? Session.Daemon.Track : null;
        TitleText.Text = track?.Title ?? WireText.T("Nothing playing");
        ArtistText.Text = track?.Artist ?? (Session.Daemon.Connected ? "" : WireText.T("Not connected"));
        ArtistLink.IsEnabled = track?.Credits.Any(credit => credit.HasKey) == true;
        TitleLink.IsEnabled = MoreButton.IsEnabled = CoverButton.IsEnabled = ExpandButton.IsEnabled = track is not null;
        Art.SetKey(Cover, Art.For(track));
        ToolTipService.SetToolTip(TitleText, track?.Title);
        ToolTipService.SetToolTip(ArtistText, track?.Artist);
        UpdateFavorite();
    }

    private void UpdatePills()
    {
        var narrow = ActualWidth > 0 && ActualWidth < 900;
        var armed = SleepTimer.Armed;
        SleepPill.Visibility = armed && !narrow ? Visibility.Visible : Visibility.Collapsed;
        if (armed)
        {
            SleepPillText.Text = SleepTimer.ShortLabel;
            ToolTipService.SetToolTip(SleepPill, SleepTimer.Label);
            AutomationProperties.SetName(SleepPill, SleepTimer.Label);
            if (!_sleepClock.IsRunning && SleepTimer.Left is not null) _sleepClock.Start();
            else if (_sleepClock.IsRunning && SleepTimer.Left is null) _sleepClock.Stop();
        }
        else if (_sleepClock.IsRunning)
        {
            _sleepClock.Stop();
        }

        var speed = Session.Daemon.Connected ? Session.Daemon.Speed : 1f;
        var customSpeed = Math.Abs(speed - 1f) >= 0.01f;
        SpeedPill.Visibility = customSpeed && !narrow ? Visibility.Visible : Visibility.Collapsed;
        if (customSpeed)
        {
            SpeedPillText.Text = $"{speed:0.##}×";
            var tip = $"{WireText.T("Playback speed")} · {speed:0.##}×";
            ToolTipService.SetToolTip(SpeedPill, tip);
            AutomationProperties.SetName(SpeedPill, tip);
        }
    }

    private async Task RefreshQuickAvailabilityAsync()
    {
        var generation = ++_quickGeneration;
        if (!Session.Daemon.Connected)
        {
            QuickControlsButton.Visibility = Visibility.Collapsed;
            return;
        }
        var has = await PluginPanels.HasQuickControlsAsync(Session.Lifetime);
        if (generation != _quickGeneration || !IsLoaded || !Session.Daemon.Connected) return;
        QuickControlsButton.Visibility = has ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void OnQuickControlsOpening(object? sender, object args)
    {
        var generation = ++_quickGeneration;
        _quickLoad?.Cancel();
        _quickLoad?.Dispose();
        _quickLoad = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        var count = await PluginPanels.PopulateQuickControlsAsync(QuickControlsHost, _quickLoad.Token);
        if (generation != _quickGeneration || !IsLoaded || !Session.Daemon.Connected) return;
        if (count == 0)
            QuickControlsButton.Visibility = Visibility.Collapsed;
    }

    private void UpdateFavorite()
    {
        var track = Session.Daemon.Track;
        var favorite = track is not null && Session.IsFavorite(track.Key);
        FavoriteButton.IsEnabled = track is not null && Session.FavoritesKnown;
        FavoriteButton.IsChecked = favorite;
        FavoriteGlyph.Glyph = favorite ? "\uEB52" : "\uEB51";
        var label = WireText.T(favorite ? "Remove from favorites" : "Add to favorites");
        AutomationProperties.SetName(FavoriteButton, label);
        ToolTipService.SetToolTip(FavoriteButton, WithShortcut(label, "like"));
        ApplyWidth(ActualWidth);
    }

    private void OnTrackContextRequested(UIElement sender, ContextRequestedEventArgs args)
    {
        if (Session.Daemon.Track is null) return;
        Actions.PlayingMenu(MoreMenu);
        UiText.Apply(MoreMenu);
        if (args.TryGetPosition(sender, out var point))
            MoreMenu.ShowAt(sender, new Microsoft.UI.Xaml.Controls.Primitives.FlyoutShowOptions { Position = point });
        else if (sender is FrameworkElement target)
            MoreMenu.ShowAt(target);
        args.Handled = true;
    }

    private void OnMoreOpening(object? sender, object args)
    {
        Actions.PlayingMenu(MoreMenu);
        UiText.Apply(MoreMenu);
    }

    private void OnSleepMenuOpening(object? sender, object args)
    {
        Actions.PopulateSleepTimerMenu(SleepMenu);
        UiText.Apply(SleepMenu);
    }

    private void OnSpeedMenuOpening(object? sender, object args)
    {
        Actions.PopulateSpeedMenu(SpeedMenu);
        UiText.Apply(SpeedMenu);
    }

    private static string OutputGlyph(OutputKind kind) => kind switch
    {
        OutputKind.Wired => "\uE7F6",
        OutputKind.Bluetooth => "\uE702",
        OutputKind.AirPlay or OutputKind.Cast => "\uEC15",
        OutputKind.Display => "\uE7F4",
        OutputKind.Network => "\uE774",
        _ => "\uE7F5",
    };

    private void UpdateDevices()
    {
        DevicesButton.Visibility = Session.Daemon.Connected ? Visibility.Visible : Visibility.Collapsed;
        var state = Session.Daemon.State;
        var remote = state?.External is { HasDevice: true };
        var route = state?.Output;
        DevicesGlyph.Glyph = remote ? "\uEC15" : route is not null ? OutputGlyph(route.Kind) : "\uE7F5";
        DevicesGlyph.Foreground = remote || (route is not null && !route.SystemDefault)
            ? global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush")
            : global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush");
        var label = remote
            ? WireText.F("Playing on { $device }", state!.External.Device)
            : route is not null && route.Name.Length > 0
                ? $"{WireText.T("Output:")} {route.Name}"
                : WireText.T("Audio output and devices");
        AutomationProperties.SetName(DevicesButton, label);
        ToolTipService.SetToolTip(DevicesButton, label);
    }

    /// <summary>Counts menu openings; an answer for an earlier opening, maybe for another source, is dropped.</summary>
    private int _devicesOpening;

    private async void OnDevicesOpening(object? sender, object args)
    {
        var opening = ++_devicesOpening;
        DevicesMenu.Items.Clear();
        if (!Session.Daemon.Connected) return;
        var loading = new MenuFlyoutItem { Text = WireText.T("Loading audio outputs…"), IsEnabled = false };
        DevicesMenu.Items.Add(loading);
        try
        {
            var outputsTask = Session.Daemon.Api.GetOutputDevicesAsync(new GetOutputDevicesRequest(), cancellationToken: Session.Lifetime).ResponseAsync;
            // Daemon-native targets (AirPlay/Cast, Hub) are listed regardless of the active source's own external device capability.
            var listedFor = Session.Source?.Id ?? "";
            var externalTask = Session.Daemon.Api.GetExternalDevicesAsync(
                new ExternalDevicesRequest { SourceId = listedFor },
                cancellationToken: Session.Lifetime).ResponseAsync;

            var outputs = await outputsTask;
            ExternalDeviceList? external = null;
            try { external = await externalTask; }
            catch (Grpc.Core.RpcException) { }
            if (opening != _devicesOpening) return;

            DevicesMenu.Items.Clear();
            var activeRoute = Session.Daemon.State?.Output;
            var configuredDevice = Session.Config?.HasOutputDevice == true ? Session.Config.OutputDevice : null;
            if ((Session.Source?.Id ?? "") != listedFor) external = null;
            // Playing on a target rather than one of this machine's outputs.
            var elsewhere = external?.Devices.Any(device => device.Active) == true
                || activeRoute is { SystemDefault: false } route && outputs.Devices.All(dev => dev.Id != route.Id);
            var homeSource = external is not null ? listedFor : Session.Source?.Id;
            var sysDefault = new RadioMenuFlyoutItem
            {
                Text = WireText.T("System default"),
                GroupName = "output",
                IsChecked = string.IsNullOrEmpty(configuredDevice) && (activeRoute is null || activeRoute.SystemDefault),
            };
            sysDefault.Click += (_, _) => _ = SelectOutputAsync(null, configuredDevice, elsewhere, homeSource);
            DevicesMenu.Items.Add(sysDefault);
            foreach (var dev in outputs.Devices)
            {
                var item = new RadioMenuFlyoutItem
                {
                    Text = dev.Name,
                    GroupName = "output",
                    IsChecked = !string.IsNullOrEmpty(configuredDevice) ? configuredDevice == dev.Id : activeRoute?.Id == dev.Id && !activeRoute.SystemDefault,
                    Icon = new FontIcon { Glyph = OutputGlyph(dev.Kind) },
                };
                item.Click += (_, _) => _ = SelectOutputAsync(dev.Id, configuredDevice, elsewhere, homeSource);
                DevicesMenu.Items.Add(item);
            }

            if (external is not null && external.Devices.Count > 0)
            {
                var sourceId = listedFor;
                DevicesMenu.Items.Add(new MenuFlyoutSeparator());
                var here = new RadioMenuFlyoutItem { Text = WireText.T("This PC"), GroupName = "target", IsChecked = external.Devices.All(device => !device.Active) };
                here.Click += (_, _) => _ = SelectDeviceAsync(sourceId, null);
                DevicesMenu.Items.Add(here);
                foreach (var device in external.Devices)
                {
                    var target = device;
                    var detail = target.Pairing ? WireText.T("Pairing required") : target.Kind;
                    var item = new RadioMenuFlyoutItem
                    {
                        Text = Format.Join(target.Name, detail),
                        GroupName = "target",
                        IsChecked = target.Active,
                        Icon = target.HasOutput ? new FontIcon { Glyph = OutputGlyph(target.Output) } : null,
                    };
                    item.Click += (_, _) =>
                    {
                        if (target.Pairing) _ = PairDeviceAsync(sourceId, target);
                        else _ = SelectDeviceAsync(sourceId, target.Id);
                    };
                    DevicesMenu.Items.Add(item);
                }
            }
            UiText.Apply(DevicesMenu);
        }
        catch (Grpc.Core.RpcException error)
        {
            if (opening == _devicesOpening) loading.Text = Session.DescribeError(error);
        }
        catch (OperationCanceledException)
        {
        }
    }

    /// <summary>A changed output brings playback home once the edit lands; an unchanged one reaches no one, so a
    /// target is left by name instead, as the GPUI app does.</summary>
    private static async Task SelectOutputAsync(string? deviceId, string? configured, bool elsewhere, string? source)
    {
        var changed = (deviceId ?? "") != (configured ?? "");
        if (changed)
        {
            var edit = new ConfigEdit { OutputDevice = new OptionalString() };
            if (!string.IsNullOrEmpty(deviceId)) edit.OutputDevice.Value = deviceId;
            if (!await Session.Edit(edit)) return;
            if (elsewhere && source is not null) await SelectDeviceAsync(source, null);
        }
        else if (elsewhere && source is not null)
        {
            await SelectDeviceAsync(source, null);
        }
    }

    private static async Task SelectDeviceAsync(string source, string? device)
    {
        var request = new SelectExternalDeviceRequest { SourceId = source };
        if (device is not null) request.DeviceId = device;
        await Session.Try(token => Session.Daemon.Api.SelectExternalDeviceAsync(request, cancellationToken: token).ResponseAsync);
    }

    private static async Task PairDeviceAsync(string source, ExternalDevice device)
    {
        // Trigger the receiver to display its pairing PIN before prompting the user.
        if (!await Session.Try(token => Session.Daemon.Api.PairExternalDeviceAsync(
                new PairExternalDeviceRequest { DeviceId = device.Id },
                cancellationToken: token).ResponseAsync))
            return;

        var codeBox = new TextBox
        {
            PlaceholderText = WireText.T("Enter the code shown on the device"),
            MaxLength = 16,
        };
        var body = new StackPanel
        {
            Spacing = 8,
            Children =
            {
                new TextBlock { Text = device.Name, TextWrapping = TextWrapping.Wrap },
                codeBox,
            },
        };
        var paired = await Dialogs.EditAsync(
            "Pairing required",
            body,
            async token =>
            {
                var code = codeBox.Text.Trim();
                if (code.Length == 0) return "Enter the code shown on the device";
                try
                {
                    await Session.Daemon.Api.PairExternalDeviceAsync(
                        new PairExternalDeviceRequest { DeviceId = device.Id, Code = code },
                        cancellationToken: token).ResponseAsync;
                    return null;
                }
                catch (Grpc.Core.RpcException error)
                {
                    // Failed verification consumes the pending pairing; request a fresh PIN for retry.
                    codeBox.Text = "";
                    try
                    {
                        await Session.Daemon.Api.PairExternalDeviceAsync(
                            new PairExternalDeviceRequest { DeviceId = device.Id },
                            cancellationToken: token).ResponseAsync;
                    }
                    catch (Grpc.Core.RpcException)
                    {
                    }
                    return Session.DescribeError(error);
                }
            },
            button: "Pair");
        if (paired) await SelectDeviceAsync(source, device.Id);
    }

    private void OnFavorite(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track is { } track) Session.SetFavorite(track.Key, !Session.IsFavorite(track.Key));
    }

    private void OnOpenNowPlaying(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track is not null) Session.Window.ShowNowPlaying(true);
    }

    private void OnArtist(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track?.Credits.FirstOrDefault(credit => credit.HasKey) is { } credit)
            Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name });
    }

    private void OnQueue(object sender, RoutedEventArgs args) =>
        Session.Window.SetPane(QueueToggle.IsChecked == true ? SidePane.Queue : SidePane.None);

    private void OnLyrics(object sender, RoutedEventArgs args) =>
        Session.Window.SetPane(LyricsToggle.IsChecked == true ? SidePane.Lyrics : SidePane.None);

    private void OnMini(object sender, RoutedEventArgs args) => Session.Window.EnterMiniPlayer();
}
