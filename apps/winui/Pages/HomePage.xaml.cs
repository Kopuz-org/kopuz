using System.Text.Json;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>A greeting, then the sections the user keeps, in their order: the GPUI home's sections plus the source's own feed.</summary>
public sealed partial class HomePage : KopuzPage
{
    private string? _loadedSourceId;
    private bool _hasShelves;
    private ScrollViewer? _scroller;

    public HomePage()
    {
        InitializeComponent();
        Loaded += (_, _) =>
        {
            if (_scroller is null && FeedScroll.FindScrollViewer(List) is { } sv)
            {
                _scroller = sv;
                sv.ViewChanged += (_, _) => ScrollActivity.Mark();
            }
        };
    }

    public override string? Section => "Home";

    protected override IReadOnlyList<Table> WatchedTables => [Table.Albums, Table.Tracks, Table.Playlists];

    protected override IReadOnlyList<Table> RevisitTables => [Table.Recents, Table.Artists];

    private void ClearShelves()
    {
        _hasShelves = false;
        TopExtras.Children.Clear();
        TopExtras.Visibility = Visibility.Collapsed;
        List.ItemsSource = null;
        FooterExtra.Content = null;
    }

    protected override void ShowDisconnected()
    {
        Greeting.Text = Format.Greeting();
        Subtitle.Text = "";
        ClearShelves();
        State.Content = Disconnected();
    }

