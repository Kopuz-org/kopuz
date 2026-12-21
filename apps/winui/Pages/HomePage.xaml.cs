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
    public HomePage()
    {
        InitializeComponent();
    }

    public override string? Section => "Home";

    protected override void ShowDisconnected()
    {
        Greeting.Text = WireText.T(Format.Greeting());
        Subtitle.Text = "";
        Shelves.Children.Clear();
        State.Content = Disconnected();
    }

    protected override void ShowError(RpcException error)
    {
        Shelves.Children.Clear();
        State.Content = Message("\uE783", "Couldn't load Home", error.Status.Detail, ("Try again", Reload, false));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        var kopuz = Session.Window.Look == Look.Kopuz;
        Greeting.Text = WireText.T(kopuz ? "Home" : Format.Greeting());
        Subtitle.Text = kopuz ? "" : Session.Source is { } source ? WireText.F("Listening from { $source }", source.Name) : "";
        Subtitle.Visibility = kopuz ? Visibility.Collapsed : Visibility.Visible;
        CustomizeButton.Visibility = Visibility.Visible;
        if (Shelves.Children.Count == 0) State.Content = LoadingView("Loading home…");
        var sections = HomeSections.Load().Where(section => section.Shown).Select(section => section.Key).ToList();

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
        var forYou = Want("for_you") && !(Session.Network is { } network && network.OfflineMode != OfflineMode.Off)
            ? Safe(Session.Daemon.Api.GetForYouAsync(new GetForYouRequest(), cancellationToken: token).ResponseAsync) : Null<ForYou>();
        var landing = Session.Capabilities.Pages.FirstOrDefault();
        var home = landing is not null
            ? Safe(Session.Daemon.Api.GetCatalogDetailAsync(new CatalogDetailRequest { Kind = CatalogItemKind.CatalogItemPage, Id = landing.Id }, cancellationToken: token).ResponseAsync)
            : Null<CatalogDetail>();
        var feed = Want("source_feed") && Session.Capabilities.Discover && landing is null
            ? Safe(Session.Daemon.Api.GetCatalogAsync(new CatalogRequest(), cancellationToken: token).ResponseAsync) : Null<CatalogPage>();
        await Task.WhenAll(recentTracks, recentAlbums, artists, newest, topGenre, stats, forYou, feed, home);
        token.ThrowIfCancellationRequested();

        var built = new List<UIElement>();
        foreach (var key in sections)
        {
            switch (key)
            {
                case "hero" when (await recentTracks)?.Items.FirstOrDefault(track => track.AlbumId.Length > 0) is { } latest:
                    built.Add(kopuz ? ContinueCard((await recentTracks)!.Items[0]) : Hero(latest));
                    break;
                case "continue_listening" when (await recentTracks)?.Items is { Count: > 0 } played:
                    built.Add(new Shelf("Jump back in", played.Where(track => track.AlbumId.Length > 0).DistinctBy(track => track.AlbumId).Take(12)
                        .Select(track => new Tile
                        {
                            Title = track.Album.Length > 0 ? track.Album : track.Title, Subtitle = track.Artist, ArtKey = Art.For(track), Glyph = "",
                            Open = () => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId)),
                            Play = () => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = track.AlbumId } }),
                            Menu = menu => TrackTileMenu(menu, track),
                        }).ToList()));
                    break;
                case "for_you" when (await forYou)?.Mix?.Items is { Count: > 0 } mix:
                    var mixKeys = new QueueContext.Types.TrackKeys { Keys = { mix.Select(track => track.Key) } };
                    built.Add(new Shelf("For you", mix.Take(24).Select((track, index) => new Tile
                    {
                        Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track),
                        Open = () => Session.Daemon.Play(new QueueContext { Tracks = mixKeys }, (uint)index),
                        Play = () => Session.Daemon.Play(new QueueContext { Tracks = mixKeys }, (uint)index),
                        Menu = menu => TrackTileMenu(menu, track),
                    }).ToList(), strapline: "A mix from radios of the songs you like") { Tag = "for_you" });
                    if (built[^1] is Shelf forYouShelf) forYouShelf.AddHeaderButton("\uE72C", "Make a new mix", async () => { await Extras.RefreshForYouAsync(); Reload(); });
                    break;
                case "recently_added" when (await recentAlbums)?.Albums is { Count: > 0 } albums:
                    built.Add(new Shelf("Recently added", albums.DistinctBy(album => album.Id).Select(Tiles.Album).ToList(),
                        () => Session.Navigate(typeof(AlbumsPage), "Recent")));
                    break;
                case "new_releases" when (await newest)?.Albums is { Count: > 0 } releases:
                    built.Add(new Shelf("New releases", releases.Where(album => album.Year > 0).DistinctBy(album => album.Id).Take(12)
                        .Select(Tiles.Album).ToList(), () => Session.Navigate(typeof(AlbumsPage), "Year")));
                    break;
                case "made_for_you" when (await topGenre)?.HasGenre == true && (await topGenre)!.Genre.Length > 0:
                    var genre = (await topGenre)!.Genre;
                    var inGenre = await Safe(Session.Daemon.Api.GetAlbumsAsync(new AlbumsRequest { Query = new AlbumQuery { Genre = genre }, Page = new Page { Limit = 40 } },
                        cancellationToken: token).ResponseAsync);
                    if (inGenre?.Albums is { Count: > 0 } picks)
                        built.Add(new Shelf($"Made for you: {genre}", picks.OrderBy(_ => Random.Shared.Next()).Take(12).Select(Tiles.Album).ToList(),
                            () => Session.Navigate(typeof(DetailPage), new Detail.Genre(genre))));
                    break;
                case "on_repeat" when (await stats)?.Tracks is { Count: > 0 } top:
                    var resolved = await Safe(Session.Daemon.Api.GetTracksByKeysAsync(new TracksByKeysRequest { Keys = { top.Take(24).Select(track => track.Key) } },
                        cancellationToken: token).ResponseAsync);
                    if (resolved?.Items is { Count: > 0 } repeat)
                    {
                        var keys = new QueueContext.Types.TrackKeys { Keys = { repeat.Select(track => track.Key) } };
                        built.Add(new Shelf("On repeat", repeat.Select((track, index) => new Tile
                        {
                            Title = track.Title, Subtitle = track.Artist, ArtKey = Art.For(track),
                            Open = () => Session.Daemon.Play(new QueueContext { Tracks = keys }, (uint)index),
                            Play = () => Session.Daemon.Play(new QueueContext { Tracks = keys }, (uint)index),
                            Menu = menu => TrackTileMenu(menu, track),
                        }).ToList(), () => Session.Navigate(typeof(ActivityPage), "Listening"), "Your most played in the last 30 days"));
                    }
                    break;
                case "top_artists" when (await artists)?.Artists is { Count: > 0 } favorites:
                    built.Add(new Shelf("Your artists", favorites.Select(Tiles.Artist).ToList(), () => Session.Navigate(typeof(ArtistsPage))));
                    break;
                case "playlists" when Session.Playlists.Playlists.Count > 0:
                    built.Add(new Shelf("Playlists", Session.Playlists.Playlists.Reverse().Take(12).Select(Tiles.Playlist).ToList(),
                        () => Session.Navigate(typeof(PlaylistsPage))));
                    break;
                case "source_feed" when (await home)?.Shelves is { Count: > 0 } landingShelves:
                    foreach (var shelf in landingShelves.Where(shelf => shelf.Items.Count > 0).Take(10))
                        built.Add(new Shelf(shelf.Title, shelf.Items.Select(Tiles.Catalog).ToList(), strapline: shelf.HasStrapline ? shelf.Strapline : null) { Tag = "source_feed" });
                    break;
                case "source_feed" when (await feed)?.Shelves is { Count: > 0 } catalog:
                    foreach (var shelf in catalog.Where(shelf => shelf.Items.Count > 0).Take(8))
                        built.Add(new Shelf(shelf.Title, shelf.Items.Select(Tiles.Catalog).ToList(), strapline: shelf.HasStrapline ? shelf.Strapline : null));
                    break;
            }
        }

        if ((await home)?.Chips is { Count: > 0 } chips)
        {
            var at = built.FindIndex(element => (element as FrameworkElement)?.Tag as string == "for_you");
            if (at < 0) at = built.FindIndex(element => (element as FrameworkElement)?.Tag as string == "source_feed");
            if (at < 0) at = built.FindIndex(element => element is Shelf);
            built.Insert(at < 0 ? built.Count : at, Chips(chips));
        }
        Shelves.Children.Clear();
        foreach (var element in built) Shelves.Children.Add(element);
        if (!kopuz) Shelves.Children.Add(CustomizeLink());
        State.Content = built.Count > 0 ? null : Welcome();

        bool Want(string key) => sections.Contains(key);
    }

    private static Task<T?> Null<T>() where T : class => Task.FromResult<T?>(null);

    private static void TrackTileMenu(MenuFlyout menu, TrackInfo track)
    {
        var single = new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } };
        Actions.Add(menu, "Play next", "", () => Session.Daemon.ChangeQueue(single, QueueMode.PlayNext));
        Actions.Add(menu, "Add to queue", "", () => Session.Daemon.ChangeQueue(single, QueueMode.Append));
        if (Session.Capabilities.TrackRadio)
            Actions.Add(menu, "Start track radio", "", () => Session.Daemon.Play(new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }));
        Actions.Add(menu, "Share", "", () => _ = Actions.ShareAsync(track));
    }

    /// <summary>The newest album played, large, with its cover washed behind it.</summary>
    /// <summary>Secondary text on the hero's fixed dark backdrop, whatever the app theme.</summary>
    private static readonly SolidColorBrush HeroSecondary = new(Windows.UI.Color.FromArgb(200, 255, 255, 255));

    private static UIElement Hero(TrackInfo track)
    {
        var height = HomeSections.HeroHeight;
        var backdrop = new Image { Stretch = Stretch.UniformToFill, Opacity = .55 };
        Art.SetSize(backdrop, 96);
        Art.SetKey(backdrop, Art.For(track));
        var cover = new Image { Stretch = Stretch.UniformToFill };
        Art.SetSize(cover, 480);
        Art.SetKey(cover, Art.For(track));
        var coverFrame = new Border
        {
            Width = height - 64, Height = height - 64, CornerRadius = new CornerRadius(8), Child = cover,
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
        };
        var start = new Button { Style = (Style)Application.Current.Resources["AccentButtonStyle"], Padding = new Thickness(20, 8, 20, 8),
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "", FontSize = 14 }, new TextBlock { Text = WireText.T("Start listening") } } } };
        start.Click += (_, _) => Session.Daemon.Play(new QueueContext { Album = new QueueContext.Types.Id { Id_ = track.AlbumId } });
        var open = new Button { Content = "Open album" };
        open.Click += (_, _) => Session.Navigate(typeof(DetailPage), new Detail.Album(track.AlbumId));
        var heading = UiText.Skip(new TextBlock
        {
            Text = track.Album.Length > 0 ? track.Album : track.Title,
            Style = (Style)Application.Current.Resources["TitleLargeTextBlockStyle"],
            FontWeight = Microsoft.UI.Text.FontWeights.Bold, TextWrapping = TextWrapping.Wrap, MaxLines = 2, TextTrimming = TextTrimming.CharacterEllipsis,
        });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        var text = new StackPanel
        {
            Spacing = 6, VerticalAlignment = VerticalAlignment.Center,
            Children =
            {
                new TextBlock { Text = WireText.T("Featured album"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, Foreground = HeroSecondary },
                heading,
                UiText.Skip(new TextBlock { Text = WireText.F("by { $author }", track.Artist), Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"], FontWeight = Microsoft.UI.Text.FontWeights.Normal, Foreground = HeroSecondary }),
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 12, 0, 0), Children = { start, open } },
            },
        };
        var content = new Grid { ColumnSpacing = 28, Padding = new Thickness(32) };
        content.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        content.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(text, 1);
        content.Children.Add(coverFrame);
        content.Children.Add(text);
        var blur = new Microsoft.UI.Xaml.Shapes.Rectangle
        {
            Fill = new AcrylicBrush
            {
                TintColor = Windows.UI.Color.FromArgb(255, 16, 16, 16), TintOpacity = 0.45,
                FallbackColor = Windows.UI.Color.FromArgb(224, 16, 16, 16),
            },
        };
        var wash = new Microsoft.UI.Xaml.Shapes.Rectangle
        {
            Fill = new LinearGradientBrush
            {
                StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(1, 0),
                GradientStops = { new GradientStop { Color = Windows.UI.Color.FromArgb(200, 0, 0, 0), Offset = 0 }, new GradientStop { Color = Windows.UI.Color.FromArgb(60, 0, 0, 0), Offset = 1 } },
            },
        };
        var hero = new Grid
        {
            Height = height, Background = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 24, 24, 24)),
            Children = { backdrop, blur, wash, content }, RequestedTheme = ElementTheme.Dark,
        };
        return new Border
        {
            CornerRadius = new CornerRadius(8), Margin = new Thickness(36, 0, 36, 0),
            BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), BorderThickness = new Thickness(1), Child = hero,
        };
    }

    /// <summary>The source's moods and genres as chips over the first row, each opening its own page, as GPUI's home does.</summary>
    private static UIElement Chips(IEnumerable<CatalogChip> chips)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Padding = new Thickness(36, 0, 36, 0) };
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
        var scroller = new ScrollViewer
        {
            Content = row, HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
        };
        SideScroll.Attach(scroller);
        return scroller;
    }

    private async void OnCustomize(object sender, RoutedEventArgs args)
    {
        if (await HomeSections.EditAsync()) Reload();
    }

    /// <summary>The GPUI home's Continue card: the last song, its cover, and a white Play pill that picks it back up.</summary>
    private static UIElement ContinueCard(TrackInfo track)
    {
        var cover = new Image { Stretch = Stretch.UniformToFill };
        Art.SetSize(cover, 320);
        Art.SetKey(cover, Art.For(track));
        var coverFrame = new Border { Width = 132, Height = 132, CornerRadius = new CornerRadius(8), Child = cover,
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush") };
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
        var play = new Button
        {
            CornerRadius = new CornerRadius(22), Padding = new Thickness(22, 10, 22, 10), VerticalAlignment = VerticalAlignment.Center,
            Background = global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush"),
            Foreground = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush"), BorderThickness = new Thickness(0),
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "", FontSize = 14 },
                new TextBlock { Text = "Play", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold } } },
        };
        play.Click += (_, _) =>
        {
            // Play resumes a paused track but never pauses a playing one, whatever the label says.
            if (Session.Daemon.Track?.Key == track.Key)
            {
                if (!Session.Daemon.Playing) Session.Daemon.Toggle();
            }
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
        var link = new HyperlinkButton { Content = "Customize Home", HorizontalAlignment = HorizontalAlignment.Center };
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
        return Message("", "Let's get your music in here",
            "Point Kopuz at a folder of music on this PC, or connect Jellyfin, Subsonic, YouTube Music and more.", actions.ToArray());
    }

    private static async Task<T?> Safe<T>(Task<T> call) where T : class
    {
        try
        {
            return await call;
        }
        // Every shelf is optional: one that fails (a source backend's Internal, say) is left out and the rest still show.
        catch (RpcException error) when (error.StatusCode != StatusCode.Cancelled)
        {
            return null;
        }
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
        var height = new Slider { Header = "Featured album height", Minimum = 180, Maximum = 520, StepFrequency = 10, Value = HeroHeight };
        void Draw()
        {
            list.Children.Clear();
            for (var at = 0; at < sections.Count; at++)
            {
                var index = at;
                var entry = sections[index];
                var label = All.First(known => known.Key == entry.Key).Label;
                var row = new Grid { ColumnSpacing = 4 };
                row.ColumnDefinitions.Add(new ColumnDefinition());
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var shown = new CheckBox { Content = label, IsChecked = entry.Shown };
                shown.Click += (_, _) => sections[index] = entry with { Shown = shown.IsChecked == true };
                var up = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = index > 0, Style = (Style)Application.Current.Resources["SubtleButton"] };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(up, $"Move {label} up");
                up.Click += (_, _) =>
                {
                    (sections[index - 1], sections[index]) = (sections[index], sections[index - 1]);
                    Draw();
                };
                var down = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, IsEnabled = index < sections.Count - 1, Style = (Style)Application.Current.Resources["SubtleButton"] };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(down, $"Move {label} down");
                down.Click += (_, _) =>
                {
                    (sections[index + 1], sections[index]) = (sections[index], sections[index + 1]);
                    Draw();
                };
                Grid.SetColumn(up, 1);
                Grid.SetColumn(down, 2);
                row.Children.Add(shown);
                row.Children.Add(up);
                row.Children.Add(down);
                list.Children.Add(row);
            }
        }
        Draw();
        var reset = new HyperlinkButton { Content = "Reset to default" };
        reset.Click += (_, _) =>
        {
            sections = All.Select(known => new Entry(known.Key, true)).ToList();
            height.Value = 300;
            Draw();
        };
        var body = new StackPanel { Spacing = 12, Children = { list, height, reset } };
        var dialog = Dialogs.Create("Customize Home", new ScrollViewer { Content = body, MaxHeight = 520 }, "Save");
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return false;
        Save(sections, height.Value);
        return true;
    }
}
