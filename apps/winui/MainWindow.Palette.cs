using System.Text.Json;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>
/// The Ctrl+K palette: commands, places, playlists and the library in one box. A leading <c>&gt;</c>, <c>@</c>,
/// <c>#</c> or <c>:</c> narrows it to commands, artists, albums or playlists, as in the GPUI app.
/// </summary>
public sealed partial class MainWindow
{
    private const int RecentLimit = 6;
    private static string PalettePath => Path.Combine(SettingsDirectory, "palette.json");

    private CommandPalette? _palette;
    private PaletteRecents? _recents;

    private sealed record PaletteRecents(List<string>? Commands, List<string>? Searches);

    /// <summary>What the daemon found for one query, each part empty when it was not asked or failed.</summary>
    private sealed record Found(List<string> Suggestions, List<TrackInfo> Tracks, List<Tile> Albums, List<Tile> Artists);

    private enum PaletteMode { Everything, Commands, Artists, Albums, Playlists }

    internal void TogglePalette()
    {
        if (MiniPlayer.Visibility == Visibility.Visible || _firstRun is not null || Dialogs.IsOpen) return;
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
                var known = commands.Concat(places).Where(item => item.Id is not null).GroupBy(item => item.Id!).ToDictionary(g => g.Key, g => g.First());
                var recents = Recents();
                sections.Add(new("Recent", recents.Commands!.Select(id => known.GetValueOrDefault(id)).OfType<PaletteItem>().ToList()));
                sections.Add(new("Recent searches", recents.Searches!.Select(text =>
                    new PaletteItem(text, "\uE81C", () => { }) { Fill = text }).ToList()));
                sections.Add(new("Go to", places));
                sections.Add(new("Commands", commands));
                break;
            default:
                sections.Add(new("Commands", Ranked(commands, query, 4)));
                if (found is not null)
                {
                    sections.Add(new("Suggestions", found.Suggestions
                        .Where(text => !string.Equals(text, query, StringComparison.CurrentCultureIgnoreCase))
                        .Select(text => new PaletteItem(text, "\uE721", () => { }) { Fill = text }).ToList()));
                    sections.Add(new("Songs", found.Tracks.Select(SongItem).ToList()));
                    sections.Add(new("Albums", found.Albums.Select(tile => FromTile(tile)).ToList()));
                    sections.Add(new("Artists", found.Artists.Select(tile => FromTile(tile)).ToList()));
                }
                sections.Add(new("Playlists", Ranked(PalettePlaylists(), query, 4)));
                sections.Add(new("Go to", Ranked(places, query, 4)));
                sections.Add(new("Search", [new PaletteItem(WireText.F("Search for “{ $query }”", query), "\uE721", () =>
                {
                    RememberSearch(query);
                    Navigate(typeof(SearchPage), query);
                })
                {
                    Id = "search-fallback",
                    Subtitle = WireText.T("All results"),
                    Hint = Shortcuts.Text("search"),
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
            yield return new("Next song", "\uE893", daemon.Next) { Id = "next", Hint = Shortcuts.Text("next") };
            yield return new("Previous song", "\uE892", daemon.Previous) { Id = "previous", Hint = Shortcuts.Text("previous") };
            yield return new("Skip ahead 10 seconds", "\uED3C", () => daemon.Seek(daemon.PositionMs + 10_000)) { Id = "seek-forward", Hint = Shortcuts.Text("forward") };
            yield return new("Skip back 10 seconds", "\uED3B", () => daemon.Seek(daemon.PositionMs > 10_000 ? daemon.PositionMs - 10_000 : 0)) { Id = "seek-back", Hint = Shortcuts.Text("back10") };
        }
        if (daemon.Connected)
        {
            var muted = daemon.State?.Muted == true;
            yield return new(muted ? "Unmute" : "Mute", muted ? "\uE767" : "\uE74F", () => daemon.SetMuted(!muted)) { Id = "mute", Hint = Shortcuts.Text("mute") };
            yield return new("Open a shared link…", "\uE71B", () => _ = Extras.AskListenLinkAsync()) { Id = "listen-link" };
            var shuffle = daemon.State?.Queue?.Shuffle == true;
            yield return new(shuffle ? "Turn shuffle off" : "Turn shuffle on", "\uE8B1",
                () => daemon.SetMode(new SetMode { Shuffle = !shuffle })) { Id = "shuffle", Hint = Shortcuts.Text("shuffle") };
            var loop = daemon.State?.Queue?.Loop ?? LoopMode.None;
            var (label, next) = loop switch
            {
                LoopMode.Queue => ("Repeat one", LoopMode.Track),
                LoopMode.Track => ("Turn repeat off", LoopMode.None),
                _ => ("Repeat all", LoopMode.Queue),
            };
            yield return new(label, loop == LoopMode.Queue ? "\uE8ED" : "\uE8EE", () => daemon.SetMode(new SetMode { Loop = next })) { Id = "repeat", Hint = Shortcuts.Text("repeat") };
        }
        if (daemon.Connected && daemon.Track is { } track)
        {
            if (Session.FavoritesKnown)
            {
                var favorite = Session.IsFavorite(track.Key);
                yield return new(favorite ? "Remove from favorites" : "Add to favorites", favorite ? "\uEB52" : "\uEB51",
                    () => Session.SetFavorite(track.Key, !favorite)) { Id = "favorite", Subtitle = track.Title, Hint = Shortcuts.Text("like") };
            }
            yield return new("Open now playing", "\uE740", () => ShowNowPlaying(true)) { Id = "now-playing", Hint = Shortcuts.Text("now-playing") };
        }
        yield return new(_pane == SidePane.Queue ? "Hide queue" : "Show queue", "\uE90B",
            () => SetPane(_pane == SidePane.Queue ? SidePane.None : SidePane.Queue)) { Id = "queue", Hint = Shortcuts.Text("queue") };
        yield return new(_pane == SidePane.Lyrics ? "Hide lyrics" : "Show lyrics", "\uE8BD",
            () => SetPane(_pane == SidePane.Lyrics ? SidePane.None : SidePane.Lyrics)) { Id = "lyrics", Hint = Shortcuts.Text("lyrics") };
        yield return new("Mini player", "\uE944", EnterMiniPlayer) { Id = "mini", Hint = Shortcuts.Text("mini") };
        if (ContentFrame.CanGoBack) yield return new("Go back", "\uE72B", GoBack) { Id = "back", Hint = Shortcuts.Text("back") };
        if (ContentFrame.CanGoForward) yield return new("Go forward", "\uE72A", GoForward) { Id = "forward", Hint = Shortcuts.Text("go-forward") };
        if (Session.CanEditPlaylists) yield return new("New playlist", "\uE710", () => _ = NewPlaylistAsync()) { Id = "new-playlist" };
        var capabilities = Session.Capabilities;
        if (daemon.Connected && (capabilities.ScanFolders || capabilities.Sync))
            yield return new(capabilities.ScanFolders ? "Scan music folders" : "Sync library", "\uE72C",
                () => _ = Actions.RefreshLibraryAsync()) { Id = "refresh" };
        if (daemon.Connected)
        {
            var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
            yield return new(offline ? "Leave offline mode" : "Go offline", "\uE871",
                () => _ = SetOfflineAsync(!offline)) { Id = "offline" };
        }
        foreach (var source in Session.Sources.Where(source => !source.Active))
            yield return new(WireText.F("Switch to { $source }", source.Name), "\uE8AB", () => _ = SelectSourceAsync(source.Id))
            {
                Id = $"source:{source.Id}", Subtitle = WireText.T("Source"),
            };
        yield return _look == Look.Kopuz
            ? new("Use the Windows layout", "\uE771", () => Look = Look.Windows) { Id = "look" }
            : new("Use the Kopuz layout", "\uE771", () => Look = Look.Kopuz) { Id = "look" };
        if (_look == Look.Windows)
        {
            if (_theme != ElementTheme.Light) yield return new("Use light theme", "\uE706", () => Theme = ElementTheme.Light) { Id = "theme-light" };
            if (_theme != ElementTheme.Dark) yield return new("Use dark theme", "\uE708", () => Theme = ElementTheme.Dark) { Id = "theme-dark" };
            if (_theme != ElementTheme.Default) yield return new("Follow the Windows theme", "\uE7F4", () => Theme = ElementTheme.Default) { Id = "theme-system" };
        }
        yield return new("Debug overlay", "\uEBE8", ToggleDebugOverlay) { Id = "debug", Hint = Shortcuts.Text("debug") };
        yield return new("Search the library", "\uE721", FocusSearch) { Id = "search", Hint = Shortcuts.Text("search") };
        var recents = Recents();
        if (recents.Commands!.Count > 0 || recents.Searches!.Count > 0)
            yield return new("Clear recent history", "\uE74D", ClearRecents) { Id = "clear-recents" };
    }

    private IEnumerable<PaletteItem> PalettePlaces()
    {
        (string Tag, string Label, string Glyph, bool Shown, string? Hint)[] places =
        [
            ("Home", "Home", "\uE80F", true, null),
            ("Discover", "Discover", "\uE734", Session.Capabilities.Discover, null),
            ("Radio", "Radio", "\uEC05", true, null),
            ("Songs", "Songs", "\uEC4F", true, null),
            ("Albums", "Albums", "\uE93C", true, null),
            ("Artists", "Artists", "\uE77B", true, null),
            ("Genres", "Genres", "\uE8EC", Session.HasGenres, null),
            ("Favorites", "Favorites", "\uEB51", true, null),
            ("Playlists", "Playlists", "\uE90B", true, null),
            ("Downloader", "Downloads", "\uE896", true, null),
            ("Activity", "Activity", "\uE9D9", true, null),
            ("Hub", "Hub", "\uE774", true, null),
            ("Sources", "Music sources", "\uE8F1", true, null),
            ("Settings", "Settings", "\uE713", true, Shortcuts.Text("settings")),
        ];
        return places.Where(place => place.Shown)
            .Select(place => new PaletteItem(WireText.T(place.Label), place.Glyph, () => NavigateTo(place.Tag)) { Id = $"go:{place.Tag}", Hint = place.Hint });
    }

    private IEnumerable<PaletteItem> PalettePlaylists() => Session.Playlists.Playlists.Select(playlist =>
        FromTile(Tiles.Playlist(playlist)) with { Glyph = "\uE90B" });

    private PaletteItem? CurrentTrackItem() => Daemon.Connected && Daemon.Track is { } track
        ? new PaletteItem(track.Title, "\uE8D6", () => ShowNowPlaying(true))
        {
            Subtitle = Format.Join(WireText.T(Daemon.Playing ? "Playing" : "Paused"), track.Artist), ArtKey = Art.For(track),
        }
        : null;

    private PaletteItem SongItem(TrackInfo track) => new(track.Title, "\uE8D6", () => Daemon.Play(Session.Capabilities.SearchRadio
        ? new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }
        : new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } }))
    {
        Subtitle = Format.Join(WireText.T("Song"), track.Artist), ArtKey = Art.For(track),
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

    /// <summary>How well <paramref name="query"/> matches: a word start beats a substring beats word initials beats tight letters; -1 for no match.</summary>
    private static int Score(string text, string query)
    {
        if (query.Length == 0) return 0;
        var at = text.IndexOf(query, StringComparison.CurrentCultureIgnoreCase);
        if (at >= 0)
        {
            var wordStart = at == 0 || !char.IsLetterOrDigit(text[at - 1]);
            return (wordStart ? 1000 : 600) - at - (text.Length - query.Length);
        }
        // Match word initials (e.g. "np" -> "Now playing").
        var initials = new List<char>();
        for (var i = 0; i < text.Length; i++)
            if (char.IsLetterOrDigit(text[i]) && (i == 0 || !char.IsLetterOrDigit(text[i - 1])))
                initials.Add(char.ToLowerInvariant(text[i]));
        if (initials.Count >= query.Length)
        {
            var initialString = new string(initials.ToArray());
            if (initialString.Contains(query.ToLowerInvariant(), StringComparison.Ordinal)) return 450;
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
            var parsed = JsonSerializer.Deserialize<PaletteRecents>(File.ReadAllText(PalettePath));
            if (parsed is not null)
                _recents = new PaletteRecents(parsed.Commands ?? [], parsed.Searches ?? []);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
        }
        return _recents ??= new PaletteRecents([], []);
    }

    internal void RememberSearch(string query)
    {
        var trimmed = query.Trim();
        if (trimmed.Length == 0) return;
        var recents = Recents();
        PushRecent(recents.Searches!, trimmed);
        SaveRecents(recents);
    }

    private void ClearRecents()
    {
        var recents = Recents();
        var prevCommands = recents.Commands!.ToList();
        var prevSearches = recents.Searches!.ToList();
        recents.Commands!.Clear();
        recents.Searches!.Clear();
        if (SaveRecents(recents))
        {
            Session.Notify("Cleared recent history");
        }
        else
        {
            recents.Commands.AddRange(prevCommands);
            recents.Searches.AddRange(prevSearches);
            Session.Notify("Something went wrong", InfoBarSeverity.Error, "Try again", ClearRecents);
        }
    }

    private void Remember(PaletteItem item, string typed)
    {
        if (item.Id == "clear-recents") return;
        var recents = Recents();
        var (mode, query) = ParsePalette(typed);
        if (item.Id is { } id && id != "search-fallback") PushRecent(recents.Commands!, id);
        else if (mode == PaletteMode.Everything && query.Length > 0) PushRecent(recents.Searches!, query);
        SaveRecents(recents);
    }

    private static void PushRecent(List<string> list, string value)
    {
        list.RemoveAll(existing => string.Equals(existing, value, StringComparison.CurrentCultureIgnoreCase));
        list.Insert(0, value);
        if (list.Count > RecentLimit) list.RemoveRange(RecentLimit, list.Count - RecentLimit);
    }

    private static bool SaveRecents(PaletteRecents recents)
    {
        try
        {
            Directory.CreateDirectory(SettingsDirectory);
            var tmp = PalettePath + ".tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(recents));
            File.Move(tmp, PalettePath, overwrite: true);
            return true;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return false;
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
