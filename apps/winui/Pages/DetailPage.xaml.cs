using System.Numerics;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Composition;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Color = Windows.UI.Color;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>An album, playlist, genre or a source's own page: a hero with the cover and commands, then its songs.</summary>
public sealed partial class DetailPage : KopuzPage
{
    private const uint PageSize = 200;
    private TrackSet? _set;
    private Func<QueueContext>? _context;
    private Action<MenuFlyout>? _menu;
    private string? _artistKey;
    private string? _continuation;
    private Func<Task>? _loadMore;
    private PlaylistInfo? _playlist;
    private static readonly HashSet<string> Refreshed = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, SemaphoreSlim> PlaylistLocks = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, int> ActiveEdits = new(StringComparer.Ordinal);

    private static bool IsEditingPlaylist(string id) => ActiveEdits.TryGetValue(id, out var count) && count > 0;

    private CompositionVisualSurface? _washSurface;
    private CompositionSurfaceBrush? _washSourceBrush;
    private CompositionLinearGradientBrush? _washMask;
    private CompositionMaskBrush? _washMaskBrush;
    private SpriteVisual? _washSprite;

    public DetailPage()
    {
        InitializeComponent();
        HeroContent.SizeChanged += (_, args) => Wash.Height = Math.Max(Hero.MinHeight, args.NewSize.Height);
        TrackDrag.Enable(List);
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        Wash.Loaded += (_, _) => UpdateWashMask(Wash.ActualWidth, Wash.ActualHeight);
        Wash.SizeChanged += (_, args) => UpdateWashMask(args.NewSize.Width, args.NewSize.Height);
        Unloaded += (_, _) => DisposeWashMask();
    }

    private void UpdateWashMask(double width, double height)
    {
        if (width <= 0 || height <= 0) return;
        var size = new Vector2((float)width, (float)height);
        if (_washSprite is null)
        {
            var sourceVisual = ElementCompositionPreview.GetElementVisual(WashSource);
            var compositor = sourceVisual.Compositor;
            _washSurface = compositor.CreateVisualSurface();
            _washSurface.SourceVisual = sourceVisual;
            _washSourceBrush = compositor.CreateSurfaceBrush(_washSurface);
            _washSourceBrush.Stretch = CompositionStretch.Fill;

            // Fade the cover wash to full transparency at the bottom so it blends into Mica and custom palettes without a seam.
            _washMask = compositor.CreateLinearGradientBrush();
            _washMask.MappingMode = CompositionMappingMode.Relative;
            _washMask.StartPoint = new Vector2(0, 0);
            _washMask.EndPoint = new Vector2(0, 1);
            _washMask.ColorStops.Add(compositor.CreateColorGradientStop(0.0f, Color.FromArgb(125, 255, 255, 255)));
            _washMask.ColorStops.Add(compositor.CreateColorGradientStop(0.40f, Color.FromArgb(75, 255, 255, 255)));
            _washMask.ColorStops.Add(compositor.CreateColorGradientStop(0.72f, Color.FromArgb(22, 255, 255, 255)));
            _washMask.ColorStops.Add(compositor.CreateColorGradientStop(1.0f, Color.FromArgb(0, 255, 255, 255)));

            _washMaskBrush = compositor.CreateMaskBrush();
            _washMaskBrush.Source = _washSourceBrush;
            _washMaskBrush.Mask = _washMask;

            _washSprite = compositor.CreateSpriteVisual();
            _washSprite.Brush = _washMaskBrush;
            ElementCompositionPreview.SetElementChildVisual(WashHost, _washSprite);
        }
        _washSurface!.SourceSize = size;
        _washSprite.Size = size;
    }

    private void DisposeWashMask()
    {
        ElementCompositionPreview.SetElementChildVisual(WashHost, null);
        _washSprite?.Dispose();
        _washMaskBrush?.Dispose();
        _washMask?.Dispose();
        _washSourceBrush?.Dispose();
        _washSurface?.Dispose();
        _washSprite = null;
        _washMaskBrush = null;
        _washMask = null;
        _washSourceBrush = null;
        _washSurface = null;
    }

