using System.Text.Json;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Kopuz;

/// <summary>
/// The Ctrl+K palette: commands, places, playlists and the library in one box. A leading <c>&gt;</c>, <c>@</c>,
/// <c>#</c> or <c>:</c> narrows it to commands, artists, albums or playlists, as in the GPUI app.
/// </summary>
public sealed partial class MainWindow
{
    private const int RecentLimit = 5;
    private static string PalettePath => Path.Combine(SettingsDirectory, "palette.json");

    private CommandPalette? _palette;
    private PaletteRecents? _recents;

    private sealed record PaletteRecents(List<string> Commands, List<string> Searches);

    /// <summary>What the daemon found for one query, each part empty when it was not asked or failed.</summary>
    private sealed record Found(List<string> Suggestions, List<TrackInfo> Tracks, List<Tile> Albums, List<Tile> Artists);

    private enum PaletteMode { Everything, Commands, Artists, Albums, Playlists }

    internal void TogglePalette()
    {
        if (MiniPlayer.Visibility == Visibility.Visible) return;
        if (_palette?.IsOpen == true)
        {
            _palette.Close();
            return;
        }
        if (_palette is null)
        {
            _palette = new CommandPalette { Immediate = typed => PaletteSections(typed, null), Search = PaletteSearch };
            Grid.SetRowSpan(_palette, 3);
            _palette.Picked += Remember;
            Root.Children.Add(_palette);
        }
        _palette.Open();
    }

    private static (PaletteMode Mode, string Query) ParsePalette(string typed)
    {
        var trimmed = typed.TrimStart();
        if (trimmed.Length > 0)
        {
            var mode = trimmed[0] switch
            {
                '>' => PaletteMode.Commands,
                '@' => PaletteMode.Artists,
                '#' => PaletteMode.Albums,
                ':' => PaletteMode.Playlists,
                _ => PaletteMode.Everything,
            };
            if (mode != PaletteMode.Everything) return (mode, trimmed[1..].Trim());
        }
        return (PaletteMode.Everything, typed.Trim());
    }

    private List<PaletteSection> PaletteSections(string typed, Found? found)
    {
        var (mode, query) = ParsePalette(typed);
        var sections = new List<PaletteSection>();
        var searching = query.Length > 0;
        var commands = PaletteCommands().Select(item => item with { Title = WireText.T(item.Title) }).ToList();
        var places = PalettePlaces().ToList();

        if (mode is PaletteMode.Everything or PaletteMode.Commands && CurrentTrackItem() is { } current && (!searching || Score(current.Title, query) >= 0))
            sections.Add(new("Now playing", [current]));

        switch (mode)
        {
            case PaletteMode.Commands:
                sections.Add(new("Commands", Ranked(commands, query, 30)));
                break;
            case PaletteMode.Playlists:
                sections.Add(new("Playlists", Ranked(PalettePlaylists(), query, 30)));
                break;
            case PaletteMode.Artists:
                sections.Add(new("Artists", found?.Artists.Select(tile => FromTile(tile)).ToList() ?? []));
                break;
            case PaletteMode.Albums:
                sections.Add(new("Albums", found?.Albums.Select(tile => FromTile(tile)).ToList() ?? []));
                break;
            case PaletteMode.Everything when !searching:
                var known = commands.Concat(places).Where(item => item.Id is not null).ToDictionary(item => item.Id!);
                var recents = Recents();
                sections.Add(new("Recent", recents.Commands.Select(id => known.GetValueOrDefault(id)).OfType<PaletteItem>().ToList()));
                sections.Add(new("Recent searches", recents.Searches.Select(text =>
                    new PaletteItem(text, "", () => { }) { Fill = text }).ToList()));
                sections.Add(new("Go to", places));
                sections.Add(new("Commands", commands));
                break;
            default:
                sections.Add(new("Commands", Ranked(commands, query, 4)));
                if (found is not null)
                {
                    sections.Add(new("Suggestions", found.Suggestions
                        .Where(text => !string.Equals(text, query, StringComparison.CurrentCultureIgnoreCase))
                        .Select(text => new PaletteItem(text, "", () => { }) { Fill = text }).ToList()));
                    sections.Add(new("Songs", found.Tracks.Select(SongItem).ToList()));
                    sections.Add(new("Albums", found.Albums.Select(tile => FromTile(tile)).ToList()));
                    sections.Add(new("Artists", found.Artists.Select(tile => FromTile(tile)).ToList()));
                }
                sections.Add(new("Playlists", Ranked(PalettePlaylists(), query, 4)));
                sections.Add(new("Go to", Ranked(places, query, 4)));
                sections.Add(new("Search", [new PaletteItem(WireText.F("Search for “{ $query }”", query), "", () => Navigate(typeof(SearchPage), query))
                {
                    Subtitle = "All results", Hint = Shortcuts.Text("search"),
                }]));
                break;
        }
        return sections;
    }