    protected override void ShowError(RpcException error)
    {
        ClearShelves();
        State.Content = Message("\uE783", "Couldn't load Home", Session.DescribeError(error), ("Try again", Reload, false));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        var kopuz = Session.Window.Look == Look.Kopuz;
        var source = Session.Source;
        if (_loadedSourceId != source?.Id)
        {
            _loadedSourceId = source?.Id;
            ClearShelves();
        }
        Greeting.Text = kopuz ? WireText.T("Home") : Format.Greeting();
        Subtitle.Text = kopuz ? "" : source is not null ? WireText.F("Listening from { $source }", source.Name) : "";
        Subtitle.Visibility = kopuz ? Visibility.Collapsed : Visibility.Visible;
        CustomizeButton.Visibility = Visibility.Visible;

        if (source is { State: SourceState.AuthExpired })
        {
            ClearShelves();
            State.Content = Message("\uE72E", "Sign in required",
                WireText.F("Your { $source } session has expired. Sign in again to load your music.", source.Name),
                ("Music sources", () => Session.Navigate(typeof(SourcesPage)), true));
            return;
        }

        if (!_hasShelves) State.Content = LoadingView("Loading home…");
        var sections = HomeSections.Load().Where(section => section.Shown).Select(section => section.Key).ToList();
        var failedCount = 0;
        string? lastError = null;

        async Task<T?> Safe<T>(Task<T> call) where T : class
        {
            try
            {
                return await call;
            }
            catch (RpcException error) when (error.StatusCode != StatusCode.Cancelled)
            {
                Interlocked.Increment(ref failedCount);
                lastError = Session.DescribeError(error);
                return null;
            }
        }

        var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
        var recentTracks = Safe(Session.Daemon.Api.GetRecentTracksAsync(new Page { Limit = 40 }, cancellationToken: token).ResponseAsync);
        var recentAlbums = Want("recently_added") ? Safe(Session.Daemon.Api.GetRecentlyAddedAlbumsAsync(new Page { Limit = 24 }, cancellationToken: token).ResponseAsync) : Null<AlbumPage>();
        var artists = Want("top_artists") ? Safe(Session.Daemon.Api.GetArtistsAsync(new ArtistsRequest
        {
            Query = new ArtistQuery { Sort = { new ArtistOrder { Field = ArtistOrderField.TrackCount, Descending = true } } },
            Page = new Page { Limit = 18 },
        }, cancellationToken: token).ResponseAsync) : Null<Kopuz.V1.ArtistPage>();
        var newest = Want("new_releases") ? Safe(Session.Daemon.Api.GetAlbumsAsync(new AlbumsRequest
        {
            Query = new AlbumQuery { Sort = { new AlbumOrder { Field = AlbumOrderField.Year, Descending = true } } },
            Page = new Page { Limit = 24 },
        }, cancellationToken: token).ResponseAsync) : Null<AlbumPage>();
        var topGenre = Want("made_for_you") ? Safe(Session.Daemon.Api.GetTopGenreAsync(new GetTopGenreRequest(), cancellationToken: token).ResponseAsync) : Null<TopGenreResponse>();
        var stats = Want("on_repeat") ? Safe(Session.Daemon.Api.GetListeningStatsAsync(new ListeningStatsRequest { Days = 30 }, cancellationToken: token).ResponseAsync) : Null<ListeningStats>();
        var forYou = Want("for_you") && !offline
            ? Safe(Session.Daemon.Api.GetForYouAsync(new GetForYouRequest(), cancellationToken: token).ResponseAsync) : Null<ForYou>();
        var landing = Session.Capabilities.Pages.FirstOrDefault();
        var home = landing is not null
            ? Safe(Session.Daemon.Api.GetCatalogDetailAsync(new CatalogDetailRequest { Kind = CatalogItemKind.CatalogItemPage, Id = landing.Id }, cancellationToken: token).ResponseAsync)
            : Null<CatalogDetail>();
        var feed = Want("source_feed") && Session.Capabilities.Discover && landing is null
            ? Safe(Session.Daemon.Api.GetCatalogAsync(new CatalogRequest(), cancellationToken: token).ResponseAsync) : Null<CatalogPage>();
        await Task.WhenAll(recentTracks, recentAlbums, artists, newest, topGenre, stats, forYou, feed, home);
        token.ThrowIfCancellationRequested();

        var topExtras = new List<UIElement>();
        var items = new List<object>();
        foreach (var key in sections)
        {
            switch (key)
            {
                case "hero" when (await recentTracks)?.Items.FirstOrDefault(track => track.AlbumId.Length > 0) is { } latest:
                    var recentFirst = (await recentTracks)!.Items[0];
                    items.Add(new HomeElementItem(() => kopuz ? ContinueCard(recentFirst) : Hero(latest)));
                    break;
                case "continue_listening" when (await recentTracks)?.Items is { Count: > 0 } played:
                    items.Add(new ShelfModel
                    {
                        Title = "Jump back in",
                        Tiles = played.Where(track => track.AlbumId.Length > 0).DistinctBy(track => track.AlbumId).Take(12)
                            .Select(track => new Tile
                            {
                                Title = track.Album.Length > 0 ? track.Album : track.Title,
                                Subtitle = track.Artist,
                                ArtKey = Art.For(track),
                                Glyph = "\uE93C",
                                Open = () => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId)),
                                Play = () => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = track.AlbumId } }),
                                Menu = menu => AlbumTileMenu(menu, track),
                            }).ToList(),
                    });
                    break;
                case "for_you" when (await forYou)?.Mix?.Items is { Count: > 0 } mix:
                    var mixKeys = new QueueContext.Types.TrackKeys { Keys = { mix.Select(track => track.Key) } };
                    items.Add(new ShelfModel
                    {
                        Title = "For you",
                        Strapline = "A mix from radios of the songs you like",
                        Tag = "for_you",
                        HeaderButton = ("\uE72C", "Make a new mix", async () => { await Extras.RefreshForYouAsync(); Reload(); }),
                        Tiles = mix.Take(24).Select((track, index) => new Tile
                        {
                            Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track),
                            Open = () => Session.Daemon.Play(new QueueContext { Tracks = mixKeys }, (uint)index),
                            Play = () => Session.Daemon.Play(new QueueContext { Tracks = mixKeys }, (uint)index),
                            Menu = menu => TrackTileMenu(menu, track),
                        }).ToList(),
                    });
                    break;
                case "recently_added" when (await recentAlbums)?.Albums is { Count: > 0 } albums:
                    items.Add(new ShelfModel
                    {
                        Title = "Recently added",
                        Tiles = albums.DistinctBy(album => album.Id).Select(Tiles.Album).ToList(),
                        SeeAll = () => Session.Navigate(typeof(AlbumsPage), "Recent"),
                    });
                    break;
                case "new_releases" when (await newest)?.Albums is { Count: > 0 } releases:
                    items.Add(new ShelfModel
                    {
                        Title = "New releases",
                        Tiles = releases.Where(album => album.Year > 0).DistinctBy(album => album.Id).Take(12).Select(Tiles.Album).ToList(),
                        SeeAll = () => Session.Navigate(typeof(AlbumsPage), "Year"),
                    });
                    break;
                case "made_for_you" when (await topGenre)?.HasGenre == true && (await topGenre)!.Genre.Length > 0:
                    var genre = (await topGenre)!.Genre;
                    var inGenre = await Safe(Session.Daemon.Api.GetAlbumsAsync(new AlbumsRequest { Query = new AlbumQuery { Genre = genre }, Page = new Page { Limit = 40 } },
                        cancellationToken: token).ResponseAsync);
                    if (inGenre?.Albums is { Count: > 0 } picks)
                        items.Add(new ShelfModel
                        {
                            Title = $"{WireText.T("Made for you")}: {genre}",
                            Tiles = picks.OrderBy(_ => Random.Shared.Next()).Take(12).Select(Tiles.Album).ToList(),
                            SeeAll = () => Session.Navigate(typeof(DetailPage), new Detail.Genre(genre)),
                        });
                    break;
                case "on_repeat" when (await stats)?.Tracks is { Count: > 0 } top:
                    var resolved = await Safe(Session.Daemon.Api.GetTracksByKeysAsync(new TracksByKeysRequest { Keys = { top.Take(24).Select(track => track.Key) } },
                        cancellationToken: token).ResponseAsync);
                    if (resolved?.Items is { Count: > 0 } repeat)
                    {
                        var keys = new QueueContext.Types.TrackKeys { Keys = { repeat.Select(track => track.Key) } };
                        items.Add(new ShelfModel
                        {
                            Title = "On repeat",
                            Strapline = "Your most played in the last 30 days",
                            SeeAll = () => Session.Navigate(typeof(ActivityPage), "Listening"),
                            Tiles = repeat.Select((track, index) => new Tile
                            {
                                Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track),
                                Open = () => Session.Daemon.Play(new QueueContext { Tracks = keys }, (uint)index),
                                Play = () => Session.Daemon.Play(new QueueContext { Tracks = keys }, (uint)index),
                                Menu = menu => TrackTileMenu(menu, track),
                            }).ToList(),
                        });
                    }
                    break;
                case "top_artists" when (await artists)?.Artists is { Count: > 0 } favorites:
                    items.Add(new ShelfModel
                    {
                        Title = "Your artists",
                        Tiles = favorites.Select(Tiles.Artist).ToList(),
                        SeeAll = () => Session.Navigate(typeof(ArtistsPage)),
                    });
                    break;
                case "playlists" when Session.Playlists.Playlists.Count > 0:
                    items.Add(new ShelfModel
                    {
                        Title = "Playlists",
                        Tiles = Session.Playlists.Playlists.Reverse().Take(12).Select(Tiles.Playlist).ToList(),
                        SeeAll = () => Session.Navigate(typeof(PlaylistsPage)),
                    });
                    break;
                case "source_feed" when (await home)?.Shelves is { Count: > 0 } landingShelves:
                    foreach (var shelf in landingShelves.Where(shelf => shelf.Items.Count > 0).Take(10))
                        items.Add(CatalogShelfModel(shelf, "source_feed"));
                    break;
                case "source_feed" when (await feed)?.Shelves is { Count: > 0 } catalog:
                    foreach (var shelf in catalog.Where(shelf => shelf.Items.Count > 0).Take(8))
                        items.Add(CatalogShelfModel(shelf));
                    break;
            }
        }

        if ((await home)?.Chips is { Count: > 0 } chips)
            topExtras.Add(Chips(chips));

        TopExtras.Children.Clear();
        foreach (var extra in topExtras) TopExtras.Children.Add(extra);
        TopExtras.Visibility = topExtras.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        var hasContent = topExtras.Count > 0 || items.Count > 0;
        _hasShelves = hasContent;
        List.ItemsSource = items;
        FooterExtra.Content = !kopuz && hasContent ? CustomizeLink() : null;
        if (hasContent)
        {
            State.Content = null;
        }
        else if (failedCount > 0)
        {
            State.Content = Message("\uE783", "Couldn't load Home", lastError ?? "Check your connection or source settings and try again.",
                ("Try again", Reload, true), ("Music sources", () => Session.Navigate(typeof(SourcesPage)), false));
        }
        else if (offline)
        {
            State.Content = Message("\uF384", "You're offline",
                "Connect to the internet to browse this source, or open your downloaded songs.",
                ("Downloads", () => Session.Navigate(typeof(ActivityPage), "Downloads"), true));
        }
        else
        {
            State.Content = Welcome();
        }

        bool Want(string key) => sections.Contains(key);
    }

    internal static ShelfModel CatalogShelfModel(CatalogShelf shelf, string? tag = null)
    {
        Action? seeAll = shelf.HasMoreRef && shelf.MoreRef.Length > 0
            ? () => Session.Navigate(typeof(DetailPage), new Detail.Catalog(shelf.MoreKind, shelf.MoreRef, shelf.Title))
            : null;
        return new ShelfModel
        {
            Title = shelf.Title,
            Tiles = shelf.Items.Select(Tiles.Catalog).ToList(),
            SeeAll = seeAll,
            Strapline = shelf.HasStrapline ? shelf.Strapline : null,
            Tag = tag,
        };
    }

    internal static Shelf CatalogShelfView(CatalogShelf shelf, string? tag = null)
    {
        Action? seeAll = shelf.HasMoreRef && shelf.MoreRef.Length > 0
            ? () => Session.Navigate(typeof(DetailPage), new Detail.Catalog(shelf.MoreKind, shelf.MoreRef, shelf.Title))
            : null;
        return new Shelf(shelf.Title, shelf.Items.Select(Tiles.Catalog).ToList(), seeAll, shelf.HasStrapline ? shelf.Strapline : null) { Tag = tag };
    }

    private static Task<T?> Null<T>() where T : class => Task.FromResult<T?>(null);

    private static void TrackTileMenu(MenuFlyout menu, TrackInfo track)
    {
        var single = new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } };
        Actions.Add(menu, "Play next", "\uE893", () => Session.Daemon.ChangeQueue(single, QueueMode.PlayNext));
        Actions.Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(single, QueueMode.Append));
        if (Session.Capabilities.TrackRadio)
            Actions.Add(menu, "Start track radio", "\uE93E", () => Session.Daemon.Play(new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }));
        Actions.Add(menu, "Share", "\uE72D", () => _ = Actions.ShareAsync(track));
    }

    private static void AlbumTileMenu(MenuFlyout menu, TrackInfo track)
    {
        var album = new QueueContext { Album = new QueueContext.Types.Id { Id_ = track.AlbumId } };
        Actions.Add(menu, "Play album", "\uE768", () => Session.Daemon.Play(album));
        Actions.Add(menu, "Shuffle album", "\uE8B1", () => Session.Daemon.Play(album, shuffle: true));
        Actions.Add(menu, "Play next", "\uE893", () => Session.Daemon.ChangeQueue(album, QueueMode.PlayNext));
        Actions.Add(menu, "Add to queue", "\uE710", () => Session.Daemon.ChangeQueue(album, QueueMode.Append));
        Actions.Separate(menu);
        Actions.Add(menu, "Go to album", "\uE93C", () => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId)));
        if (track.Credits.FirstOrDefault(credit => credit.HasKey) is { } credit)
            Actions.Add(menu, "Go to artist", "\uE77B", () => Session.Navigate(typeof(ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name }));
    }

    /// <summary>Secondary text on the hero's fixed dark backdrop, whatever the app theme.</summary>
    private static readonly SolidColorBrush HeroSecondary = new(Windows.UI.Color.FromArgb(200, 255, 255, 255));
    private static readonly SolidColorBrush HeroBg = new(Windows.UI.Color.FromArgb(255, 24, 24, 24));
    private static readonly SolidColorBrush HeroTint = new(Windows.UI.Color.FromArgb(128, 16, 16, 16));
    private static readonly LinearGradientBrush HeroWash = new()
    {
        StartPoint = new Windows.Foundation.Point(0, 0),
        EndPoint = new Windows.Foundation.Point(1, 0),
        GradientStops =
        {
            new GradientStop { Color = Windows.UI.Color.FromArgb(215, 0, 0, 0), Offset = 0 },
            new GradientStop { Color = Windows.UI.Color.FromArgb(80, 0, 0, 0), Offset = 1 },
        },
    };

    private static UIElement Hero(TrackInfo track)
    {
        var height = HomeSections.HeroHeight;
        var hc = global::Kopuz.Theme.HighContrast;
        var secondary = hc ? global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") : HeroSecondary;

        var artKey = Art.For(track);
        var backdrop = new Image { Stretch = Stretch.UniformToFill, Opacity = hc ? 0 : .75 };
        if (!hc && artKey is not null)
        {
            CancellationTokenSource? blurCts = null;
            async void LoadBackdrop()
            {
                blurCts?.Cancel();
                blurCts?.Dispose();
                blurCts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
                var token = blurCts.Token;
                var blurred = await Art.LoadBlurredAsync(artKey, size: 48, radius: 4, callerToken: token);
                if (!token.IsCancellationRequested && backdrop.IsLoaded) backdrop.Source = blurred;
            }
            backdrop.Loaded += (_, _) => LoadBackdrop();
            backdrop.Unloaded += (_, _) =>
            {
                blurCts?.Cancel();
                blurCts?.Dispose();
                blurCts = null;
                backdrop.Source = null;
            };
        }
        var cover = new Image { Stretch = Stretch.UniformToFill };
        Art.SetSize(cover, 480);
        Art.SetKey(cover, artKey);
        var coverSize = Math.Clamp(height - 64, 112, 320);
        var coverButton = new Button
        {
            Width = coverSize,
            Height = coverSize,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(8),
            BorderThickness = new Thickness(1),
            BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"),
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
            Content = new Grid
            {
                Children =
                {
                    new FontIcon { Glyph = "\uE93C", FontSize = 44, Foreground = global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush") },
                    cover,
                },
            },
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(coverButton, track.Album.Length > 0 ? track.Album : track.Title);
        coverButton.Click += (_, _) => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId));

        var start = new Button
        {
            Style = (Style)Application.Current.Resources["AccentButtonStyle"],
            Padding = new Thickness(20, 8, 20, 8),
            Content = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = 8,
                Children = { new FontIcon { Glyph = "\uF5B0", FontSize = 14 }, new TextBlock { Text = WireText.T("Start listening") } },
            },
        };
        start.Click += (_, _) => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = track.AlbumId } });
        var open = new Button { Content = WireText.T("Open album") };
        open.Click += (_, _) => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId));
        var heading = UiText.Skip(new TextBlock
        {
            Text = track.Album.Length > 0 ? track.Album : track.Title,
            Style = (Style)Application.Current.Resources["TitleLargeTextBlockStyle"],
            FontWeight = Microsoft.UI.Text.FontWeights.Bold,
            TextWrapping = TextWrapping.Wrap,
            MaxLines = 2,
            TextTrimming = TextTrimming.CharacterEllipsis,
        });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        var text = new StackPanel
        {
            Spacing = 6, VerticalAlignment = VerticalAlignment.Center,
            Children =
            {
                new TextBlock { Text = WireText.T("Featured album"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, Foreground = secondary },
                heading,
                UiText.Skip(new TextBlock { Text = WireText.F("by { $author }", track.Artist), Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"], FontWeight = Microsoft.UI.Text.FontWeights.Normal, Foreground = secondary }),
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 12, 0, 0), Children = { start, open } },
            },
        };
        var content = new Grid { ColumnSpacing = 28, Padding = new Thickness(32) };
        content.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        content.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(text, 1);
        content.Children.Add(coverButton);
        content.Children.Add(text);
        var hero = new Grid
        {
            Height = height,
            Background = hc
                ? global::Kopuz.Theme.Brush("CardBackgroundFillColorDefaultBrush")
                : HeroBg,
            RequestedTheme = hc ? ElementTheme.Default : ElementTheme.Dark,
        };
        if (!hc)
        {
            // Pre-blurred 48px bitmap + static tint/wash avoids per-frame AcrylicBrush capture during scrolling.
            var tint = new Microsoft.UI.Xaml.Shapes.Rectangle { Fill = HeroTint, IsHitTestVisible = false };
            var wash = new Microsoft.UI.Xaml.Shapes.Rectangle { Fill = HeroWash, IsHitTestVisible = false };
            hero.Children.Add(backdrop);
            hero.Children.Add(tint);
            hero.Children.Add(wash);
        }
        hero.Children.Add(content);
        return new Border
        {
            CornerRadius = new CornerRadius(8), Margin = new Thickness(36, 0, 36, 0),
            BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), BorderThickness = new Thickness(1), Child = hero,
        };
    }

    /// <summary>The source's moods and genres as chips over the first row, each opening its own page, as GPUI's home does.</summary>
    private static UIElement Chips(IEnumerable<CatalogChip> chips)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Padding = new Thickness(36, 0, 36, 0), HorizontalAlignment = HorizontalAlignment.Left };
        foreach (var chip in chips)
        {
            var button = new Button
            {
                Content = chip.Label, CornerRadius = new CornerRadius(global::Kopuz.Theme.Windows ? 4 : 8), Padding = new Thickness(12, 5, 12, 6), FontSize = global::Kopuz.Theme.Windows ? 14 : 13,
                Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"), BorderThickness = new Thickness(0),
            };
            button.Click += (_, _) => Session.Navigate(typeof(DetailPage), new Detail.Catalog(CatalogItemKind.CatalogItemPage, chip.Id, chip.Label));
            row.Children.Add(button);
        }
        var viewport = new HorizontalStripPanel { Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
        viewport.Children.Add(row);
        var scroller = new StripScroller(viewport, row, () => row.DesiredSize.Width);
        viewport.SizeChanged += (_, _) => scroller.Clamp();
        return viewport;
    }

    private async void OnCustomize(object sender, RoutedEventArgs args)
    {
        if (await HomeSections.EditAsync()) Reload();
    }

    /// <summary>The GPUI home's Continue card: the last song, its cover, and a Play/Pause pill that picks it back up.</summary>
    private static UIElement ContinueCard(TrackInfo track)
    {
        var cover = new Image { Stretch = Stretch.UniformToFill };
        Art.SetSize(cover, 320);
        Art.SetKey(cover, Art.For(track));
        var coverFrame = new Border
        {
            Width = 132,
            Height = 132,
            CornerRadius = new CornerRadius(8),
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
            Child = new Grid
            {
                Children =
                {
                    new FontIcon { Glyph = "\uE8D6", FontSize = 36, Foreground = global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush") },
                    cover,
                },
            },
        };
        var text = new StackPanel
        {
            Spacing = 4, VerticalAlignment = VerticalAlignment.Center,
            Children =
            {
                new TextBlock { Text = WireText.T("Continue"), FontSize = 12, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush") },
                UiText.Skip(new TextBlock { Text = track.Title, Style = (Style)Application.Current.Resources["TitleTextBlockStyle"], FontWeight = Microsoft.UI.Text.FontWeights.Bold,
                    TextTrimming = TextTrimming.CharacterEllipsis, TextWrapping = TextWrapping.NoWrap }),
                UiText.Skip(new TextBlock { Text = track.Artist, Style = (Style)Application.Current.Resources["Secondary"] }),
            },
        };
        var playGlyph = new FontIcon { Glyph = "\uE768", FontSize = 14 };
        var playLabel = new TextBlock { Text = WireText.T("Play"), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        var play = new Button
        {
            CornerRadius = new CornerRadius(22), Padding = new Thickness(22, 10, 22, 10), VerticalAlignment = VerticalAlignment.Center,
            Background = global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush"),
            Foreground = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush"), BorderThickness = new Thickness(0),
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { playGlyph, playLabel } },
        };
        void SyncPlay()
        {
            var active = Session.Daemon.Track?.Key == track.Key && Session.Daemon.Playing;
            playGlyph.Glyph = active ? "\uE769" : "\uE768";
            playLabel.Text = WireText.T(active ? "Pause" : "Play");
        }
        SyncPlay();
        play.Loaded += (_, _) => { Session.Daemon.StateChanged += SyncPlay; SyncPlay(); };
        play.Unloaded += (_, _) => Session.Daemon.StateChanged -= SyncPlay;
        play.Click += (_, _) =>
        {
            if (Session.Daemon.Track?.Key == track.Key) Session.Daemon.Toggle();
            else Session.Daemon.Play(new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } });
        };
        var grid = new Grid { ColumnSpacing = 20, Padding = new Thickness(18) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(text, 1);
        Grid.SetColumn(play, 2);
        grid.Children.Add(coverFrame);
        grid.Children.Add(text);
        grid.Children.Add(play);
        return new Border
        {
            Margin = new Thickness(36, 0, 36, 0), CornerRadius = new CornerRadius(12), Child = grid, BorderThickness = new Thickness(1),
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorDefaultBrush"),
            BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"),
        };
    }

    private UIElement CustomizeLink()
    {
        var link = new HyperlinkButton { Content = WireText.T("Customize Home"), HorizontalAlignment = HorizontalAlignment.Center };
        link.Click += async (_, _) =>
        {
            if (await HomeSections.EditAsync()) Reload();
        };
        return link;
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
        return Message("\uE8D6", "Let's get your music in here",
            "Point Kopuz at a folder of music on this PC, or connect Jellyfin, Subsonic, YouTube Music and more.", actions.ToArray());
    }
}

