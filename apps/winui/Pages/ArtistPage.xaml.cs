using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>An artist: portrait and commands, about, albums, related artists, then their songs.</summary>
public sealed partial class ArtistPage : KopuzPage
{
    private const uint PageSize = 100;
    private TrackSet? _set;
    private Func<Task>? _loadMore;
    private Uri? _aboutUri;

    public ArtistPage()
    {
        InitializeComponent();
        TrackDrag.Enable(List);
        SizeChanged += (_, args) =>
        {
            var narrow = args.NewSize.Width < 640;
            var diameter = narrow ? 120 : 200;
            Portrait.Width = Portrait.Height = diameter;
            Portrait.CornerRadius = new CornerRadius(diameter / 2.0);
            Hero.Padding = new Thickness(narrow ? 20 : 36, 40, narrow ? 20 : 36, 0);
        };
    }

    private ArtistInfo? Artist => Parameter as ArtistInfo;

    protected override IReadOnlyList<Table> WatchedTables => [Table.Artists, Table.Albums, Table.Tracks];

    protected override void ShowDisconnected()
    {
        List.ItemsSource = null;
        Header.Visibility = SongsTitle.Visibility = Visibility.Collapsed;
        State.Content = Disconnected();
    }

    protected override void ShowError(RpcException error)
    {
        List.ItemsSource = null;
        Header.Visibility = SongsTitle.Visibility = Visibility.Collapsed;
        State.Content = Message("\uE783", "Couldn't load artist", Session.DescribeError(error), ("Try again", Reload, false));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        if (Artist is not { } artist) return;
        var artistLabel = WireText.T("Artist");
        KindText.Text = global::Kopuz.Theme.Windows ? artistLabel : artistLabel.ToUpper();
        var key = artist.Key;
        NameText.Text = artist.Name;
        Art.SetKey(PortraitImage, Art.For(artist) ?? (key.Length > 0 ? $"artist:{key}" : null));
        RadioButton.Visibility = Session.Capabilities.ArtistRadio && key.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        Shelves.Children.Clear();
        PluginBlocks.Children.Clear();
        AboutCard.Visibility = AboutMore.Visibility = AboutLink.Visibility = Visibility.Collapsed;
        Header.Visibility = SongsTitle.Visibility = MoreRowsButton.Visibility = Visibility.Collapsed;
        _aboutUri = null;
        State.Content = LoadingView();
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
        RpcException? operationalError = null;
        static bool IsOperational(RpcException error) =>
            error.StatusCode is not (StatusCode.NotFound or StatusCode.Unimplemented or StatusCode.Cancelled);
        try { await LoadPage(); }
        catch (RpcException error) when (!token.IsCancellationRequested) { if (IsOperational(error)) operationalError ??= error; }
        _loadMore = LoadPage;

        ArtistDetail? detail = null;
        try { detail = await detailCall; }
        catch (RpcException error) when (!token.IsCancellationRequested) { if (IsOperational(error)) operationalError ??= error; }
        AlbumPage? albums = null;
        try { albums = await albumsCall; }
        catch (RpcException error) when (!token.IsCancellationRequested) { if (IsOperational(error)) operationalError ??= error; }
        token.ThrowIfCancellationRequested();

        // Fallback to catalog artist detail for remote/unfiled artists not indexed in the local library tables.
        if (set.Items.Count == 0 && (albums is null || albums.Albums.Count == 0) && key.Length > 0)
        {
            try
            {
                var cat = await Session.Daemon.Api.GetCatalogDetailAsync(
                    new CatalogDetailRequest { Kind = CatalogItemKind.CatalogItemArtist, Id = key }, cancellationToken: token);
                token.ThrowIfCancellationRequested();
                if (cat.Title.Length > 0) NameText.Text = cat.Title;
                if (Art.For(cat.Artwork) is { } catArt) Art.SetKey(PortraitImage, catArt);
                if (cat.HasDescription && cat.Description.Trim().Length > 0)
                    ShowAbout(cat.Description.Trim(), cat.HasWebUrl ? cat.WebUrl : null);
                var catSet = Track(new TrackSet(TrackColumns.Library));
                foreach (var track in cat.Tracks) catSet.Add(track);
                _set = catSet;
                List.ItemsSource = catSet.Items;
                total = (uint)catSet.Items.Count;
                foreach (var shelf in cat.Shelves.Where(shelf => shelf.Items.Count > 0))
                    Shelves.Children.Add(HomePage.CatalogShelfView(shelf));
            }
            catch (RpcException error) when (!token.IsCancellationRequested)
            {
                if (IsOperational(error)) operationalError ??= error;
            }
        }

        var info = detail?.Info ?? artist;
        if (info.Name.Length > 0 && NameText.Text.Length == 0) NameText.Text = info.Name;
        if (detail?.Info is { } detailInfo && Art.For(detailInfo) is { } detailArt) Art.SetKey(PortraitImage, detailArt);
        MetaText.Text = Format.Join(
            albums?.Total > 0 ? Format.Count(albums.Total, "album") : null,
            total > 0 ? Format.Count(total, "song") : null);
        if (albums?.Albums.Count > 0)
            Shelves.Children.Add(new Shelf("Albums", albums.Albums.Select(Tiles.Album).ToList()));
        var hasTracks = _set.Items.Count > 0;
        SongsTitle.Visibility = Header.Visibility = hasTracks ? Visibility.Visible : Visibility.Collapsed;
        Header.SetColumns(_set.Columns);
        PlayButton.IsEnabled = ShuffleButton.IsEnabled = hasTracks;
        if (hasTracks || Shelves.Children.Count > 0)
        {
            State.Content = null;
        }
        else if (operationalError is not null)
        {
            ShowError(operationalError);
            return;
        }
        else
        {
            State.Content = Message("\uE77B", "Nothing here yet", "No songs or albums were found for this artist.");
        }

        var addedSimilar = false;
        if (Session.Capabilities.ArtistInfo && key.Length > 0)
        {
            try
            {
                var about = (await Session.Daemon.Api.GetArtistInfoAsync(new ArtistRequest { Key = key }, cancellationToken: token)).About;
                if (token.IsCancellationRequested) return;
                if (about is not null)
                {
                    if (about.Image is not null && Art.For(about.Image) is { } aboutArt) Art.SetKey(PortraitImage, aboutArt);
                    if (about.HasBiography && about.Biography.Trim().Length > 0)
                        ShowAbout(about.Biography.Trim(), about.HasLink ? about.Link : null);
                    var similar = about.Similar.Where(entry => entry.HasKey).Take(18)
                        .Select(entry => Tiles.Artist(new ArtistInfo { Key = entry.Key, Name = entry.Name, Artwork = new ArtworkRef { Target = new ArtworkTarget { ArtistKey = entry.Key } } })).ToList();
                    if (similar.Count > 0)
                    {
                        Shelves.Children.Add(new Shelf("Fans also like", similar));
                        addedSimilar = true;
                    }
                }
            }
            catch (RpcException) when (!token.IsCancellationRequested)
            {
            }
        }
        if (!addedSimilar && info.Name.Length > 0)
        {
            try
            {
                var similarResp = await Session.Daemon.Api.GetSimilarArtistsAsync(new SimilarArtistsRequest { Name = info.Name }, cancellationToken: token);
                if (token.IsCancellationRequested) return;
                var similar = similarResp.Artists.Where(entry => entry.HasKey).Take(18)
                    .Select(entry => Tiles.Artist(new ArtistInfo { Key = entry.Key, Name = entry.Name, Artwork = new ArtworkRef { Target = new ArtworkTarget { ArtistKey = entry.Key } } })).ToList();
                if (similar.Count > 0) Shelves.Children.Add(new Shelf("Fans also like", similar));
            }
            catch (RpcException) when (!token.IsCancellationRequested)
            {
            }
        }
    }