    private Detail? Target => Parameter as Detail;

    public override string? Section => Target is Detail.Playlist playlist ? $"playlist:{playlist.Id}" : null;

    protected override bool ReloadsOnPlaylists => Target is Detail.Playlist;

    private void ApplyWidth(double width)
    {
        var narrow = width < 640;
        CoverFrame.Width = CoverFrame.Height = narrow ? 140 : width < 900 ? 184 : 232;
        HeroContent.Padding = new Thickness(narrow ? 20 : 36, 36, narrow ? 20 : 36, 24);
        TitleText.Style = (Style)Application.Current.Resources[narrow ? "TitleTextBlockStyle" : "TitleLargeTextBlockStyle"];
    }

    protected override void ShowDisconnected()
    {
        List.ItemsSource = null;
        State.Content = Disconnected();
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        Reset();
        switch (Target)
        {
            case Detail.Album album:
                await LoadAlbumAsync(album, token);
                break;
            case Detail.Playlist playlist:
                await LoadPlaylistAsync(playlist, token);
                break;
            case Detail.Genre genre:
                await LoadGenreAsync(genre, token);
                break;
            case Detail.Catalog catalog:
                await LoadCatalogAsync(catalog, token);
                break;
        }
        var empty = _set is null || _set.Items.Count == 0;
        PlayButton.IsEnabled = ShuffleButton.IsEnabled = QueueButton.IsEnabled = !empty || _context is not null;
        Header.Visibility = empty ? Visibility.Collapsed : Visibility.Visible;
        if (empty && State.Content is null)
            State.Content = Message(Target is Detail.Playlist ? "" : "",
                Target is Detail.Playlist ? "This playlist is empty" : "Nothing here yet",
                Target is Detail.Playlist ? "Add songs from any song's menu with “Add to playlist”." : "");
    }

    private void Reset()
    {
        State.Content = null;
        Shelves.Children.Clear();
        PluginBlocks.Children.Clear();
        MoreRowsButton.Visibility = Visibility.Collapsed;
        DescriptionText.Visibility = ArtistLink.Visibility = Visibility.Collapsed;
        _artistKey = null;
        _continuation = null;
        _loadMore = null;
        _menu = null;
        _playlist = null;
        // A load that ends early (a deleted playlist) must not leave the previous one's commands working.
        _set = null;
        _context = null;
        List.CanReorderItems = List.AllowDrop = false;
    }

    private void ShowHero(string kind, string title, string? artist, string? artistKey, string meta, string? art, string glyph, string? description = null)
    {
        KindText.Text = global::Kopuz.Theme.Windows && kind.Length > 0 ? char.ToUpperInvariant(kind[0]) + kind[1..].ToLowerInvariant() : kind.ToUpperInvariant();
        TitleText.Text = title;
        ToolTipService.SetToolTip(TitleText, title);
        ArtistText.Text = artist ?? "";
        _artistKey = artistKey;
        ArtistLink.Visibility = string.IsNullOrEmpty(artist) ? Visibility.Collapsed : Visibility.Visible;
        ArtistLink.IsEnabled = artistKey is { Length: > 0 };
        MetaText.Text = meta;
        CoverGlyph.Glyph = glyph;
        Art.SetKey(Cover, art);
        Art.SetKey(Backdrop, art);
        Wash.Visibility = art is null ? Visibility.Collapsed : Visibility.Visible;
        DescriptionText.Text = description ?? "";
        DescriptionText.Visibility = string.IsNullOrWhiteSpace(description) ? Visibility.Collapsed : Visibility.Visible;
    }

    private void ShowTracks(TrackSet set)
    {
        _set = Track(set);
        Header.SetColumns(set.Columns);
        List.ItemsSource = set.Items;
    }

    private static string Length(IEnumerable<TrackInfo> tracks) =>
        Format.Length((ulong)tracks.Where(track => track.HasDurationMs).Sum(track => (decimal)track.DurationMs));

