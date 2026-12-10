using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>A greeting, then shelves: recently added, recently played, favorites, playlists and the source's own feed.</summary>
public sealed partial class HomePage : KopuzPage
{
    public HomePage()
    {
        InitializeComponent();
    }

    public override string? Section => "Home";

    protected override void ShowDisconnected()
    {
        Greeting.Text = Format.Greeting();
        Subtitle.Text = "";
        Shelves.Children.Clear();
        State.Content = Disconnected();
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        Greeting.Text = Format.Greeting();
        Subtitle.Text = Session.Source is { } source ? $"Listening from {source.Name}" : "";
        if (Shelves.Children.Count == 0) State.Content = new ProgressRing { IsActive = true, Margin = new Thickness(0, 48, 0, 0) };

        var recentAlbums = Safe(Session.Daemon.Api.GetRecentlyAddedAlbumsAsync(new Page { Limit = 24 }, cancellationToken: token).ResponseAsync);
        var recentTracks = Safe(Session.Daemon.Api.GetRecentTracksAsync(new Page { Limit = 24 }, cancellationToken: token).ResponseAsync);
        var artists = Safe(Session.Daemon.Api.GetArtistsAsync(new ArtistsRequest
        {
            Query = new ArtistQuery { Sort = { new ArtistOrder { Field = ArtistOrderField.TrackCount, Descending = true } } },
            Page = new Page { Limit = 18 },
        }, cancellationToken: token).ResponseAsync);
        var stats = Safe(Session.Daemon.Api.GetListeningStatsAsync(new ListeningStatsRequest { Days = 30 }, cancellationToken: token).ResponseAsync);
        var feed = Session.Capabilities.Discover
            ? Safe(Session.Daemon.Api.GetCatalogAsync(new CatalogRequest(), cancellationToken: token).ResponseAsync)
            : Task.FromResult<CatalogPage?>(null);
        await Task.WhenAll(recentAlbums, recentTracks, artists, stats, feed);
        token.ThrowIfCancellationRequested();

        var shelves = new List<UIElement>();
        if ((await recentTracks)?.Items is { Count: > 0 } played)
        {
            var tiles = played.DistinctBy(track => track.AlbumId.Length > 0 ? track.AlbumId : track.Key).Take(18)
                .Select(track => track.AlbumId.Length > 0
                    ? new Tile
                    {
                        Title = track.Album.Length > 0 ? track.Album : track.Title, Subtitle = track.Artist, ArtKey = Art.For(track),
                        Glyph = "",
                        Open = () => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId)),
                        Play = () => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = track.AlbumId } }),
                    }
                    : Tiles.Catalog(new CatalogItem { Track = track, Title = track.Title }))
                .ToList();
            shelves.Add(new Shelf("Jump back in", tiles));
        }
        if ((await recentAlbums)?.Albums is { Count: > 0 } albums)
            shelves.Add(new Shelf("Recently added", albums.Select(Tiles.Album).ToList(), () => Session.Navigate(typeof(AlbumsPage), "Recent")));
        if ((await stats)?.Tracks is { Count: > 0 } top)
        {
            var keys = top.Take(24).Select(track => track.Key).ToArray();
            var tracks = await Safe(Session.Daemon.Api.GetTracksByKeysAsync(new TracksByKeysRequest { Keys = { keys } }, cancellationToken: token).ResponseAsync);
            token.ThrowIfCancellationRequested();
            if (tracks?.Items is { Count: > 0 } resolved)
            {
                var playKeys = new QueueContext.Types.TrackKeys { Keys = { resolved.Select(track => track.Key) } };
                var tiles = resolved.Select((track, index) => new Tile
                {
                    Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track),
                    Open = () => Session.Daemon.Play(new QueueContext { Tracks = playKeys }, (uint)index),
                    Play = () => Session.Daemon.Play(new QueueContext { Tracks = playKeys }, (uint)index),
                }).ToList();
                shelves.Add(new Shelf("On repeat", tiles, () => Session.Navigate(typeof(ActivityPage), "Listening"), "Your most played in the last 30 days"));
            }
        }
        if ((await artists)?.Artists is { Count: > 0 } favoriteArtists)
            shelves.Add(new Shelf("Your artists", favoriteArtists.Select(Tiles.Artist).ToList(), () => Session.Navigate(typeof(ArtistsPage))));
        if (Session.Playlists.Playlists.Count > 0)
            shelves.Add(new Shelf("Playlists", Session.Playlists.Playlists.Take(24).Select(Tiles.Playlist).ToList(), () => Session.Navigate(typeof(PlaylistsPage))));
        if ((await feed)?.Shelves is { Count: > 0 } catalog)
            foreach (var shelf in catalog.Where(shelf => shelf.Items.Count > 0).Take(8))
                shelves.Add(new Shelf(shelf.Title, shelf.Items.Select(Tiles.Catalog).ToList(), strapline: shelf.Strapline));

        Shelves.Children.Clear();
        foreach (var shelf in shelves) Shelves.Children.Add(shelf);
        State.Content = shelves.Count > 0 ? null : Welcome();
    }

    private static UIElement Welcome()
    {
        var capabilities = Session.Capabilities;
        var actions = new List<(string, Action, bool)>
        {
            ("Add a music folder", () => _ = Actions.AddMusicFolderAsync(), true),
            ("Connect a service", () => Session.Navigate(typeof(SourcesPage)), false),
        };
        if (capabilities.ScanFolders || capabilities.Sync) actions.Add(("Refresh library", () => _ = Actions.RefreshLibraryAsync(), false));
        return Message("", "Let's get your music in here",
            "Point Kopuz at a folder of music on this PC, or connect Jellyfin, Subsonic, YouTube Music and more.", actions.ToArray());
    }

    private static async Task<T?> Safe<T>(Task<T> call) where T : class
    {
        try
        {
            return await call;
        }
        catch (RpcException error) when (error.StatusCode is StatusCode.Unimplemented or StatusCode.NotFound or StatusCode.FailedPrecondition or StatusCode.Unavailable)
        {
            return null;
        }
    }
}