    private Task<IReadOnlyList<PaletteSection>>? PaletteSearch(string typed, CancellationToken token)
    {
        var (mode, query) = ParsePalette(typed);
        if (!Daemon.Connected) return null;
        if (mode is PaletteMode.Commands or PaletteMode.Playlists) return null;
        if (mode == PaletteMode.Everything && query.Length == 0) return null;
        return Run();

        async Task<IReadOnlyList<PaletteSection>> Run()
        {
            using var linked = CancellationTokenSource.CreateLinkedTokenSource(token, Lifetime);
            var found = await FindAsync(mode, query, linked.Token);
            linked.Token.ThrowIfCancellationRequested();
            return PaletteSections(typed, found);
        }
    }

    private async Task<Found> FindAsync(PaletteMode mode, string query, CancellationToken token)
    {
        var found = new Found([], [], [], []);
        var api = Daemon.Api;
        async Task Quietly(Func<Task> call)
        {
            try { await call(); }
            catch (RpcException) when (!token.IsCancellationRequested) { }
        }

        var calls = new List<Task>();
        if (mode is PaletteMode.Everything or PaletteMode.Artists)
            calls.Add(Quietly(async () =>
            {
                var request = new ArtistsRequest { Query = new ArtistQuery(), Page = new V1.Page { Limit = mode == PaletteMode.Artists ? 20u : 4u } };
                if (query.Length > 0) request.Query.Search = query;
                var page = await api.GetArtistsAsync(request, cancellationToken: token);
                found.Artists.InsertRange(0, page.Artists.Select(Tiles.Artist));
            }));
        if (mode == PaletteMode.Albums)
            calls.Add(Quietly(async () =>
            {
                var request = new AlbumsRequest { Query = new AlbumQuery(), Page = new V1.Page { Limit = mode == PaletteMode.Albums ? 20u : 4u } };
                if (query.Length > 0) request.Query.Search = query;
                var page = await api.GetAlbumsAsync(request, cancellationToken: token);
                found.Albums.AddRange(page.Albums.Select(Tiles.Album));
            }));
        if (mode == PaletteMode.Everything)
        {
            calls.Add(Quietly(async () =>
            {
                var suggestions = await api.GetSearchSuggestionsAsync(new SearchSuggestionsRequest { Query = query }, cancellationToken: token);
                found.Suggestions.AddRange(suggestions.Suggestions.Select(item => item.Text).Where(text => text.Length > 0)
                    .Distinct(StringComparer.CurrentCultureIgnoreCase).Take(3));
            }));
            calls.Add(Quietly(async () =>
            {
                var results = await api.SearchAsync(new SearchRequest { Query = query }, cancellationToken: token);
                var items = results.Shelves.SelectMany(shelf => shelf.Items).ToList();
                found.Tracks.AddRange(results.Tracks.Concat(items.Where(item => item.Track is not null).Select(item => item.Track))
                    .DistinctBy(track => track.Key).Take(6));
                found.Albums.AddRange(results.Albums.Select(Tiles.Album)
                    .Concat(items.Where(item => item.Track is null && item.Kind == CatalogItemKind.CatalogItemAlbum).Select(Tiles.Catalog))
                    .Take(4));
                found.Artists.AddRange(items.Where(item => item.Kind == CatalogItemKind.CatalogItemArtist).Select(Tiles.Catalog));
            }));
        }
        await Task.WhenAll(calls);
        var artists = found.Artists.DistinctBy(tile => tile.Title, StringComparer.CurrentCultureIgnoreCase)
            .Take(mode == PaletteMode.Artists ? 20 : 4).ToList();
        found.Artists.Clear();
        found.Artists.AddRange(artists);
        return found;
    }

