using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

public enum SidePane { None, Queue, Lyrics }

/// <summary>The bar under every page: what plays, the transport, volume, and the side pane and player toggles.</summary>
public sealed partial class PlayerBar : UserControl
{
    private bool _kopuz;
    private bool _subscribed;

    public PlayerBar()
    {
        InitializeComponent();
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
                global::Kopuz.Theme.Changed += OnThemeChanged;
            }
            ApplyLook(_kopuz);
            Update();
            UpdateDevices();
        };
        Unloaded += (_, _) =>
        {
            if (!_subscribed) return;
            _subscribed = false;
            Session.Daemon.TrackChanged -= Update;
            Session.Daemon.PropertyChanged -= OnDaemonPropertyChanged;
            Session.FavoritesChanged -= UpdateFavorite;
            Session.SourceChanged -= UpdateDevices;
            Session.Daemon.StateChanged -= OnStateChanged;
            global::Kopuz.Theme.Changed -= OnThemeChanged;
        };
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        CoverButton.PointerEntered += (_, _) => ExpandHint.Opacity = Session.Daemon.Track is null ? 0 : 1;
        CoverButton.PointerExited += (_, _) => ExpandHint.Opacity = 0;
    }

    private void OnDaemonPropertyChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs args)
    {
        if (args.PropertyName == nameof(Daemon.Connected)) Update();
    }

    private void OnStateChanged()
    {
        Update();
        UpdateDevices();
    }

    private void OnThemeChanged() => ApplyLook(_kopuz);

    /// <summary>The divider faces the page: on top when the bar sits at the bottom, below when it sits at the top.</summary>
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
        Volume.Visibility = width < 980 ? Visibility.Collapsed : Visibility.Visible;
        MiniButton.Visibility = width < 760 ? Visibility.Collapsed : Visibility.Visible;
        FavoriteButton.Visibility = width < 640 || !Session.FavoritesKnown ? Visibility.Collapsed : Visibility.Visible;
        LeftColumn.MinWidth = width < 700 ? 120 : 200;
    }

    internal void RefreshLanguage()
    {
        Update();
        UpdateDevices();
    }

    private void Update()
    {
        var track = Session.Daemon.Connected ? Session.Daemon.Track : null;
        TitleText.Text = track?.Title ?? WireText.T("Nothing playing");
        ArtistText.Text = track?.Artist ?? (Session.Daemon.Connected ? "" : WireText.T("Not connected"));
        ArtistLink.IsEnabled = track?.Credits.Any(credit => credit.HasKey) == true;
        TitleLink.IsEnabled = MoreButton.IsEnabled = track is not null;
        Art.SetKey(Cover, Art.For(track));
        ToolTipService.SetToolTip(TitleText, track?.Title);
        UpdateFavorite();
    }

    private void UpdateFavorite()
    {
        var track = Session.Daemon.Track;
        var favorite = track is not null && Session.IsFavorite(track.Key);
        FavoriteButton.IsEnabled = track is not null && Session.FavoritesKnown;
        FavoriteButton.IsChecked = favorite;
        FavoriteGlyph.Glyph = favorite ? "" : "";
        var label = WireText.T(favorite ? "Remove from favorites" : "Add to favorites");
        AutomationProperties.SetName(FavoriteButton, label);
        ToolTipService.SetToolTip(FavoriteButton, label);
        ApplyWidth(ActualWidth);
    }

    private void OnMoreOpening(object? sender, object args) => Actions.PlayingMenu(MoreMenu);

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
        var loading = new MenuFlyoutItem { Text = "Loading audio outputs…", IsEnabled = false };
        DevicesMenu.Items.Add(loading);
        try
        {
            var outputsTask = Session.Daemon.Api.GetOutputDevicesAsync(new GetOutputDevicesRequest(), cancellationToken: Session.Lifetime).ResponseAsync;
            // Device ids belong to the source they were listed for, so the section stays bound to it.
            var listedFor = Session.Source is { Authenticated: true } src && Session.Capabilities.ExternalDevices ? src.Id : null;
            Task<ExternalDeviceList>? externalTask = listedFor is not null
                ? Session.Daemon.Api.GetExternalDevicesAsync(new ExternalDevicesRequest { SourceId = listedFor }, cancellationToken: Session.Lifetime).ResponseAsync
                : null;

            var outputs = await outputsTask;
            ExternalDeviceList? external = null;
            if (externalTask is not null)
            {
                try { external = await externalTask; }
                catch (Grpc.Core.RpcException) { }
            }
            if (opening != _devicesOpening) return;

            DevicesMenu.Items.Clear();
            var activeRoute = Session.Daemon.State?.Output;
            var configuredDevice = Session.Config?.HasOutputDevice == true ? Session.Config.OutputDevice : null;
            if (listedFor is not null && Session.Source?.Id != listedFor) external = null;
            // Playing on a target rather than one of this machine's outputs.
            var elsewhere = external?.Devices.Any(device => device.Active) == true
                || activeRoute is { SystemDefault: false } route && outputs.Devices.All(dev => dev.Id != route.Id);
            var homeSource = external is not null ? listedFor : Session.Source?.Id;
            var sysDefault = new RadioMenuFlyoutItem
            {
                Text = "System default",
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

            if (external is not null && listedFor is { } sourceId)
            {
                DevicesMenu.Items.Add(new MenuFlyoutSeparator());
                var here = new RadioMenuFlyoutItem { Text = "This PC", GroupName = "target", IsChecked = external.Devices.All(device => !device.Active) };
                here.Click += (_, _) => _ = SelectDeviceAsync(sourceId, null);
                DevicesMenu.Items.Add(here);
                foreach (var device in external.Devices)
                {
                    var item = new RadioMenuFlyoutItem
                    {
                        Text = Format.Join(device.Name, device.Kind),
                        GroupName = "target",
                        IsChecked = device.Active,
                        Icon = device.HasOutput ? new FontIcon { Glyph = OutputGlyph(device.Output) } : null,
                    };
                    item.Click += (_, _) => _ = SelectDeviceAsync(sourceId, device.Id);
                    DevicesMenu.Items.Add(item);
                }
            }
        }
        catch (Grpc.Core.RpcException error)
        {
            if (opening == _devicesOpening) loading.Text = error.Status.Detail;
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