/// <summary>Which Home sections show, in what order, kept on this PC.</summary>
internal static class HomeSections
{
    public sealed record Entry(string Key, bool Shown);

    private static readonly (string Key, string Label)[] All =
    [
        ("hero", "Featured album"),
        ("continue_listening", "Jump back in"),
        ("for_you", "For you"),
        ("recently_added", "Recently added"),
        ("on_repeat", "On repeat"),
        ("top_artists", "Your artists"),
        ("new_releases", "New releases"),
        ("made_for_you", "Made for you"),
        ("playlists", "Playlists"),
        ("source_feed", "From your source"),
    ];

    private static readonly string FilePath = Path.Combine(App.SettingsPath, "home.json");

    public static double HeroHeight { get; private set; } = 300;

    private sealed record Saved(List<Entry> Sections, double HeroHeight);

    public static List<Entry> Load()
    {
        List<Entry> sections = [];
        try
        {
            if (JsonSerializer.Deserialize<Saved>(File.ReadAllText(FilePath)) is { } saved)
            {
                sections = saved.Sections.Where(entry => All.Any(known => known.Key == entry.Key)).ToList();
                HeroHeight = Math.Clamp(saved.HeroHeight, 180, 520);
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
        }
        foreach (var (key, _) in All)
            if (sections.All(entry => entry.Key != key)) sections.Add(new Entry(key, true));
        return sections;
    }

    private static void Save(List<Entry> sections, double heroHeight)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            File.WriteAllText(FilePath, JsonSerializer.Serialize(new Saved(sections, heroHeight)));
            HeroHeight = heroHeight;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Session.Notify("Kopuz couldn't save your Home layout.", InfoBarSeverity.Error);
        }
    }

    /// <summary>Show, hide and reorder sections; true when the user saved a change.</summary>
    public static async Task<bool> EditAsync()
    {
        var sections = Load();
        var list = new StackPanel { Spacing = 4, MinWidth = 380 };
        var height = new Slider { Header = WireText.T("Featured album height"), Minimum = 180, Maximum = 520, StepFrequency = 10, Value = HeroHeight };
        void Draw(string? focusKey = null, bool focusUp = true)
        {
            list.Children.Clear();
            Button? toFocus = null;
            for (var at = 0; at < sections.Count; at++)
            {
                var index = at;
                var entry = sections[index];
                var label = WireText.T(All.First(known => known.Key == entry.Key).Label);
                var row = new Grid { ColumnSpacing = 4 };
                row.ColumnDefinitions.Add(new ColumnDefinition());
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var shown = new CheckBox { Content = label, IsChecked = entry.Shown };
                shown.Click += (_, _) => sections[index] = entry with { Shown = shown.IsChecked == true };
                var up = new Button { Content = new FontIcon { Glyph = "\uE70E", FontSize = 12 }, IsEnabled = index > 0, Style = (Style)Application.Current.Resources["SubtleButton"] };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(up, $"Move {label} up");
                up.Click += (_, _) =>
                {
                    (sections[index - 1], sections[index]) = (sections[index], sections[index - 1]);
                    Draw(entry.Key, focusUp: true);
                };
                var down = new Button { Content = new FontIcon { Glyph = "\uE70D", FontSize = 12 }, IsEnabled = index < sections.Count - 1, Style = (Style)Application.Current.Resources["SubtleButton"] };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(down, $"Move {label} down");
                down.Click += (_, _) =>
                {
                    (sections[index + 1], sections[index]) = (sections[index], sections[index + 1]);
                    Draw(entry.Key, focusUp: false);
                };
                if (focusKey == entry.Key) toFocus = (focusUp && up.IsEnabled) ? up : down.IsEnabled ? down : up;
                Grid.SetColumn(up, 1);
                Grid.SetColumn(down, 2);
                row.Children.Add(shown);
                row.Children.Add(up);
                row.Children.Add(down);
                list.Children.Add(row);
            }
            toFocus?.Focus(FocusState.Programmatic);
        }
        Draw();
        var reset = new HyperlinkButton { Content = WireText.T("Reset to default") };
        reset.Click += (_, _) =>
        {
            sections = All.Select(known => new Entry(known.Key, true)).ToList();
            height.Value = 300;
            Draw();
        };
        var body = new StackPanel { Spacing = 12, Children = { list, height, reset } };
        var dialog = Dialogs.Create("Customize Home", new ScrollViewer { Content = body, MaxHeight = 520 }, "Save");
        if (await Dialogs.ShowAsync(dialog) != ContentDialogResult.Primary) return false;
        Save(sections, height.Value);
        return true;
    }
}

