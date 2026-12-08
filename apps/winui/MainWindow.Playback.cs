using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Kopuz;

public sealed partial class MainWindow
{
    private sealed record QueueEntry(ulong Revision, uint Position, uint Count);

    private ulong _queueRevision;
    private CancellationTokenSource? _lyricsLoad;
    private List<LyricLine> _timedLyrics = [];
    private HashSet<string> _favoriteKeys = new(StringComparer.Ordinal);
    private bool _favoritesKnown;

    private void OnLyricsToggle(object sender, RoutedEventArgs args)
    {
        if (LyricsToggle.IsChecked == true) QueueToggle.IsChecked = false;
        UpdateSidePanel();
    }

    private void UpdateSidePanel()
    {
        var lyrics = LyricsToggle.IsChecked == true;
        var queue = QueueToggle.IsChecked == true;
        SidePanelTitle.Text = lyrics ? "Lyrics" : "Queue";
        QueueActions.Visibility = queue ? Visibility.Visible : Visibility.Collapsed;
        QueueActions.IsEnabled = Daemon.Connected;
        QueueList.Visibility = queue ? Visibility.Visible : Visibility.Collapsed;
        QueueMessage.Visibility = queue ? Visibility.Visible : Visibility.Collapsed;
        ApplyWidth(Shell.ActualWidth);
        _ = RefreshQueueAsync();
        _ = RefreshLyricsAsync();
    }

    private async Task RefreshLyricsAsync()
    {
        _lyricsLoad?.Cancel();
        _timedLyrics = [];
        SyncedLyrics.ItemsSource = null;
        SyncedLyrics.Visibility = Visibility.Collapsed;
        var open = LyricsToggle.IsChecked == true;
        PlainLyricsPane.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        if (!open) return;

        if (!Daemon.Connected || string.IsNullOrEmpty(_trackKey))
        {
            PlainLyrics.Text = Daemon.Connected ? "Play a track to see its lyrics." : "Connect to Kopuz to see lyrics.";
            return;
        }
        PlainLyrics.Text = "Loading lyrics…";
        using var request = CancellationTokenSource.CreateLinkedTokenSource(_lifetime.Token);
        _lyricsLoad = request;
        try
        {
            var lyrics = await Daemon.Api.GetLyricsAsync(new TrackRef { Key = _trackKey }, cancellationToken: request.Token);
            if (request.IsCancellationRequested) return;
            _timedLyrics = lyrics.Synced.OrderBy(line => line.StartMs).ToList();
            if (_timedLyrics.Count > 0)
            {
                PlainLyricsPane.Visibility = Visibility.Collapsed;
                SyncedLyrics.ItemsSource = _timedLyrics;
                SyncedLyrics.Visibility = Visibility.Visible;
                HighlightLyric(Daemon.PositionMs);
            }
            else
            {
                PlainLyrics.Text = string.IsNullOrWhiteSpace(lyrics.Plain) ? "No lyrics available." : lyrics.Plain;
            }
        }
        catch (RpcException error) when (!request.IsCancellationRequested)
        {
            PlainLyrics.Text = error.StatusCode == StatusCode.NotFound ? "No lyrics available." : error.Status.Detail;
        }
        catch (RpcException)
        {
        }
        finally
        {
            if (ReferenceEquals(_lyricsLoad, request)) _lyricsLoad = null;
        }
    }

    private void HighlightLyric(ulong position)
    {
        if (_timedLyrics.Count == 0) return;
        var index = _timedLyrics.FindLastIndex(line => line.StartMs <= position &&
            (!line.HasEndMs || position < line.EndMs));
        if (SyncedLyrics.SelectedIndex == index) return;
        SyncedLyrics.SelectedIndex = index;
        if (index >= 0) SyncedLyrics.ScrollIntoView(_timedLyrics[index]);
    }

    private void OnLyricClick(object sender, ItemClickEventArgs args)
    {
        if (SeekBar.IsEnabled && args.ClickedItem is LyricLine line) Daemon.Seek(line.StartMs);
    }

    private async Task RefreshFavoritesAsync(CancellationToken token)
    {
        try
        {
            var favorites = await Daemon.Api.GetFavoritesAsync(new GetFavoritesRequest(), cancellationToken: token);
            if (token.IsCancellationRequested || !Daemon.Connected) return;
            _favoriteKeys = new HashSet<string>(favorites.Refs, StringComparer.Ordinal);
            _favoritesKnown = true;
            UpdateNowPlayingActions(CurrentTrack());
        }
        catch (RpcException)
        {
            if (!token.IsCancellationRequested)
            {
                _favoritesKnown = false;
                UpdateNowPlayingActions(CurrentTrack());
            }
        }
    }

