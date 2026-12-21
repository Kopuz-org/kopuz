using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>An artist: portrait and commands, about, albums, related artists, then their songs.</summary>
public sealed partial class ArtistPage : KopuzPage
{
    private const uint PageSize = 100;
    private TrackSet? _set;
    private Func<Task>? _loadMore;

    public ArtistPage()
    {
        InitializeComponent();
        TrackDrag.Enable(List);
        SizeChanged += (_, args) =>
        {
            var narrow = args.NewSize.Width < 640;
            Portrait.Width = Portrait.Height = narrow ? 120 : 200;
            Hero.Padding = new Thickness(narrow ? 20 : 36, 40, narrow ? 20 : 36, 0);
        };
    }

    private ArtistInfo? Artist => Parameter as ArtistInfo;

    protected override void ShowDisconnected()
    {
        List.ItemsSource = null;
        State.Content = Disconnected();
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        if (Artist is not { } artist) return;
        KindText.Text = global::Kopuz.Theme.Windows ? "Artist" : "ARTIST";
        var key = artist.Key;
        NameText.Text = artist.Name;
        Art.SetKey(PortraitBrush, key.Length > 0 ? $"artist:{key}" : null);
        RadioButton.Visibility = Session.Capabilities.ArtistRadio && key.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        Shelves.Children.Clear();
        PluginBlocks.Children.Clear();
        AboutCard.Visibility = Visibility.Collapsed;
        State.Content = null;
        if (key.Length > 0) _ = PluginPanels.PopulateAsync(PluginBlocks, PanelPlace.Artist, new RenderPluginPanelRequest { ArtistKey = key }, token);

        var detailCall = Session.Daemon.Api.GetArtistAsync(new ArtistRequest { Key = key }, cancellationToken: token).ResponseAsync;
        var albumsCall = Session.Daemon.Api.GetAlbumsAsync(new AlbumsRequest
        {
            Query = new AlbumQuery { ArtistKey = key, Sort = { new AlbumOrder { Field = AlbumOrderField.Year, Descending = true } } },
            Page = new Page { Limit = 60 },
        }, cancellationToken: token).ResponseAsync;

        var set = Track(new TrackSet(TrackColumns.Library, () => new QueueContext { ArtistKey = key }));
        _set = set;
        List.ItemsSource = set.Items;
        uint total = 0;
        async Task LoadPage()
        {
            var page = await Session.Daemon.Api.GetArtistTracksAsync(new ArtistTracksRequest
            {
                Key = key, Page = new Page { Offset = (uint)set.Items.Count, Limit = PageSize },
            }, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            total = page.Total;
            foreach (var track in page.Items) set.Add(track);
            MoreRowsButton.Visibility = set.Items.Count < total ? Visibility.Visible : Visibility.Collapsed;
        }
        await LoadPage();
        _loadMore = LoadPage;

        ArtistDetail? detail = null;
        try { detail = await detailCall; } catch (RpcException) when (!token.IsCancellationRequested) { }
        var albums = await albumsCall;
        token.ThrowIfCancellationRequested();
        var info = detail?.Info ?? artist;
        if (info.Name.Length > 0) NameText.Text = info.Name;
        MetaText.Text = Format.Join(
            albums.Total > 0 ? Format.Count(albums.Total, "album") : null,
            total > 0 ? Format.Count(total, "song") : null);
        if (albums.Albums.Count > 0)
            Shelves.Children.Add(new Shelf("Albums", albums.Albums.Select(Tiles.Album).ToList()));
        SongsTitle.Visibility = set.Items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        PlayButton.IsEnabled = set.Items.Count > 0;

        if (Session.Capabilities.ArtistInfo && key.Length > 0)
        {
            try
            {
                var about = (await Session.Daemon.Api.GetArtistInfoAsync(new ArtistRequest { Key = key }, cancellationToken: token)).About;
                if (token.IsCancellationRequested) return;
                if (about is not null)
                {
                    if (about.HasBiography && about.Biography.Trim().Length > 0)
                    {
                        AboutText.Text = about.Biography.Trim();
                        AboutCard.Visibility = Visibility.Visible;
                        AboutText.MaxLines = 5;
                        AboutMore.Visibility = Visibility.Visible;
                    }
                    var similar = about.Similar.Where(entry => entry.HasKey).Take(18)
                        .Select(entry => Tiles.Artist(new ArtistInfo { Key = entry.Key, Name = entry.Name, Artwork = new ArtworkRef() })).ToList();
                    if (similar.Count > 0) Shelves.Children.Add(new Shelf("Fans also like", similar));
                }
            }
            catch (RpcException) when (!token.IsCancellationRequested)
            {
            }
        }
    }

    private void OnPlay(object sender, RoutedEventArgs args) => _set?.Play();

    private void OnShuffle(object sender, RoutedEventArgs args) => _set?.Play(0, shuffle: true);

    private void OnRadio(object sender, RoutedEventArgs args)
    {
        if (Artist is { Key.Length: > 0 } artist)
            Session.Daemon.Play(new QueueContext { ArtistRadio = new QueueContext.Types.Key { Key_ = artist.Key } });
    }

    private void OnMoreOpening(object? sender, object args)
    {
        MoreMenu.Items.Clear();
        if (Artist is not { Key.Length: > 0 } artist) return;
        var artistKey = artist.Key;
        if (_set is { Items.Count: > 0 } && Session.CanEditPlaylists)
            Actions.AddPlaylistSubmenu(MoreMenu, () => AllArtistTracksAsync(artistKey));
        if (Session.Capabilities.Downloads && _set is { Items.Count: > 0 })
            Actions.Add(MoreMenu, "Download all", "\uE896", () => _ = DownloadAllAsync(artistKey));
        if (Session.Capabilities.EditTags)
            Actions.Add(MoreMenu, "Change photo…", "\uE91B", () => _ = Actions.UploadArtworkAsync(new ArtworkTarget { ArtistKey = artistKey }));
        if (MoreMenu.Items.Count == 0) MoreMenu.Items.Add(new MenuFlyoutItem { Text = "Nothing else to do here", IsEnabled = false });
    }

    /// <summary>Every song by the artist, not only the pages loaded so far.</summary>
    private static async Task<TrackInfo[]> AllArtistTracksAsync(string key)
    {
        var tracks = new List<TrackInfo>();
        for (var guard = 0; guard < 1000; guard++)
        {
            var page = await Session.Daemon.Api.GetArtistTracksAsync(new ArtistTracksRequest
            {
                Key = key, Page = new Page { Offset = (uint)tracks.Count, Limit = PageSize },
            }, cancellationToken: Session.Lifetime);
            tracks.AddRange(page.Items);
            if (page.Items.Count == 0 || tracks.Count >= page.Total) break;
        }
        return tracks.ToArray();
    }

    private static async Task DownloadAllAsync(string key)
    {
        try
        {
            await Actions.DownloadAsync(await AllArtistTracksAsync(key));
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    private void OnAboutMore(object sender, RoutedEventArgs args)
    {
        AboutText.MaxLines = AboutText.MaxLines == 0 ? 5 : 0;
        AboutMore.Content = AboutText.MaxLines == 0 ? "Show less" : "Read more";
    }

    private async void OnLoadMore(object sender, RoutedEventArgs args)
    {
        if (_loadMore is null) return;
        MoreRowsButton.IsEnabled = false;
        try { await _loadMore(); }
        catch (RpcException error) { Session.Error(error); }
        catch (OperationCanceledException) { }
        finally { MoreRowsButton.IsEnabled = true; }
    }
}