    private IEnumerable<PaletteItem> PaletteCommands()
    {
        yield return new("Keyboard shortcuts", "\uE765", () => _ = Controls.ShortcutSheet.ShowAsync()) { Id = "shortcuts", Hint = Shortcuts.Text("shortcuts") };
        var daemon = Daemon;
        if (daemon.CanTransport)
        {
            yield return new(daemon.Playing ? "Pause" : "Play", daemon.ToggleGlyph, daemon.Toggle) { Id = "toggle", Hint = Shortcuts.Text("toggle") };
            yield return new("Next song", "", daemon.Next) { Id = "next", Hint = Shortcuts.Text("next") };
            yield return new("Previous song", "", daemon.Previous) { Id = "previous", Hint = Shortcuts.Text("previous") };
        }
        if (daemon.Connected)
        {
            yield return new("Open a shared link…", "\uE71B", () => _ = Extras.AskListenLinkAsync()) { Id = "listen-link" };
            var shuffle = daemon.State?.Queue?.Shuffle == true;
            yield return new(shuffle ? "Turn shuffle off" : "Turn shuffle on", "",
                () => daemon.SetMode(new SetMode { Shuffle = !shuffle })) { Id = "shuffle" };
            var loop = daemon.State?.Queue?.Loop ?? LoopMode.None;
            var (label, next) = loop switch
            {
                LoopMode.Queue => ("Repeat one", LoopMode.Track),
                LoopMode.Track => ("Turn repeat off", LoopMode.None),
                _ => ("Repeat all", LoopMode.Queue),
            };
            yield return new(label, loop == LoopMode.Queue ? "" : "", () => daemon.SetMode(new SetMode { Loop = next })) { Id = "repeat" };
        }
        if (daemon.Connected && daemon.Track is { } track)
        {
            if (Session.FavoritesKnown)
            {
                var favorite = Session.IsFavorite(track.Key);
                yield return new(favorite ? "Remove from favorites" : "Add to favorites", favorite ? "" : "",
                    () => Session.SetFavorite(track.Key, !favorite)) { Id = "favorite", Subtitle = track.Title };
            }
            yield return new("Open now playing", "", () => ShowNowPlaying(true)) { Id = "now-playing" };
        }
        yield return new(_pane == SidePane.Queue ? "Hide queue" : "Show queue", "",
            () => SetPane(_pane == SidePane.Queue ? SidePane.None : SidePane.Queue)) { Id = "queue" };
        yield return new(_pane == SidePane.Lyrics ? "Hide lyrics" : "Show lyrics", "",
            () => SetPane(_pane == SidePane.Lyrics ? SidePane.None : SidePane.Lyrics)) { Id = "lyrics" };
        yield return new("Mini player", "", EnterMiniPlayer) { Id = "mini", Hint = Shortcuts.Text("mini") };
        if (ContentFrame.CanGoBack) yield return new("Go back", "", GoBack) { Id = "back", Hint = "Alt+Left" };
        if (ContentFrame.CanGoForward) yield return new("Go forward", "", () => ContentFrame.GoForward()) { Id = "forward" };
        if (Session.CanEditPlaylists) yield return new("New playlist", "", () => _ = NewPlaylistAsync()) { Id = "new-playlist" };
        var capabilities = Session.Capabilities;
        if (daemon.Connected && (capabilities.ScanFolders || capabilities.Sync))
            yield return new(capabilities.ScanFolders ? "Scan music folders" : "Sync library", "",
                () => _ = Actions.RefreshLibraryAsync()) { Id = "refresh" };
        if (daemon.Connected)
        {
            var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
            yield return new(offline ? "Leave offline mode" : "Go offline", "",
                () => _ = SetOfflineAsync(!offline)) { Id = "offline" };
        }
        foreach (var source in Session.Sources.Where(source => !source.Active))
            yield return new(WireText.F("Switch to { $source }", source.Name), "", () => _ = SelectSourceAsync(source.Id))
            {
                Id = $"source:{source.Id}", Subtitle = WireText.T("Source"),
            };
        yield return _look == Look.Kopuz
            ? new("Use the Windows layout", "", () => Look = Look.Windows) { Id = "look" }
            : new("Use the Kopuz layout", "", () => Look = Look.Kopuz) { Id = "look" };
        if (_look == Look.Windows)
        {
            if (_theme != ElementTheme.Light) yield return new("Use light theme", "", () => Theme = ElementTheme.Light) { Id = "theme-light" };
            if (_theme != ElementTheme.Dark) yield return new("Use dark theme", "", () => Theme = ElementTheme.Dark) { Id = "theme-dark" };
            if (_theme != ElementTheme.Default) yield return new("Follow the Windows theme", "", () => Theme = ElementTheme.Default) { Id = "theme-system" };
        }
        yield return new("Search the library", "", FocusSearch) { Id = "search", Hint = Shortcuts.Text("search") };
    }

    private IEnumerable<PaletteItem> PalettePlaces()
    {
        (string Tag, string Label, string Glyph, bool Shown)[] places =
        [
            ("Home", "Home", "", true),
            ("Discover", "Discover", "", Session.Capabilities.Discover),
            ("Radio", "Radio", "", true),
            ("Songs", "Songs", "", true),
            ("Albums", "Albums", "", true),
            ("Artists", "Artists", "", true),
            ("Genres", "Genres", "", Session.HasGenres),
            ("Favorites", "Favorites", "", true),
            ("Playlists", "Playlists", "", true),
            ("Downloader", "Downloads", "", true),
            ("Activity", "Activity", "", true),
            ("Sources", "Music sources", "", true),
            ("Settings", "Settings", "", true),
        ];
        return places.Where(place => place.Shown)
            .Select(place => new PaletteItem(WireText.T(place.Label), place.Glyph, () => NavigateTo(place.Tag)) { Id = $"go:{place.Tag}" });
    }

