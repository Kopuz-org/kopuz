using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private bool CanEditPlaylists => Daemon.Connected && _source?.Capabilities?.Playlists
        is PlaylistCapability.AddRemove or PlaylistCapability.Reorder;
    private bool ShowPlaylistFolders => _appearance == Appearance.Windows && _source?.Capabilities?.Folders == true;
    private (string Id, string[] Keys)? _playlistSnapshot;

    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadPlaylistsAsync(Route route, CancellationToken token)
    {
        var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: token);
        var playlists = catalog.Playlists.Where(item => item.Name.Contains(route.LibraryQuery, StringComparison.CurrentCultureIgnoreCase));
        if (!ShowPlaylistFolders) return (playlists.Select(PlaylistRow), null, "");
        if (route.Name == "PlaylistFolder")
        {
            var ids = catalog.Folders.FirstOrDefault(folder => folder.Id == route.Id)?.PlaylistIds;
            if (ids is null) return ([], null, "");
            return (playlists.Where(item => ids.Contains(item.Id)).Select(PlaylistRow), null, "");
        }
        var folders = catalog.Folders.Where(folder => folder.Name.Contains(route.LibraryQuery, StringComparison.CurrentCultureIgnoreCase))
            .Select(folder => new MusicRow(folder.Name, folder.PlaylistIds.Count == 1 ? "1 playlist" : $"{folder.PlaylistIds.Count} playlists",
                "\uE8B7", Value: folder));
        if (route.LibraryQuery.Length == 0)
        {
            var filed = catalog.Folders.SelectMany(folder => folder.PlaylistIds).ToHashSet(StringComparer.Ordinal);
            playlists = playlists.Where(item => !filed.Contains(item.Id));
        }
        return (folders.Concat(playlists.Select(PlaylistRow)), null, "");
    }

    private async Task<(IEnumerable<MusicRow>, uint?, string)> ReadPlaylistAsync(Route route, uint offset, CancellationToken token)
    {
        var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: token);
        var playlist = catalog.Playlists.FirstOrDefault(item => item.Id == route.Id);
        if (playlist is null || token.IsCancellationRequested) return ([], null, "");

        var keys = playlist.TrackKeys.ToArray();
        var request = new TracksByKeysRequest();
        request.Keys.AddRange(keys.Skip((int)offset).Take((int)PageSize));
        if (request.Keys.Count == 0) return ([], null, "");
        var result = await Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
        if (token.IsCancellationRequested) return ([], null, "");
        _playlistSnapshot = (playlist.Id, keys);

        var positions = request.Keys.Select((key, index) => (key, index: offset + (uint)index))
            .GroupBy(entry => entry.key, StringComparer.Ordinal)
            .ToDictionary(entries => entries.Key, entries => new Queue<uint>(entries.Select(entry => entry.index)), StringComparer.Ordinal);
        var rows = result.Items.Select(track =>
        {
            var row = TrackRow(track);
            return positions.TryGetValue(track.Key, out var matching) && matching.TryDequeue(out var index)
                ? row with { PlaylistIndex = index } : row;
        }).ToArray();
        return (rows, NextPage(offset, request.Keys.Count, (uint)keys.Length), "");
    }

    private async Task CreatePlaylistAsync(IEnumerable<string>? trackKeys = null)
    {
        var name = new TextBox { Header = "Playlist name" };
        var fields = new SourceFields();
        fields.Body.Children.Add(name);
        var folderId = _route.Name == "PlaylistFolder" ? _route.Id : null;
        PlaylistId? created = null;
        await EditSourceDialogAsync("New playlist", fields, async token =>
        {
            var value = name.Text.Trim();
            if (value.Length == 0) return "Enter a playlist name.";
            var request = new CreatePlaylistRequest { Name = value };
            if (trackKeys is not null) request.Keys.AddRange(trackKeys);
            created = await Daemon.Api.CreatePlaylistAsync(request, cancellationToken: token);
            return null;
        }, "Create");
        if (folderId is not null && created is not null) await MovePlaylistToFolderAsync(created.Id, folderId);
    }

    private Task AddTrackToPlaylistAsync(TrackInfo track) => AddTracksToPlaylistAsync([track]);

    private async Task AddTracksToPlaylistAsync(TrackInfo[] tracks)
    {
        try
        {
            var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: _lifetime.Token);
            if (catalog.Playlists.Count == 0)
            {
                await CreatePlaylistAsync(tracks.Select(track => track.Key));
                return;
            }
            var choices = new ComboBox
            {
                Header = "Playlist", DisplayMemberPath = nameof(PlaylistInfo.Name), ItemsSource = catalog.Playlists,
                SelectedIndex = 0, HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            var title = tracks.Length == 1 ? $"Add {tracks[0].Title} to a playlist" : $"Add {tracks.Length} tracks to a playlist";
            var dialog = SourceDialog(title, choices, "Add");
            dialog.SecondaryButtonText = "New playlist";
            var outcome = await dialog.ShowAsync();
            if (outcome == ContentDialogResult.Secondary)
            {
                await CreatePlaylistAsync(tracks.Select(track => track.Key));
            }
            else if (outcome == ContentDialogResult.Primary && choices.SelectedItem is PlaylistInfo selected)
            {
                var request = new AddPlaylistTracksRequest { Id = selected.Id };
                request.Keys.AddRange(tracks.Select(track => track.Key));
                await Daemon.Api.AddPlaylistTracksAsync(request, cancellationToken: _lifetime.Token);
                ShowNotice($"Added to {selected.Name}.");
                await RefreshCatalogAsync();
            }
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task RenamePlaylistAsync(PlaylistInfo playlist)
    {
        var name = new TextBox { Header = "Playlist name", Text = playlist.Name };
        var fields = new SourceFields();
        fields.Body.Children.Add(name);
        await EditSourceDialogAsync("Rename playlist", fields, async token =>
        {
            var value = name.Text.Trim();
            if (value.Length == 0) return "Enter a playlist name.";
            await Daemon.Api.RenamePlaylistAsync(new RenamePlaylistRequest { Id = playlist.Id, Name = value },
                cancellationToken: token);
            if (_route.Name == "Playlist" && _route.Id == playlist.Id)
            {
                _route = _route with { Title = value };
                UpdateNavigation();
            }
            return null;
        });
    }

    private async Task DeletePlaylistAsync(PlaylistInfo playlist)
    {
        try
        {
            var dialog = SourceDialog($"Delete {playlist.Name}?", new TextBlock
            {
                Text = "This removes the playlist from your library. Its tracks will stay in the library.",
                TextWrapping = TextWrapping.Wrap,
            }, "Delete playlist");
            dialog.DefaultButton = ContentDialogButton.Close;
            if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            await Daemon.Api.DeletePlaylistAsync(new PlaylistId { Id = playlist.Id }, cancellationToken: _lifetime.Token);
            if (_route.Name == "Playlist" && _route.Id == playlist.Id) Navigate(new Route("Playlists"));
            await RefreshCatalogAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async void OnNewPlaylistFolder(object sender, RoutedEventArgs args)
    {
        if (!ShowPlaylistFolders || !CanEditPlaylists) return;
        await SavePlaylistFolderAsync(null);
    }

    private async Task SavePlaylistFolderAsync(PlaylistFolderInfo? folder)
    {
        var name = new TextBox { Header = "Folder name", Text = folder?.Name ?? "" };
        var fields = new SourceFields();
        fields.Body.Children.Add(name);
        await EditSourceDialogAsync(folder is null ? "New playlist folder" : "Rename playlist folder", fields, async token =>
        {
            var value = name.Text.Trim();
            if (value.Length == 0) return "Enter a folder name.";
            if (folder is null)
                await Daemon.Api.CreatePlaylistFolderAsync(new CreatePlaylistFolderRequest { Name = value }, cancellationToken: token);
            else
                await Daemon.Api.RenamePlaylistFolderAsync(new RenamePlaylistFolderRequest { Id = folder.Id, Name = value },
                    cancellationToken: token);
            return null;
        }, folder is null ? "Create" : "Save");
    }

    private async Task DeletePlaylistFolderAsync(PlaylistFolderInfo folder)
    {
        try
        {
            var dialog = SourceDialog($"Delete {folder.Name}?", new TextBlock
            {
                Text = "The playlists will return to the main Playlists view.",
                TextWrapping = TextWrapping.Wrap,
            }, "Delete folder");
            dialog.DefaultButton = ContentDialogButton.Close;
            if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            await Daemon.Api.DeletePlaylistFolderAsync(new PlaylistFolderId { Id = folder.Id }, cancellationToken: _lifetime.Token);
            await RefreshCatalogAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task PickPlaylistFolderAsync(PlaylistInfo playlist)
    {
        try
        {
            var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: _lifetime.Token);
            var folders = catalog.Folders.Select(folder => new SettingChoice<string>(folder.Name, folder.Id))
                .Prepend(new SettingChoice<string>("No folder", "")).ToArray();
            var original = catalog.Folders.FirstOrDefault(folder => folder.PlaylistIds.Contains(playlist.Id))?.Id ?? "";
            var choice = new ComboBox
            {
                Header = "Folder", ItemsSource = folders, SelectedItem = folders.FirstOrDefault(folder => folder.Value == original),
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            if (await SourceDialog("Move playlist", choice, "Move").ShowAsync() == ContentDialogResult.Primary &&
                choice.SelectedItem is SettingChoice<string> selected && selected.Value != original)
                await MovePlaylistToFolderAsync(playlist.Id, selected.Value.Length == 0 ? null : selected.Value);
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task MovePlaylistToFolderAsync(string playlist, string? folder)
    {
        try
        {
            var move = new MovePlaylistRequest { PlaylistId = playlist };
            if (folder is not null) move.FolderId = folder;
            await Daemon.Api.MovePlaylistAsync(move, cancellationToken: _lifetime.Token);
            await RefreshCatalogAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private void AddPlaylistTrackActions(MenuFlyout menu, MusicRow row)
    {
        if (_appearance != Appearance.Windows || !CanEditPlaylists || _route.Name != "Playlist" ||
            _playlistSnapshot is not { } snapshot || snapshot.Id != _route.Id || row.PlaylistIndex is not uint index)
            return;
        AddMenuAction(menu, "Remove from playlist", () => _ = EditPlaylistTrackAsync(snapshot, index, null));
        if (_source?.Capabilities?.Playlists != PlaylistCapability.Reorder) return;
        if (index > 0) AddMenuAction(menu, "Move up in playlist", () => _ = EditPlaylistTrackAsync(snapshot, index, index - 1));
        if (index + 1 < snapshot.Keys.Length)
            AddMenuAction(menu, "Move down in playlist", () => _ = EditPlaylistTrackAsync(snapshot, index, index + 1));
    }

    private async Task EditPlaylistTrackAsync((string Id, string[] Keys) snapshot, uint index, uint? destination)
    {
        try
        {
            var token = _lifetime.Token;
            var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: token);
            var actual = catalog.Playlists.FirstOrDefault(playlist => playlist.Id == snapshot.Id);
            if (actual is null || !actual.TrackKeys.SequenceEqual(snapshot.Keys, StringComparer.Ordinal))
            {
                ShowNotice("The playlist changed. The latest order has been reloaded.", InfoBarSeverity.Warning);
                await RefreshCatalogAsync();
                return;
            }
            if (destination is uint to)
                await Daemon.Api.ReorderPlaylistAsync(new ReorderPlaylistRequest { Id = snapshot.Id, From = index, To = to },
                    cancellationToken: token);
            else
                await Daemon.Api.RemovePlaylistTrackAsync(new RemovePlaylistTrackRequest { Id = snapshot.Id, Index = index },
                    cancellationToken: token);
            await RefreshCatalogAsync();
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }
}
