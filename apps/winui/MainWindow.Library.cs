using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private bool _settingFacet;
    private bool _settingLibraryFilter;

    private enum LibrarySort { Default, Title, Artist, Album, Year, Recent, MostTracks, MostAlbums }

    private sealed record LibraryOrder(string Label, LibrarySort Sort)
    {
        public override string ToString() => Label;
    }

    private void UpdateLibraryChrome()
    {
        var facet = _route.Name switch
        {
            "Library" => TracksFacet,
            "Albums" => AlbumsFacet,
            "Artists" => ArtistsFacet,
            "Playlists" => PlaylistsFacet,
            _ => null,
        };
        _settingFacet = true;
        LibraryFacets.Visibility = facet is null ? Visibility.Collapsed : Visibility.Visible;
        if (facet is not null) LibraryFacets.SelectedItem = facet;
        _settingFacet = false;

        var sources = _route.Name == "Sources";
        var playlists = _route.Name is "Playlists" or "PlaylistFolder";
        LibraryCommands.Visibility = sources || facet is not null || playlists || _route.Name is "Downloads" or "Jobs" or "Listening"
            ? Visibility.Visible : Visibility.Collapsed;
        AddMusicButton.Label = sources ? "Add source" : playlists ? "New playlist" : "Music sources";
        AddMusicButton.IsEnabled = playlists ? CanEditPlaylists : !sources || Daemon.Connected;
        RefreshLibraryButton.Visibility = facet is not null && _source?.Capabilities is { } capabilities &&
            (capabilities.ScanFolders || capabilities.Sync) ? Visibility.Visible : Visibility.Collapsed;
        DownloadsCommand.Visibility = _source?.Capabilities?.Downloads == true ? Visibility.Visible : Visibility.Collapsed;
        AddFolderCommand.Visibility = sources && _appearance == Appearance.Windows ? Visibility.Visible : Visibility.Collapsed;
        AddFolderCommand.IsEnabled = Daemon.Connected;
        NewPlaylistFolderCommand.Visibility = playlists && ShowPlaylistFolders ? Visibility.Visible : Visibility.Collapsed;
        NewPlaylistFolderCommand.IsEnabled = CanEditPlaylists;
        OfflineCommand.IsEnabled = Daemon.Connected;
        UpdateLibrarySelection();
        UpdateLibraryFilters();
    }

    private void UpdateLibraryFilters()
    {
        _filterRefresh.Stop();
        var visible = _appearance == Appearance.Windows && CanFilterLibrary(_route.Name);
        NativeLibraryFilters.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        if (!visible) return;
        var orders = _route.Name switch
        {
            "Library" or "Favorites" => new[] { new LibraryOrder("Title", LibrarySort.Title), new("Artist", LibrarySort.Artist),
                new("Album", LibrarySort.Album), new("Recently added", LibrarySort.Recent) },
            "Albums" => new[] { new LibraryOrder("Title", LibrarySort.Title), new("Artist", LibrarySort.Artist),
                new("Year", LibrarySort.Year), new("Recently added", LibrarySort.Recent) },
            "Artists" => new[] { new LibraryOrder("Name", LibrarySort.Title), new("Most tracks", LibrarySort.MostTracks),
                new("Most albums", LibrarySort.MostAlbums) },
            _ => Array.Empty<LibraryOrder>(),
        };
        _settingLibraryFilter = true;
        LibraryFilterBox.Text = _route.LibraryQuery;
        LibraryFilterBox.PlaceholderText = _route.Name == "Radio" ? "Search radio stations" : "Filter this view";
        LibrarySortPicker.ItemsSource = orders;
        LibrarySortPicker.SelectedItem = orders.FirstOrDefault(order => order.Sort == _route.Sort) ?? orders.FirstOrDefault();
        LibrarySortPicker.Visibility = orders.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _settingLibraryFilter = false;
    }

    private static bool CanFilterLibrary(string page) =>
        page is "Library" or "Albums" or "Artists" or "Playlists" or "PlaylistFolder" or "Favorites" or "Radio";

    private void OnLibraryFilterChanged(object sender, RoutedEventArgs args)
    {
        if (_ready && !_settingLibraryFilter && _appearance == Appearance.Windows && CanFilterLibrary(_route.Name))
            Restart(_filterRefresh);
    }

    private void ApplyLibraryFilter()
    {
        if (_appearance != Appearance.Windows || !CanFilterLibrary(_route.Name)) return;
        var next = _route with
        {
            LibraryQuery = LibraryFilterBox.Text.Trim(),
            Sort = (LibrarySortPicker.SelectedItem as LibraryOrder)?.Sort ?? LibrarySort.Default,
        };
        if (next == _route) return;
        _route = next;
        _ = LoadPageAsync();
    }

    private static TrackFilter TrackFilterFor(Route route)
    {
        var filter = new TrackFilter
        {
            Sort = route.Sort switch
            {
                LibrarySort.Artist => TrackSort.Artist,
                LibrarySort.Album => TrackSort.Album,
                LibrarySort.Recent => TrackSort.DateAdded,
                LibrarySort.Title => TrackSort.Title,
                _ => TrackSort.Unspecified,
            },
        };
        if (route.Name == "Favorites") filter.Favorite = true;
        if (route.LibraryQuery.Length > 0) filter.Search = route.LibraryQuery;
        return filter;
    }

    private static AlbumQuery AlbumQueryFor(Route route)
    {
        var query = new AlbumQuery();
        if (route.LibraryQuery.Length > 0) query.Search = route.LibraryQuery;
        if (route.Sort != LibrarySort.Default)
        {
            query.Sort.Add(new AlbumOrder
            {
                Field = route.Sort switch
                {
                    LibrarySort.Artist => AlbumOrderField.Artist,
                    LibrarySort.Year => AlbumOrderField.Year,
                    LibrarySort.Recent => AlbumOrderField.RecentlyAdded,
                    _ => AlbumOrderField.Title,
                },
                Descending = route.Sort is LibrarySort.Year or LibrarySort.Recent,
            });
        }
        return query;
    }

    private static ArtistQuery ArtistQueryFor(Route route)
    {
        var query = new ArtistQuery();
        if (route.LibraryQuery.Length > 0) query.Search = route.LibraryQuery;
        if (route.Sort != LibrarySort.Default)
            query.Sort.Add(new ArtistOrder
            {
                Field = route.Sort switch
                {
                    LibrarySort.MostTracks => ArtistOrderField.TrackCount,
                    LibrarySort.MostAlbums => ArtistOrderField.AlbumCount,
                    _ => ArtistOrderField.Name,
                },
                Descending = route.Sort is LibrarySort.MostTracks or LibrarySort.MostAlbums,
            });
        return query;
    }

    private void OnLibraryFacetChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_ready && !_settingFacet && sender.SelectedItem?.Tag is string page && page != _route.Name)
        {
            Navigate(new Route(page));
        }
    }

    private async void OnLibraryAdd(object sender, RoutedEventArgs args)
    {
        if (_route.Name == "Sources") await AddSourceAsync();
        else if (_route.Name is "Playlists" or "PlaylistFolder" && CanEditPlaylists) await CreatePlaylistAsync();
        else OnOpenSources(sender, args);
    }

    private async void OnRefreshLibrary(object sender, RoutedEventArgs args)
    {
        if (!Daemon.Connected || _source?.Capabilities is not { } capabilities) return;
        try
        {
            await Daemon.Api.StartJobAsync(new StartJobRequest
            {
                Kind = capabilities.ScanFolders ? JobKind.Scan : JobKind.LibrarySync,
            }, cancellationToken: _lifetime.Token);
            ShowNotice(capabilities.ScanFolders ? "Scanning music folders…" : "Syncing your library…");
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.AlreadyExists)
        {
            ShowNotice("The library is already refreshing.");
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private static uint? NextPage(uint offset, int count, uint total)
    {
        var next = offset + (uint)count;
        return count > 0 && next < total ? next : null;
    }

    private static string CountTracks(uint count) => count == 1 ? "1 track" : $"{count} tracks";

    private static MusicRow PlaylistRow(PlaylistInfo playlist) =>
        new(playlist.Name, CountTracks((uint)playlist.TrackKeys.Count), "\uE8FD", Value: playlist);

    private void OpenPlaylist(PlaylistInfo playlist) =>
        Navigate(new Route("Playlist", playlist.Id, playlist.Name));

    private void UpdateLibrarySelection()
    {
        var visible = _appearance == Appearance.Windows && _route.Name is "Library" or "Favorites";
        SelectTracksCommand.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        SelectTracksCommand.IsEnabled = Daemon.Connected;
        if (!visible) SelectTracksCommand.IsChecked = false;
        var selecting = visible && SelectTracksCommand.IsChecked == true;
        var selectionMode = selecting ? ListViewSelectionMode.Multiple : ListViewSelectionMode.None;
        if (PageRows.SelectionMode != selectionMode) PageRows.SelectionMode = selectionMode;
        PageRows.IsItemClickEnabled = !selecting;
        PageRows.IsMultiSelectCheckBoxEnabled = selecting;
        QueueSelectionCommand.Visibility = selecting ? Visibility.Visible : Visibility.Collapsed;
        PlaylistSelectionCommand.Visibility = selecting && CanEditPlaylists ? Visibility.Visible : Visibility.Collapsed;
        UpdateSelectionCommands();
    }

    private void OnSelectTracks(object sender, RoutedEventArgs args) => UpdateLibrarySelection();

    private void OnLibrarySelectionChanged(object sender, SelectionChangedEventArgs args)
    {
        if (_ready) UpdateSelectionCommands();
    }

    private void UpdateSelectionCommands()
    {
        var selected = PageRows.SelectedItems.Count > 0 && Daemon.Connected;
        QueueSelectionCommand.IsEnabled = selected;
        PlaylistSelectionCommand.IsEnabled = selected && CanEditPlaylists;
    }

    private TrackInfo[] SelectedLibraryTracks() => PageRows.Items.OfType<MusicRow>()
        .Where(row => PageRows.SelectedItems.Contains(row)).Select(row => row.Value).OfType<TrackInfo>().ToArray();

    private void OnQueueSelection(object sender, RoutedEventArgs args)
    {
        var tracks = SelectedLibraryTracks();
        if (tracks.Length == 0) return;
        var context = new QueueContext.Types.TrackKeys();
        context.Keys.AddRange(tracks.Select(track => track.Key));
        Daemon.ChangeQueue(new QueueContext { Tracks = context }, QueueMode.Append);
    }

    private async void OnPlaylistSelection(object sender, RoutedEventArgs args)
    {
        var tracks = SelectedLibraryTracks();
        if (tracks.Length > 0) await AddTracksToPlaylistAsync(tracks);
    }
}