    private IEnumerable<PaletteItem> PalettePlaylists() => Session.Playlists.Playlists.Select(playlist =>
        FromTile(Tiles.Playlist(playlist)) with { Glyph = "" });

    private PaletteItem? CurrentTrackItem() => Daemon.Connected && Daemon.Track is { } track
        ? new PaletteItem(track.Title, "", () => ShowNowPlaying(true))
        {
            Subtitle = Format.Join(Daemon.Playing ? "Playing" : "Paused", track.Artist), ArtKey = Art.For(track),
        }
        : null;

    private PaletteItem SongItem(TrackInfo track) => new(track.Title, "", () => Daemon.Play(Session.Capabilities.SearchRadio
        ? new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }
        : new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } }))
    {
        Subtitle = Format.Join("Song", track.Artist), ArtKey = Art.For(track),
    };

    private static PaletteItem FromTile(Tile tile) => new(tile.Title, tile.Glyph, () => tile.Open?.Invoke())
    {
        Subtitle = tile.Subtitle, ArtKey = tile.ArtKey, Round = tile.Round,
    };

    /// <summary>The best matches first, or every item in its own order when nothing is typed.</summary>
    private static List<PaletteItem> Ranked(IEnumerable<PaletteItem> items, string query, int limit)
    {
        if (query.Length == 0) return items.Take(limit).ToList();
        return items.Select(item => (Item: item, Score: Math.Max(Score(item.Title, query), Score(item.Subtitle ?? "", query) - 200)))
            .Where(scored => scored.Score >= 0)
            .OrderByDescending(scored => scored.Score)
            .Take(limit)
            .Select(scored => scored.Item)
            .ToList();
    }

    /// <summary>How well <paramref name="query"/> matches: a word start beats a substring beats letters in order; -1 for no match.</summary>
    private static int Score(string text, string query)
    {
        if (query.Length == 0) return 0;
        var at = text.IndexOf(query, StringComparison.CurrentCultureIgnoreCase);
        if (at >= 0)
        {
            var wordStart = at == 0 || !char.IsLetterOrDigit(text[at - 1]);
            return (wordStart ? 1000 : 600) - at - (text.Length - query.Length);
        }
        var gaps = 0;
        var next = 0;
        foreach (var letter in query)
        {
            if (char.IsWhiteSpace(letter)) continue;
            var found = text.IndexOf(letter.ToString(), next, StringComparison.CurrentCultureIgnoreCase);
            if (found < 0) return -1;
            gaps += found - next;
            next = found + 1;
        }
        // Letters scattered across the whole label match nearly anything, so only fairly tight runs count.
        return gaps > query.Length * 2 ? -1 : 300 - gaps * 10;
    }

    private PaletteRecents Recents()
    {
        if (_recents is not null) return _recents;
        try
        {
            _recents = JsonSerializer.Deserialize<PaletteRecents>(File.ReadAllText(PalettePath));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
        }
        return _recents ??= new PaletteRecents([], []);
    }

    private void Remember(PaletteItem item, string typed)
    {
        var recents = Recents();
        var (mode, query) = ParsePalette(typed);
        if (item.Id is { } id) Push(recents.Commands, id);
        else if (mode == PaletteMode.Everything && query.Length > 0) Push(recents.Searches, query);
        try
        {
            Directory.CreateDirectory(SettingsDirectory);
            File.WriteAllText(PalettePath, JsonSerializer.Serialize(recents));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
        }

        static void Push(List<string> list, string value)
        {
            list.RemoveAll(existing => string.Equals(existing, value, StringComparison.CurrentCultureIgnoreCase));
            list.Insert(0, value);
            if (list.Count > RecentLimit) list.RemoveRange(RecentLimit, list.Count - RecentLimit);
        }
    }

    private async Task SetOfflineAsync(bool offline)
    {
        try
        {
            await Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = offline }, cancellationToken: Lifetime);
            await Session.RefreshAsync();
        }
        catch (RpcException error)
        {
            Session.Error(error);
        }
    }

    private async Task SelectSourceAsync(string id)
    {
        if (await Session.Try(token => Daemon.Api.SelectSourceAsync(new SourceId { Id = id }, cancellationToken: token).ResponseAsync))
        {
            Art.Clear();
            await Session.RefreshAsync();
        }
    }
}