    // ---- Album ----

    private async Task LoadAlbumAsync(Detail.Album target, CancellationToken token)
    {
        var album = target.Info;
        var tracksCall = Session.Daemon.Api.GetAlbumTracksAsync(new AlbumTracksRequest { Id = target.Id, Page = new Page { Limit = 1000 } },
            cancellationToken: token).ResponseAsync;
        if (album is null)
            album = (await Session.Daemon.Api.GetAlbumAsync(new AlbumRef { Id = target.Id }, cancellationToken: token)).Album;
        var tracks = await tracksCall;
        token.ThrowIfCancellationRequested();
        var title = album?.Title ?? tracks.Items.FirstOrDefault()?.Album ?? "Album";
        var artist = album?.Artist ?? tracks.Items.FirstOrDefault()?.Artist;
        var artistKey = album?.HasArtistKey == true ? album.ArtistKey : tracks.Items.FirstOrDefault()?.Credits.FirstOrDefault(credit => credit.HasKey)?.Key;
        ShowHero("Album", title, artist, artistKey,
            Format.Join(album?.Year > 0 ? album.Year.ToString() : null, album?.Genre, Format.Count(tracks.Total, "song"), Length(tracks.Items)),
            album is not null ? Art.For(album) : Art.For(tracks.Items.FirstOrDefault()), "");
        _context = () => new QueueContext { Album = new QueueContext.Types.Id { Id_ = target.Id } };
        var multiDisc = tracks.Items.Select(track => track.HasDiscNumber ? track.DiscNumber : 1).Distinct().Count() > 1;
        var set = new TrackSet(TrackColumns.AlbumTracks with { Artist = tracks.Items.Select(track => track.Artist).Distinct().Count() > 1 }, _context);
        foreach (var track in tracks.Items) set.Add(track);
        ShowTracks(set);
        var total = tracks.Total;
        MoreRowsButton.Visibility = set.Items.Count < total ? Visibility.Visible : Visibility.Collapsed;
        _loadMore = async () =>
        {
            if (set.Items.Count >= total) return;
            var page = await Session.Daemon.Api.GetAlbumTracksAsync(new AlbumTracksRequest
            {
                Id = target.Id, Page = new Page { Offset = (uint)set.Items.Count, Limit = 1000 },
            }, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            total = page.Total;
            foreach (var track in page.Items) set.Add(track);
            MoreRowsButton.Visibility = page.Items.Count > 0 && set.Items.Count < total ? Visibility.Visible : Visibility.Collapsed;
        };
        Func<Task<TrackInfo[]>>? allAlbum = () => set.Items.Count >= total
            ? Task.FromResult(set.Items.Select(item => item.Track).ToArray())
            : AllAlbumTracksAsync(target.Id);
        _menu = menu =>
        {
            if (Session.CanEditPlaylists) Actions.AddPlaylistSubmenu(menu, allAlbum);
            if (Session.Capabilities.AlbumRadio)
                Actions.Add(menu, "Start album radio", "", () => Session.Daemon.Play(new QueueContext
                {
                    AlbumRadio = new QueueContext.Types.Id { Id_ = target.Id },
                }));
            if (_artistKey is { } key)
                Actions.Add(menu, "Go to artist", "", () => Session.Navigate(typeof(ArtistPage), new ArtistInfo { Key = key, Name = artist ?? "" }));
            Actions.Separate(menu);
            Actions.Add(menu, "Share", "", () => _ = Actions.ShareAlbumAsync(target.Id, tracks.Items.FirstOrDefault()));
            AddDownloads(menu, set.Items.Select(item => item.Track).ToArray(), set.Items.Count >= total ? null : allAlbum);
            if (Session.Capabilities.RipAudio)
                Actions.Add(menu, "Rip to FLAC…", "\uE958", async () =>
                {
                    if (await Dialogs.PickFolderAsync() is not { } folder) return;
                    try
                    {
                        var all = await allAlbum();
                        var rip = new RipAudioRequest { OutputDir = folder.Path };
                        rip.Keys.AddRange(all.Select(track => track.Key));
                        if (await Session.Try(cancel => Session.Daemon.Api.RipAudioAsync(rip, cancellationToken: cancel).ResponseAsync))
                            Session.Notify($"Ripping {Format.Count(rip.Keys.Count, "track")} to {folder.Name}…");
                    }
                    catch (RpcException error)
                    {
                        Session.Error(error);
                    }
                });
            if (Session.Capabilities.EditTags)
            {
                var cover = new ArtworkTarget { Album = target.Id };
                Actions.Add(menu, "Change cover…", "", () => _ = Actions.UploadArtworkAsync(cover));
                if (album?.Artwork is not null) Actions.Add(menu, "Remove cover", "", () => _ = Actions.RemoveArtworkAsync(cover));
            }
            if (album is not null)
            {
                Actions.Separate(menu);
                Actions.Add(menu, Session.Capabilities.DeleteFromDisk ? "Delete album" : "Remove from cache", "", async () =>
                {
                    if (await Actions.DeleteAlbumAsync(album) && Frame.CanGoBack) Frame.GoBack();
                });
            }
        };
        if (multiDisc) MetaText.Text += $" · {tracks.Items.Select(track => track.DiscNumber).Distinct().Count()} discs";
        _ = PluginPanels.PopulateAsync(PluginBlocks, PanelPlace.Album, new RenderPluginPanelRequest { AlbumId = target.Id }, token);

        if (artistKey is { Length: > 0 })
        {
            try
            {
                var more = await Session.Daemon.Api.GetAlbumsAsync(new AlbumsRequest
                {
                    Query = new AlbumQuery { ArtistKey = artistKey, Sort = { new AlbumOrder { Field = AlbumOrderField.Year, Descending = true } } },
                    Page = new Page { Limit = 24 },
                }, cancellationToken: token);
                if (token.IsCancellationRequested) return;
                var others = more.Albums.Where(other => other.Id != target.Id).Select(Tiles.Album).ToList();
                if (others.Count > 0) Shelves.Children.Add(new Shelf($"More by {artist}", others));
            }
            catch (RpcException) when (!token.IsCancellationRequested)
            {
            }
        }
    }

    // ---- Playlist ----

    private async Task LoadPlaylistAsync(Detail.Playlist target, CancellationToken token)
    {
        var playlist = Session.Playlists.Playlists.FirstOrDefault(entry => entry.Id == target.Id);
        if (playlist is null)
        {
            var catalog = await Session.Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: token);
            token.ThrowIfCancellationRequested();
            playlist = catalog.Playlists.FirstOrDefault(entry => entry.Id == target.Id);
        }
        if (playlist is null)
        {
            ShowHero("Playlist", "Playlist not found", null, null, "", null, "");
            List.ItemsSource = null;
            State.Content = Message("", "This playlist is gone", "It may have been deleted or belong to another source.");
            return;
        }
        _playlist = playlist;
        if (Session.Capabilities.Sync && !Refreshed.Contains(playlist.Id)) _ = RefreshOnceAsync(playlist.Id, token);
        var keys = playlist.TrackKeys.ToArray();
        _context = () => new QueueContext { Playlist = new QueueContext.Types.Id { Id_ = playlist.Id } };
        var editable = Session.CanEditPlaylists;
        var reorder = editable && Session.Capabilities.Playlists == PlaylistCapability.Reorder;
        var set = new TrackSet(TrackColumns.Library, _context)
        {
            ExtraActions = editable ? (menu, item) =>
            {
                if (item.PlaylistIndex is not uint index) return;
                Actions.Separate(menu);
                Actions.Add(menu, "Remove from this playlist", "", () => _ = EditPlaylistAsync(playlist, keys, [], index));
            } : null,
        };
        ShowTracks(set);
        var loaded = 0;
        async Task LoadPage()
        {
            var request = new TracksByKeysRequest();
            request.Keys.AddRange(keys.Skip(loaded).Take((int)PageSize));
            if (request.Keys.Count == 0) return;
            var result = await Session.Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            var positions = request.Keys.Select((key, at) => (key, at: (uint)(loaded + at)))
                .GroupBy(entry => entry.key, StringComparer.Ordinal)
                .ToDictionary(group => group.Key, group => new Queue<uint>(group.Select(entry => entry.at)), StringComparer.Ordinal);
            foreach (var track in result.Items)
                set.Add(track, positions.TryGetValue(track.Key, out var at) && at.TryDequeue(out var index) ? index : null);
            loaded += request.Keys.Count;
            MoreRowsButton.Visibility = loaded < keys.Length ? Visibility.Visible : Visibility.Collapsed;
            // Rows stand for playlist positions only once every entry is loaded and resolved and no edit batch is running;
            // an entry that no longer resolves or an in-flight batch would shift each drop onto the wrong stored position.
            List.CanReorderItems = List.AllowDrop = reorder && !IsEditingPlaylist(playlist.Id) && loaded >= keys.Length && set.Items.Count == keys.Length;
        }
        await LoadPage();
        _loadMore = LoadPage;
        ShowHero("Playlist", playlist.Name, null, null,
            Format.Join(Format.Count(keys.Length, "song"), loaded >= keys.Length ? Length(set.Items.Select(item => item.Track)) : null),
            Art.For(playlist) ?? Art.For(set.Items.FirstOrDefault()?.Track), "");
        _menu = menu =>
        {
            var tiles = new MenuFlyout();
            Actions.PlaylistMenu(tiles, playlist);
            foreach (var item in tiles.Items.Skip(2).ToList())
            {
                tiles.Items.Remove(item);
                menu.Items.Add(item);
            }
            // Page-level downloads cover the whole playlist, not just the rows loaded so far.
            AddDownloads(menu, set.Items.Select(item => item.Track).ToArray(), loaded >= keys.Length ? null : () => AllTracksAsync(keys));
            if (Session.CanEditPlaylists)
                Actions.Add(menu, "Change cover…", "\uE91B", () => _ = Actions.UploadArtworkAsync(new ArtworkTarget { Playlist = playlist.Id }));
        };
    }

