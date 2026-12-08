using Kopuz.V1;
using Microsoft.UI.Xaml;

namespace Kopuz;

public sealed partial class MainWindow
{
    private TrackInfo? CurrentTrack() => Daemon.Connected ? Daemon.State?.Fading?.Row ?? Daemon.State?.Row : null;

    private void OnOpenNowPlaying(object sender, RoutedEventArgs args) =>
        Navigate(new Route("NowPlaying", Title: "Now playing"));

    private void OnOpenNowPlayingAlbum(object sender, RoutedEventArgs args)
    {
        if (CurrentTrack() is { AlbumId.Length: > 0 } track)
            Navigate(new Route("Album", track.AlbumId, track.Album));
    }

    private void OnNowPlayingFavorite(object sender, RoutedEventArgs args)
    {
        if (CurrentTrack() is not { } track || !_favoritesKnown) return;
        var wasFavorite = _favoriteKeys.Contains(track.Key);
        NowPlayingFavorite.IsChecked = wasFavorite;
        Daemon.SetFavorite(track.Key, !wasFavorite);
    }

    private void OnShowNowPlayingLyrics(object sender, RoutedEventArgs args)
    {
        LyricsToggle.IsChecked = LyricsToggle.IsChecked != true;
        OnLyricsToggle(sender, args);
    }

    private void OnShowNowPlayingQueue(object sender, RoutedEventArgs args)
    {
        QueueToggle.IsChecked = QueueToggle.IsChecked != true;
        OnQueueToggle(sender, args);
    }

    private void UpdateNowPlayingActions(TrackInfo? track)
    {
        NowPlayingFavorite.IsEnabled = _favoritesKnown && track is not null;
        NowPlayingFavorite.IsChecked = track is not null && _favoriteKeys.Contains(track.Key);
        OpenNowPlayingAlbum.IsEnabled = track is { AlbumId.Length: > 0 };
    }
}
