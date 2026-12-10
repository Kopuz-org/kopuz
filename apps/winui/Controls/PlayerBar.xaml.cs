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
            Update();
        };
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        CoverButton.PointerEntered += (_, _) => ExpandHint.Opacity = Session.Daemon.Track is null ? 0 : 1;
        CoverButton.PointerExited += (_, _) => ExpandHint.Opacity = 0;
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
        TitleLink.IsEnabled = track is not null;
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
