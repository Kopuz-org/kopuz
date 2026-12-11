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

    private void OnMoreOpening(object? sender, object args)
    {
        MoreMenu.Items.Clear();
        if (Session.Daemon.Track is not { } track) return;
        if (Session.CanEditPlaylists) Actions.AddPlaylistSubmenu(MoreMenu, [track]);
        if (Session.Capabilities.TrackRadio)
            Actions.Add(MoreMenu, "Start track radio", "", () => Session.Daemon.Play(new QueueContext
            {
                TrackRadio = new QueueContext.Types.Key { Key_ = track.Key },
            }));
        if (Session.Capabilities.DontRecommend && !Session.IsFavorite(track.Key))
            Actions.Add(MoreMenu, "Don't recommend this", "", () => _ = Actions.DontRecommendAsync(track));
        Actions.Separate(MoreMenu);
        if (track.AlbumId.Length > 0)
            Actions.Add(MoreMenu, "Go to album", "", () => Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(track.AlbumId)));
        if (track.Credits.FirstOrDefault(credit => credit.HasKey) is { } credit)
            Actions.Add(MoreMenu, "Go to artist", "", () => Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name }));
        Actions.Separate(MoreMenu);
        Actions.Add(MoreMenu, "Share", "", () => _ = Actions.ShareAsync(track));
        Actions.Add(MoreMenu, "Song info", "", () => _ = Actions.ShowInfoAsync(track));
    }

    private void UpdateDevices()
    {
        var source = Session.Source;
        DevicesButton.Visibility = source is { Authenticated: true } && Session.Capabilities.ExternalDevices ? Visibility.Visible : Visibility.Collapsed;
        var remote = Session.Daemon.State?.External is { HasDevice: true };
        DevicesGlyph.Foreground = remote
            ? (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["AccentTextFillColorPrimaryBrush"]
            : (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorPrimaryBrush"];
    }

    private async void OnDevicesOpening(object? sender, object args)
    {
        DevicesMenu.Items.Clear();
        if (Session.Source is not { } source) return;
        var loading = new MenuFlyoutItem { Text = "Looking for devices…", IsEnabled = false };
        DevicesMenu.Items.Add(loading);
        try
        {
            var devices = await Session.Daemon.Api.GetExternalDevicesAsync(new ExternalDevicesRequest { SourceId = source.Id }, cancellationToken: Session.Lifetime);
            DevicesMenu.Items.Clear();
            var here = new RadioMenuFlyoutItem { Text = "This PC", GroupName = "device", IsChecked = devices.Devices.All(device => !device.Active) };
            here.Click += (_, _) => _ = SelectDeviceAsync(source.Id, null);
            DevicesMenu.Items.Add(here);
            foreach (var device in devices.Devices)
            {
                var item = new RadioMenuFlyoutItem { Text = Format.Join(device.Name, device.Kind), GroupName = "device", IsChecked = device.Active };
                item.Click += (_, _) => _ = SelectDeviceAsync(source.Id, device.Id);
                DevicesMenu.Items.Add(item);
            }
        }
        catch (Grpc.Core.RpcException error)
        {
            loading.Text = error.Status.Detail;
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