    private static async Task RefreshOnceAsync(string id, CancellationToken token)
    {
        try
        {
            await Session.Daemon.Api.RefreshPlaylistAsync(new PlaylistId { Id = id }, cancellationToken: token);
            // Only a refresh that worked is remembered; a failed one is tried again next visit.
            Refreshed.Add(id);
        }
        catch (RpcException)
        {
        }
    }

    private static async Task<TrackInfo[]> AllAlbumTracksAsync(string id)
    {
        var tracks = new List<TrackInfo>();
        for (var guard = 0; guard < 1000; guard++)
        {
            var page = await Session.Daemon.Api.GetAlbumTracksAsync(new AlbumTracksRequest
            {
                Id = id, Page = new Page { Offset = (uint)tracks.Count, Limit = 1000 },
            }, cancellationToken: Session.Lifetime);
            tracks.AddRange(page.Items);
            if (page.Items.Count == 0 || tracks.Count >= page.Total) break;
        }
        return tracks.ToArray();
    }

    private static async Task<TrackInfo[]> AllTracksAsync(string[] keys)
    {
        var tracks = new List<TrackInfo>();
        foreach (var chunk in keys.Chunk((int)PageSize))
        {
            var request = new TracksByKeysRequest();
            request.Keys.AddRange(chunk);
            tracks.AddRange((await Session.Daemon.Api.GetTracksByKeysAsync(request, cancellationToken: Session.Lifetime)).Items);
        }
        return tracks.ToArray();
    }