    private void OnQueueItemClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is MusicRow { Value: QueueEntry entry })
            EditQueueRow(entry, new QueueEditRequest { Jump = new QueueEditRequest.Types.Jump { Index = entry.Position } });
    }

    private void EditQueueRow(QueueEntry entry, QueueEditRequest edit)
    {
        if (Daemon.Connected && entry.Revision == _queueRevision) Daemon.EditQueue(edit);
    }

    private void OnShuffleUpcoming(object sender, RoutedEventArgs args) =>
        Daemon.EditQueue(new QueueEditRequest { ShuffleUpcoming = new QueueEditRequest.Types.ShuffleUpcoming() });

    private void OnClearUpcoming(object sender, RoutedEventArgs args) =>
        Daemon.EditQueue(new QueueEditRequest { ClearUpcoming = new QueueEditRequest.Types.ClearUpcoming() });

    private void OnRestoreQueue(object sender, RoutedEventArgs args) =>
        Daemon.EditQueue(new QueueEditRequest { UndoReplace = new QueueEditRequest.Types.UndoReplace() });

    private void OnMusicRowContext(UIElement sender, ContextRequestedEventArgs args)
    {
        if (!Daemon.Connected || sender is not FrameworkElement { DataContext: MusicRow row } anchor) return;
        var menu = new MenuFlyout();
        switch (row.Value)
        {
            case TrackInfo track:
                var keys = new QueueContext.Types.TrackKeys { Keys = { track.Key } };
                var context = new QueueContext { Tracks = keys };
                AddMenuAction(menu, "Play next", () => Daemon.ChangeQueue(context, QueueMode.PlayNext));
                AddMenuAction(menu, "Add to queue", () => Daemon.ChangeQueue(context, QueueMode.Append));
                if (_favoritesKnown)
                {
                    var favorite = _favoriteKeys.Contains(track.Key);
                    AddMenuAction(menu, favorite ? "Remove from favorites" : "Add to favorites",
                        () => Daemon.SetFavorite(track.Key, !favorite));
                }
                if (_source?.Capabilities?.TrackRadio == true)
                    AddMenuAction(menu, "Start track radio", () => Daemon.Play(new QueueContext
                    {
                        TrackRadio = new QueueContext.Types.Key { Key_ = track.Key },
                    }));
                if (_source?.Capabilities?.Downloads == true)
                    AddMenuAction(menu, track.Offline ? "Remove download" : "Download", () => _ = ChangeDownloadAsync(track));
                if (CanEditPlaylists)
                    AddMenuAction(menu, "Add to playlist", () => _ = AddTrackToPlaylistAsync(track));
                if (_source?.Capabilities?.EditTags == true && track.Kind == TrackKind.Normal)
                    AddMenuAction(menu, "Edit track details", () => _ = EditMetadataAsync(track));
                AddPlaylistTrackActions(menu, row);
                break;
            case PlaylistInfo playlist:
                if (CanEditPlaylists)
                {
                    AddMenuAction(menu, "Rename playlist", () => _ = RenamePlaylistAsync(playlist));
                    AddMenuAction(menu, "Delete playlist", () => _ = DeletePlaylistAsync(playlist));
                    if (ShowPlaylistFolders)
                        AddMenuAction(menu, "Move to folder", () => _ = PickPlaylistFolderAsync(playlist));
                }
                if (_source?.Capabilities?.PlaylistRadio == true)
                    AddMenuAction(menu, "Start playlist radio", () => Daemon.Play(new QueueContext
                    {
                        PlaylistRadio = new QueueContext.Types.Id { Id_ = playlist.Id },
                    }));
                if (menu.Items.Count == 0) return;
                break;
            case PlaylistFolderInfo folder when ShowPlaylistFolders && CanEditPlaylists:
                AddMenuAction(menu, "Rename folder", () => _ = SavePlaylistFolderAsync(folder));
                AddMenuAction(menu, "Delete folder", () => _ = DeletePlaylistFolderAsync(folder));
                break;
            case RadioStationInfo station when _appearance == Appearance.Windows:
                AddStationActions(menu, station);
                break;
            case QueueEntry entry:
                if (entry.Position > 0) AddMenuAction(menu, "Move up", () => MoveQueueEntry(entry, entry.Position - 1));
                if (entry.Position + 1 < entry.Count) AddMenuAction(menu, "Move down", () => MoveQueueEntry(entry, entry.Position + 1));
                AddMenuAction(menu, "Remove from queue", () => EditQueueRow(entry, new QueueEditRequest
                {
                    Remove = new QueueEditRequest.Types.Remove { Index = entry.Position },
                }));
                break;
            default:
                return;
        }
        if (args.TryGetPosition(anchor, out var position)) menu.ShowAt(anchor, position);
        else menu.ShowAt(anchor);
        args.Handled = true;
    }

    private void MoveQueueEntry(QueueEntry entry, uint to) => EditQueueRow(entry, new QueueEditRequest
    {
        Move = new QueueEditRequest.Types.Move { From = entry.Position, To = to },
    });

    private static void AddMenuAction(MenuFlyout menu, string label, Action action)
    {
        var item = new MenuFlyoutItem { Text = label };
        item.Click += (_, _) => action();
        menu.Items.Add(item);
    }
}
