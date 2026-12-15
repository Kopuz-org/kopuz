using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

public enum SidePane { None, Queue, Lyrics }

/// <summary>The bar under every page: what plays, the transport, volume, and the side pane and player toggles.</summary>
public sealed partial class PlayerBar : UserControl
{
    public PlayerBar()
    {
        InitializeComponent();
        Loaded += (_, _) =>
        {
            Session.Daemon.TrackChanged += Update;
            Session.Daemon.PropertyChanged += (_, args) =>
            {
                if (args.PropertyName == nameof(Daemon.Connected)) Update();
            };
            Session.FavoritesChanged += UpdateFavorite;
            Session.SourceChanged += UpdateDevices;
            Session.Daemon.StateChanged += UpdateDevices;
            Update();
            UpdateDevices();
        };
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        CoverButton.PointerEntered += (_, _) => ExpandHint.Opacity = Session.Daemon.Track is null ? 0 : 1;
        CoverButton.PointerExited += (_, _) => ExpandHint.Opacity = 0;
    }

    /// <summary>The divider faces the page: on top when the bar sits at the bottom, below when it sits at the top.</summary>
    /// <summary>The Kopuz look draws the bar flat on the page with an outlined play button, as the GPUI app does.</summary>
    public void ApplyLook(bool kopuz)
    {
        Root.Background = kopuz ? new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent) : global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush");
        TransportBar.ApplyLook(kopuz);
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

    private void Update()
    {
        var track = Session.Daemon.Connected ? Session.Daemon.Track : null;
        TitleText.Text = track?.Title ?? "Nothing playing";
        ArtistText.Text = track?.Artist ?? (Session.Daemon.Connected ? "" : "Not connected");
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
        var label = favorite ? "Remove from favorites" : "Add to favorites";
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
            ? $"Playing on {state!.External.Device}"
            : route is not null && route.Name.Length > 0
                ? $"Output: {route.Name}"
                : "Audio output and devices";
        AutomationProperties.SetName(DevicesButton, label);
        ToolTipService.SetToolTip(DevicesButton, label);
    }

    private async void OnDevicesOpening(object? sender, object args)
    {
        DevicesMenu.Items.Clear();
        if (!Session.Daemon.Connected) return;
        var loading = new MenuFlyoutItem { Text = "Loading audio outputs…", IsEnabled = false };
        DevicesMenu.Items.Add(loading);
        try
        {
            var outputsTask = Session.Daemon.Api.GetOutputDevicesAsync(new GetOutputDevicesRequest(), cancellationToken: Session.Lifetime).ResponseAsync;
            Task<ExternalDeviceList>? externalTask = Session.Source is { Authenticated: true } src && Session.Capabilities.ExternalDevices
                ? Session.Daemon.Api.GetExternalDevicesAsync(new ExternalDevicesRequest { SourceId = src.Id }, cancellationToken: Session.Lifetime).ResponseAsync
                : null;

            var outputs = await outputsTask;
            ExternalDeviceList? external = null;
            if (externalTask is not null)
            {
                try { external = await externalTask; }
                catch (Grpc.Core.RpcException) { }
            }

            DevicesMenu.Items.Clear();
            var activeRoute = Session.Daemon.State?.Output;
            var configuredDevice = Session.Config?.HasOutputDevice == true ? Session.Config.OutputDevice : null;
            var sysDefault = new RadioMenuFlyoutItem
            {
                Text = "System default",
                GroupName = "output",
                IsChecked = string.IsNullOrEmpty(configuredDevice) && (activeRoute is null || activeRoute.SystemDefault),
            };
            sysDefault.Click += (_, _) => _ = SelectOutputAsync(null);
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
                item.Click += (_, _) => _ = SelectOutputAsync(dev.Id);
                DevicesMenu.Items.Add(item);
            }

            if (external is not null && Session.Source is { } source)
            {
                DevicesMenu.Items.Add(new MenuFlyoutSeparator());
                var here = new RadioMenuFlyoutItem { Text = "This PC", GroupName = "target", IsChecked = external.Devices.All(device => !device.Active) };
                here.Click += (_, _) => _ = SelectDeviceAsync(source.Id, null);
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
                    item.Click += (_, _) => _ = SelectDeviceAsync(source.Id, device.Id);
                    DevicesMenu.Items.Add(item);
                }
            }
        }
        catch (Grpc.Core.RpcException error)
        {
            loading.Text = error.Status.Detail;
        }
    }

    private static async Task SelectOutputAsync(string? deviceId)
    {
        var edit = new ConfigEdit { OutputDevice = new OptionalString() };
        if (!string.IsNullOrEmpty(deviceId)) edit.OutputDevice.Value = deviceId;
        await Session.Try(token => Session.Daemon.Api.EditConfigAsync(new EditConfigRequest { Edits = { edit } }, cancellationToken: token).ResponseAsync);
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