    /// <summary>Applies <paramref name="moves"/> (from, to) in order, or removes <paramref name="remove"/>, if the stored order is still <paramref name="keys"/>.</summary>
    private async Task EditPlaylistAsync(PlaylistInfo playlist, string[] keys, IReadOnlyList<(uint From, uint To)> moves, uint? remove = null)
    {
        ActiveEdits[playlist.Id] = ActiveEdits.GetValueOrDefault(playlist.Id) + 1;
        List.CanReorderItems = List.AllowDrop = false;
        if (!PlaylistLocks.TryGetValue(playlist.Id, out var gate))
        {
            gate = new SemaphoreSlim(1, 1);
            PlaylistLocks[playlist.Id] = gate;
        }
        var acquired = false;
        try
        {
            await gate.WaitAsync(Session.Lifetime);
            acquired = true;
            var catalog = await Session.Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: Session.Lifetime);
            var actual = catalog.Playlists.FirstOrDefault(entry => entry.Id == playlist.Id);
            if (actual is null || !actual.TrackKeys.SequenceEqual(keys, StringComparer.Ordinal))
            {
                Session.Notify("The playlist changed elsewhere, so here is its latest order.", InfoBarSeverity.Warning);
            }
            else
            {
                foreach (var (from, to) in moves)
                    await Session.Daemon.Api.ReorderPlaylistAsync(new ReorderPlaylistRequest { Id = playlist.Id, From = from, To = to },
                        cancellationToken: Session.Lifetime);
                if (remove is uint index)
                    await Session.Daemon.Api.RemovePlaylistTrackAsync(new RemovePlaylistTrackRequest { Id = playlist.Id, Index = index },
                        cancellationToken: Session.Lifetime);
            }
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
        catch (OperationCanceledException)
        {
            return;
        }
        finally
        {
            if (acquired) gate.Release();
            var remaining = ActiveEdits.GetValueOrDefault(playlist.Id) - 1;
            if (remaining > 0) ActiveEdits[playlist.Id] = remaining;
            else ActiveEdits.Remove(playlist.Id);
        }
        await Session.RefreshPlaylistsAsync();
    }

