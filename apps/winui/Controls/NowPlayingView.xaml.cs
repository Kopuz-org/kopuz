using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Kopuz.Controls;

/// <summary>The full-window player: the cover over its own blurred wash, the song, and lyrics or the queue beside it.</summary>
public sealed partial class NowPlayingView : UserControl
{
    private static string _side = "Lyrics";
    private bool _choosing;

    public NowPlayingView()
    {
        InitializeComponent();
        Queue.HeaderVisible = false;
        Loaded += (_, _) =>
        {
            Session.Daemon.TrackChanged += Update;
            Session.FavoritesChanged += UpdateFavorite;
            Session.ConfigChanged += Update;
            Update();
            ApplySide();
        };
        Unloaded += (_, _) =>
        {
            Session.Daemon.TrackChanged -= Update;
            Session.FavoritesChanged -= UpdateFavorite;
            Session.ConfigChanged -= Update;
        };
        SizeChanged += (_, args) => ApplySize(args.NewSize);
        KeyDown += OnKeyDown;
    }

    public void Activate()
    {
        ApplySide();
        Lyrics.Active = _side == "Lyrics";
        Focus(FocusState.Programmatic);
    }

    public void Deactivate()
    {
        Lyrics.Active = false;
        Queue.Show(SidePane.None);
    }

    private void Update()
    {
        var track = Session.Daemon.Track;
        TitleText.Text = track?.Title ?? "Nothing playing";
        ArtistText.Text = track?.Artist ?? "";
        AlbumText.Text = track?.Album ?? "";
        ArtistLink.IsEnabled = track?.Credits.Any(credit => credit.HasKey) == true;
        AlbumLink.Visibility = track?.Album.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        AlbumLink.IsEnabled = track?.AlbumId.Length > 0;
        QualityText.Text = Quality(track);
        var key = Art.For(track);
        Art.SetKey(Cover, key);
        ApplyBackground(key);
        UpdateFavorite();
    }

    /// <summary>The cover, a picture of the user's own, or nothing behind the player, darkened as the settings say.</summary>
    private void ApplyBackground(string? key)
    {
        var config = Session.Config;
        var custom = config?.CustomBackgroundPath is { Length: > 0 } path && File.Exists(path) ? path : null;
        if (custom is not null)
        {
            Art.SetKey(Backdrop, null);
            Backdrop.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri(custom)) { DecodePixelWidth = 1280 };
        }
        else
        {
            if (Art.GetKey(Backdrop) is null) Backdrop.Source = null;
            Art.SetKey(Backdrop, config?.CoverArtBackground != false ? key : null);
        }
        Darken.Opacity = Math.Clamp((config?.CoverArtDarkening ?? 0) / 100.0, 0, 0.95);
    }

    private static string Quality(TrackInfo? track)
    {
        if (track is null) return "";
        var format = track.HasFormat ? track.Format : null;
        var depth = track.BitDepth > 0 ? $"{track.BitDepth}-bit" : null;
        var rate = track.Khz > 0 ? $"{track.Khz / 1000.0:0.#} kHz" : null;
        var bitrate = track.BitDepth == 0 && track.Bitrate > 0 ? $"{track.Bitrate} kbps" : null;
        return Format.Join(format, depth, rate, bitrate);
    }

    private void UpdateFavorite()
    {
        var track = Session.Daemon.Track;
        var favorite = track is not null && Session.IsFavorite(track.Key);
        FavoriteButton.Visibility = Session.FavoritesKnown ? Visibility.Visible : Visibility.Collapsed;
        FavoriteButton.IsChecked = favorite;
        FavoriteGlyph.Glyph = favorite ? "" : "";
    }

    private void ApplySize(Windows.Foundation.Size size)
    {
        var wide = size.Width >= 960;
        SideColumn.Width = wide && _side != "None" ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
        SideHost.Visibility = wide && _side != "None" ? Visibility.Visible : Visibility.Collapsed;
        SideTabs.Visibility = wide ? Visibility.Visible : Visibility.Collapsed;
        var room = Math.Min(wide && _side != "None" ? size.Width / 2 - 80 : size.Width - 96, size.Height - 330);
        var cover = Math.Clamp(room, 160, 520);
        CoverFrame.Width = CoverFrame.Height = cover;
        ArtStack.MaxWidth = Math.Max(cover, 320);
    }

    private void ApplySide()
    {
        _choosing = true;
        SideTabs.SelectedItem = _side switch
        {
            "Queue" => QueueTab,
            "None" => NoneTab,
            _ => LyricsTab,
        };
        _choosing = false;
        Lyrics.Visibility = _side == "Lyrics" ? Visibility.Visible : Visibility.Collapsed;
        Queue.Visibility = _side == "Queue" ? Visibility.Visible : Visibility.Collapsed;
        Lyrics.Active = _side == "Lyrics" && Visibility == Visibility.Visible;
        Queue.Show(_side == "Queue" ? SidePane.Queue : SidePane.None);
        ApplySize(new Windows.Foundation.Size(ActualWidth, ActualHeight));
    }

    private void OnSideChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
        _side = tag;
        ApplySide();
    }

    private void OnMoreOpening(object? sender, object args) => Actions.PlayingMenu(MoreMenu);

    private void OnClose(object sender, RoutedEventArgs args) => Session.Window.ShowNowPlaying(false);

    private void OnKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key != Windows.System.VirtualKey.Escape) return;
        Session.Window.ShowNowPlaying(false);
        args.Handled = true;
    }

    private void OnFavorite(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track is { } track) Session.SetFavorite(track.Key, !Session.IsFavorite(track.Key));
    }

    private void OnArtist(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track?.Credits.FirstOrDefault(credit => credit.HasKey) is not { } credit) return;
        Session.Window.ShowNowPlaying(false);
        Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name });
    }

    private void OnAlbum(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track?.AlbumId is not { Length: > 0 } album) return;
        Session.Window.ShowNowPlaying(false);
        Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(album));
    }
}
