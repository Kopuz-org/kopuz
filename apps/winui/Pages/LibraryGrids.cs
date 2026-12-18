using Kopuz.V1;
using Microsoft.UI.Xaml;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

public sealed partial class AlbumsPage : GridPage
{
    private const uint PageSize = 90;

    public AlbumsPage()
    {
        Title = "Albums";
        FilterPlaceholder = "Filter albums";
    }

    public override string? Section => "Albums";

    protected override string[] Orders => ["Title", "Artist", "Year", "Recent"];

    protected override Task LoadAsync(CancellationToken token)
    {
        SetOrders();
        ClearCommands();
        AddCommand("Shuffle all", "", () =>
        {
            Session.Daemon.SetMode(new SetMode { Shuffle = true });
            Session.Daemon.Play(new QueueContext { Filter = new TrackFilter() });
        });
        var query = new AlbumQuery();
        if (Query.Length > 0) query.Search = Query;
        query.Sort.Add(new AlbumOrder
        {
            Field = Order switch
            {
                1 => AlbumOrderField.Artist,
                2 => AlbumOrderField.Year,
                3 => AlbumOrderField.RecentlyAdded,
                _ => AlbumOrderField.Title,
            },
            Descending = Order is 2 or 3,
        });
        Feed<Tile>? feed = null;
        feed = new Feed<Tile>(async (offset, cancel) =>
        {
            var page = await Session.Daemon.Api.GetAlbumsAsync(new AlbumsRequest { Query = query, Page = new Page { Offset = offset, Limit = PageSize } },
                cancellationToken: cancel);
            feed!.Total = page.Total;
            return (page.Albums.Select(Tiles.Album).ToList(), offset + (uint)page.Albums.Count < page.Total);
        }, token);
        ShowFeed(feed, "album", () => Query.Length > 0 ? NoMatches() :
            Message("", "No albums yet", "Albums show up here once Kopuz has read your music.",
                ("Add a music folder", () => _ = Actions.AddMusicFolderAsync(), true)));
        return feed.LoadNextAsync();
    }
}

public sealed partial class ArtistsPage : GridPage
{
    private const uint PageSize = 90;

    public ArtistsPage()
    {
        Title = "Artists";
        FilterPlaceholder = "Filter artists";
    }

    public override string? Section => "Artists";

    protected override string[] Orders => ["Name", "Most songs", "Most albums"];

    protected override Task LoadAsync(CancellationToken token)
    {
        SetOrders();
        var query = new ArtistQuery();
        if (Query.Length > 0) query.Search = Query;
        query.Sort.Add(new ArtistOrder
        {
            Field = Order switch
            {
                1 => ArtistOrderField.TrackCount,
                2 => ArtistOrderField.AlbumCount,
                _ => ArtistOrderField.Name,
            },
            Descending = Order is 1 or 2,
        });
        Feed<Tile>? feed = null;
        feed = new Feed<Tile>(async (offset, cancel) =>
        {
            var page = await Session.Daemon.Api.GetArtistsAsync(new ArtistsRequest { Query = query, Page = new Page { Offset = offset, Limit = PageSize } },
                cancellationToken: cancel);
            feed!.Total = page.Total;
            return (page.Artists.Select(Tiles.Artist).ToList(), offset + (uint)page.Artists.Count < page.Total);
        }, token);
        ShowFeed(feed, "artist", () => Query.Length > 0 ? NoMatches() :
            Message("", "No artists yet", "Artists show up here once Kopuz has read your music."));
        return feed.LoadNextAsync();
    }
}

public sealed partial class GenresPage : GridPage
{
    public GenresPage()
    {
        Title = "Genres";
        FilterPlaceholder = "Filter genres";
    }

    public override string? Section => "Genres";

    protected override async Task LoadAsync(CancellationToken token)
    {
        SetOrders();
        var genres = await Session.Daemon.Api.GetGenresAsync(new GetGenresRequest(), cancellationToken: token);
        var tiles = genres.Genres.Where(genre => genre.Length > 0 && genre.Contains(Query, StringComparison.CurrentCultureIgnoreCase))
            .OrderBy(genre => genre, StringComparer.CurrentCultureIgnoreCase).Select(Tiles.Genre).ToList();
        ShowTiles(tiles, "genre", () => Query.Length > 0 ? NoMatches() :
            Message("", "No genres yet", "Genres come from your songs' tags."));
    }
}

public sealed partial class PlaylistsPage : GridPage
{
    public PlaylistsPage()
    {
        Title = "Playlists";
        FilterPlaceholder = "Filter playlists";
    }

    private string? Folder => Parameter as string;

    public override string? Section => "Playlists";

    protected override bool ReloadsOnPlaylists => true;

    protected override async Task LoadAsync(CancellationToken token)
    {
        SetOrders();
        await Task.CompletedTask;
        var catalog = Session.Playlists;
        var folder = Folder is { } id ? catalog.Folders.FirstOrDefault(entry => entry.Id == id) : null;
        if (folder is not null) SetDataTitle(folder.Name);
        else Title = "Playlists";
        ClearCommands();
        if (Session.CanEditPlaylists)
        {
            AddCommand("New playlist", "", () => _ = CreateHere(), accent: true);
            AddCommand("Import file…", "\uE8E5", async () => { if (await Imports.PlaylistFileAsync() is { } made) Session.Navigate(typeof(DetailPage), new Detail.Playlist(made)); });
            AddCommand("Import from link…", "\uE71B", async () => { if (await Imports.PlaylistLinkAsync() is { } made) Session.Navigate(typeof(DetailPage), new Detail.Playlist(made)); });
            if (Session.Capabilities.Folders && folder is null)
                AddCommand("New folder", "", async () =>
                {
                    var name = await Dialogs.AskNameAsync("New folder", "Folder name", "", "Create");
                    if (name is null) return;
                    await Session.Try(cancel => Session.Daemon.Api.CreatePlaylistFolderAsync(new CreatePlaylistFolderRequest { Name = name },
                        cancellationToken: cancel).ResponseAsync);
                    Reload();
                });
        }
        IEnumerable<PlaylistInfo> playlists = catalog.Playlists;
        var tiles = new List<Tile>();
        if (folder is not null)
        {
            playlists = playlists.Where(playlist => folder.PlaylistIds.Contains(playlist.Id));
        }
        else if (Session.Capabilities.Folders && Query.Length == 0)
        {
            tiles.AddRange(catalog.Folders.Select(Tiles.Folder));
            var filed = catalog.Folders.SelectMany(entry => entry.PlaylistIds).ToHashSet(StringComparer.Ordinal);
            playlists = playlists.Where(playlist => !filed.Contains(playlist.Id));
        }
        tiles.AddRange(playlists.Where(playlist => playlist.Name.Contains(Query, StringComparison.CurrentCultureIgnoreCase)).Select(Tiles.Playlist));
        ShowTiles(tiles, "playlist", () => Query.Length > 0 ? NoMatches() :
            Message("", "No playlists yet", "Make one, then add songs to it from any song's menu.",
                Session.CanEditPlaylists ? [("New playlist", () => _ = CreateHere(), true)] : []));

        // Both New playlist actions create in the folder shown and open what they made.
        async Task CreateHere()
        {
            if (await Actions.CreatePlaylistAsync(folder: folder?.Id) is { } created)
                Session.Navigate(typeof(DetailPage), new Detail.Playlist(created));
        }
    }
}