    /// <summary>An extended selection drags several rows at once, so the whole new order is sent, one move per row out of place.</summary>
    private void OnDragCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        if (_playlist is null || _set is null || !List.CanReorderItems) return;
        var wanted = _set.Items.Select(row => row.PlaylistIndex).ToList();
        if (wanted.Any(index => index is null)) return;
        var order = wanted.Select(index => index!.Value).Order().ToList();
        var moves = new List<(uint, uint)>();
        for (var slot = 0; slot < wanted.Count; slot++)
        {
            var at = order.IndexOf(wanted[slot]!.Value);
            if (at == slot) continue;
            moves.Add(((uint)at, (uint)slot));
            var moved = order[at];
            order.RemoveAt(at);
            order.Insert(slot, moved);
        }
        if (moves.Count > 0) _ = EditPlaylistAsync(_playlist, _playlist.TrackKeys.ToArray(), moves);
    }

    // ---- Genre ----

    private async Task LoadGenreAsync(Detail.Genre target, CancellationToken token)
    {
        _context = () => new QueueContext { Genre = new QueueContext.Types.Name { Name_ = target.Name } };
        var set = new TrackSet(TrackColumns.Library, _context);
        ShowTracks(set);
        uint total = 0;
        async Task LoadPage()
        {
            var page = await Session.Daemon.Api.GetGenreTracksAsync(new GenreTracksRequest
            {
                Genre = target.Name, Page = new Page { Offset = (uint)set.Items.Count, Limit = PageSize },
            }, cancellationToken: token);
            token.ThrowIfCancellationRequested();
            total = page.Total;
            foreach (var track in page.Items) set.Add(track);
            MoreRowsButton.Visibility = set.Items.Count < total ? Visibility.Visible : Visibility.Collapsed;
        }
        await LoadPage();
        _loadMore = LoadPage;
        ShowHero("Genre", target.Name, null, null, Format.Count(total, "song"), Art.For(set.Items.FirstOrDefault()?.Track), "");
    }

    // ---- A source's own page ----

    private async Task LoadCatalogAsync(Detail.Catalog target, CancellationToken token)
    {
        var detail = await Session.Daemon.Api.GetCatalogDetailAsync(new CatalogDetailRequest { Kind = target.Kind, Id = target.Id },
            cancellationToken: token);
        token.ThrowIfCancellationRequested();
        var kind = target.Kind switch
        {
            CatalogItemKind.CatalogItemAlbum => "Album",
            CatalogItemKind.CatalogItemPlaylist => "Playlist",
            CatalogItemKind.CatalogItemArtist => "Artist",
            CatalogItemKind.CatalogItemPodcast => "Podcast",
            _ => "",
        };
        ShowHero(kind, detail.Title.Length > 0 ? detail.Title : target.Title, detail.Subtitle, detail.HasArtistKey ? detail.ArtistKey : null,
            Format.Join(detail.HasYear ? detail.Year : null, detail.HasOwner ? detail.Owner : null,
                detail.Tracks.Count > 0 ? Format.Count(detail.Tracks.Count, "song") : null, detail.HasPlays ? detail.Plays : null),
            detail.Artwork is null ? null : $"catalog:{target.Id}",
            target.Kind == CatalogItemKind.CatalogItemArtist ? "" : "", detail.HasDescription ? detail.Description : null);
        _context = null;
        var set = new TrackSet(TrackColumns.Library);
        foreach (var track in detail.Tracks) set.Add(track);
        ShowTracks(set);
        AddShelves(detail.Shelves);
        _continuation = detail.HasContinuation && detail.Continuation.Length > 0 ? detail.Continuation : null;
        MoreRowsButton.Visibility = _continuation is null ? Visibility.Collapsed : Visibility.Visible;
        Task? inFlight = null;
        _loadMore = () =>
        {
            if (inFlight is not null) return inFlight;
            inFlight = LoadNextAsync();
            return inFlight;

            async Task LoadNextAsync()
            {
                try
                {
                    if (_continuation is null) return;
                    var next = await Session.Daemon.Api.GetCatalogDetailAsync(new CatalogDetailRequest
                    {
                        Kind = target.Kind, Id = target.Id, Continuation = _continuation,
                    }, cancellationToken: token);
                    // A reload replaced this page while the request was out.
                    if (token.IsCancellationRequested) return;
                    foreach (var track in next.Tracks) set.Add(track);
                    AddShelves(next.Shelves);
                    _continuation = next.HasContinuation && next.Continuation.Length > 0 && next.Continuation != _continuation ? next.Continuation : null;
                    MoreRowsButton.Visibility = _continuation is null ? Visibility.Collapsed : Visibility.Visible;
                }
                finally
                {
                    inFlight = null;
                }
            }
        };
        _menu = menu =>
        {
            if (detail.HasShuffleRadio && detail.ShuffleRadio.Length > 0)
                Actions.Add(menu, "Shuffle play", "\uE8B1", () => _ = Actions.PlayCatalogAsync(CatalogItemKind.CatalogItemPlaylist, detail.ShuffleRadio));
            if (detail.HasMixRadio && detail.MixRadio.Length > 0)
                Actions.Add(menu, "Start radio", "\uE93E", () => _ = Actions.PlayCatalogAsync(CatalogItemKind.CatalogItemPlaylist, detail.MixRadio));
            if (detail.HasWebUrl && Uri.TryCreate(detail.WebUrl, UriKind.Absolute, out var web) && web.Scheme is "http" or "https")
                Actions.Add(menu, "Open in browser", "\uE774", () => _ = Windows.System.Launcher.LaunchUriAsync(web));
            Actions.CatalogActionsMenu(menu, detail.Actions);
        };
        PlayButton.IsEnabled = set.Items.Count > 0 || target.Kind is CatalogItemKind.CatalogItemAlbum or CatalogItemKind.CatalogItemPlaylist;
    }

    /// <summary><paramref name="all"/>, when given, fetches the rows not loaded yet, so both actions cover everything.</summary>
    private static void AddDownloads(MenuFlyout menu, TrackInfo[] tracks, Func<Task<TrackInfo[]>>? all = null)
    {
        if (!Session.Capabilities.Downloads || tracks.Length == 0) return;
        Actions.Separate(menu);
        async Task Run(Func<TrackInfo[], Task> action)
        {
            try { await action(all is null ? tracks : await all()); }
            catch (RpcException error) { Session.Error(error); }
        }
        if (all is not null || tracks.Any(track => !track.Offline))
            Actions.Add(menu, "Download all", "\uE896", () => _ = Run(Actions.DownloadAsync));
        if (all is not null || tracks.Any(track => track.Offline))
            Actions.Add(menu, "Remove downloads", "\uE74D", () => _ = Run(Actions.RemoveDownloadsAsync));
    }

    private void AddShelves(IEnumerable<CatalogShelf> shelves)
    {
        foreach (var shelf in shelves.Where(shelf => shelf.Items.Count > 0))
            Shelves.Children.Add(new Shelf(shelf.Title, shelf.Items.Select(Tiles.Catalog).ToList(), strapline: shelf.HasStrapline ? shelf.Strapline : null));
    }

    // ---- Commands ----

    private void OnPlay(object sender, RoutedEventArgs args) => Play(false);

    private void OnShuffle(object sender, RoutedEventArgs args) => Play(true);

    private void Play(bool shuffle)
    {
        if (Target is Detail.Catalog { Kind: CatalogItemKind.CatalogItemAlbum or CatalogItemKind.CatalogItemPlaylist } catalog && _continuation is not null)
        {
            if (shuffle) Session.Daemon.SetMode(new SetMode { Shuffle = true });
            _ = Actions.PlayCatalogAsync(catalog.Kind, catalog.Id);
            return;
        }
        _set?.Play(0, shuffle);
    }

    private async void OnQueue(object sender, RoutedEventArgs args)
    {
        if (!await LoadAllCatalogAsync()) return;
        _set?.Enqueue(QueueMode.Append);
        Session.Notify($"Added {TitleText.Text} to the queue");
    }

    /// <summary>A source's paged album or playlist is queued whole, as Play does, so its later pages are read first.</summary>
    private async Task<bool> LoadAllCatalogAsync()
    {
        if (Target is not Detail.Catalog { Kind: CatalogItemKind.CatalogItemAlbum or CatalogItemKind.CatalogItemPlaylist }) return true;
        try
        {
            for (var page = 0; page < 50 && _continuation is not null && _loadMore is { } more; page++) await more();
            if (_continuation is not null)
            {
                Session.Notify("This collection is too large to load completely at once.", InfoBarSeverity.Warning);
                return false;
            }
            return true;
        }
        catch (RpcException error)
        {
            Session.Error(error);
            return false;
        }
        catch (OperationCanceledException)
        {
            return false;
        }
    }

    private void OnMore(object sender, RoutedEventArgs args)
    {
        var menu = new MenuFlyout();
        if (_set is not null)
            Actions.Add(menu, "Play next", "", async () =>
            {
                if (await LoadAllCatalogAsync()) _set?.Enqueue(QueueMode.PlayNext);
            });
        _menu?.Invoke(menu);
        Actions.Show(menu, MoreButton);
    }

    private void OnArtist(object sender, RoutedEventArgs args)
    {
        if (_artistKey is { } key) Session.Navigate(typeof(ArtistPage), new ArtistInfo { Key = key, Name = ArtistText.Text });
    }

    private async void OnLoadMore(object sender, RoutedEventArgs args)
    {
        if (_loadMore is null) return;
        MoreRowsButton.IsEnabled = false;
        try
        {
            await _loadMore();
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
        catch (OperationCanceledException)
        {
        }
        finally
        {
            MoreRowsButton.IsEnabled = true;
        }
    }

    private void OnListKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == Windows.System.VirtualKey.Enter && List.SelectedItem is TrackItem item)
        {
            item.Owner.Play(item);
            args.Handled = true;
        }
    }
}