public sealed class HomeElementItem(Func<UIElement> build)
{
    private UIElement? _element;
    private HomeSectionHost? _owner;

    internal UIElement Attach(HomeSectionHost host)
    {
        if (_owner is not null && !ReferenceEquals(_owner, host))
            _owner.DetachElement();
        _owner = host;
        return _element ??= build();
    }

    internal void Detach(HomeSectionHost host)
    {
        if (ReferenceEquals(_owner, host)) _owner = null;
    }
}

public sealed class HomeSectionHost : ContentControl
{
    private Shelf? _shelf;
    private HomeElementItem? _boundElement;

    public HomeSectionHost()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        IsTabStop = false;
        Loaded += (_, _) => Sync();
        DataContextChanged += (_, _) => Sync();
        Unloaded += (_, _) => DetachElement();
    }

    internal void DetachElement()
    {
        if (_boundElement is null) return;
        Content = null;
        _boundElement.Detach(this);
        _boundElement = null;
    }

    private void Sync()
    {
        if (DataContext is ShelfModel model)
        {
            DetachElement();
            _shelf ??= new Shelf();
            _shelf.Bind(model);
            if (!ReferenceEquals(Content, _shelf)) Content = _shelf;
            return;
        }
        if (DataContext is HomeElementItem element)
        {
            if (ReferenceEquals(element, _boundElement) && Content is not null) return;
            DetachElement();
            _boundElement = element;
            Content = element.Attach(this);
            return;
        }
        DetachElement();
        if (Content is not null) Content = null;
    }
}