    private void ShowAbout(string text, string? link)
    {
        AboutText.Text = text;
        AboutCard.Visibility = Visibility.Visible;
        AboutText.MaxLines = 5;
        AboutMore.Content = WireText.T("Read more");
        AboutMore.Visibility = text.Length > 260 || text.Count(c => c == '\n') >= 5 ? Visibility.Visible : Visibility.Collapsed;
        if (link is { Length: > 0 } && Uri.TryCreate(link, UriKind.Absolute, out var uri) && uri.Scheme is "http" or "https")
        {
            _aboutUri = uri;
            AboutLink.Content = WireText.T("Open bio");
            AboutLink.Visibility = Visibility.Visible;
        }
    }

    private void OnPlay(object sender, RoutedEventArgs args) => _set?.Play();

    private void OnShuffle(object sender, RoutedEventArgs args) => _set?.Play(shuffle: true);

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
        if (MoreMenu.Items.Count == 0) MoreMenu.Items.Add(new MenuFlyoutItem { Text = WireText.T("Nothing else to do here"), IsEnabled = false });
        UiText.Apply(MoreMenu);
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
        AboutMore.Content = WireText.T(AboutText.MaxLines == 0 ? "Show less" : "Read more");
    }

    private async void OnAboutLink(object sender, RoutedEventArgs args)
    {
        if (_aboutUri is not null)
        {
            try { await Launcher.LaunchUriAsync(_aboutUri); }
            catch (Exception) { }
        }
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

    private void OnListKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Enter && List.SelectedItem is TrackItem item)
        {
            item.Owner.Play(item);
            args.Handled = true;
        }
        else if (args.Key == VirtualKey.Escape && List.SelectedItems.Count > 0)
        {
            List.SelectedItems.Clear();
            args.Handled = true;
        }
    }
}
