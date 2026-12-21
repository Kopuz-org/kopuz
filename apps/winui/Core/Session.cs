using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>What every page can reach: the daemon, the active source, favorites, playlists, navigation and notices.</summary>
internal static partial class Session
{
    private static DispatcherQueueTimer? _refresh;
    private static CancellationTokenSource? _load;
    private static CancellationTokenSource? _playlistsLoad;
    private static int _playlistsGeneration;
    private static readonly Dictionary<string, long> FavoriteEdits = new(StringComparer.Ordinal);
    private static HashSet<string> _confirmedFavorites = new(StringComparer.Ordinal);
    private static long _favoriteEditId;

    public static Daemon Daemon { get; private set; } = null!;
    public static MainWindow Window { get; private set; } = null!;
    public static CancellationToken Lifetime => Window.Lifetime;
    public static XamlRoot XamlRoot => Window.Content.XamlRoot;

    public static SourceInfo? Source { get; private set; }
    public static SourceCapabilities Capabilities => Source?.Capabilities ?? new SourceCapabilities();
    public static IReadOnlyList<SourceInfo> Sources { get; private set; } = [];
    public static HashSet<string> Favorites { get; private set; } = new(StringComparer.Ordinal);
    public static bool FavoritesKnown { get; private set; }
    public static PlaylistCatalog Playlists { get; private set; } = new();
    public static NetworkStatus? Network { get; private set; }
    /// <summary>Counts library changes, so a cached page knows whether what it shows is still current.</summary>
    public static long LibraryGeneration { get; private set; }
    /// <summary>Counts playlist catalog changes, so cached playlist pages reload only when playlists changed.</summary>
    public static long PlaylistsGeneration { get; private set; }
    public static bool HasGenres { get; private set; } = true;
    public static ConfigView? ConfigView { get; private set; }
    /// <summary>The newest config revision seen from this daemon; a restarted daemon counts from zero again.</summary>
    private static ulong? _configRevision;
    public static Config? Config => ConfigView?.Config;
    public static event Action? ConfigChanged;

    public static bool CanEditPlaylists => Daemon.Connected &&
        Capabilities.Playlists is PlaylistCapability.AddRemove or PlaylistCapability.Reorder;

    /// <summary>The library or source changed: pages re-read what they show.</summary>
    public static event Action? LibraryChanged;
    public static event Action? SourceChanged;
    public static event Action? FavoritesChanged;
    public static event Action? PlaylistsChanged;
    public static event Action? NetworkChanged;

    public static void Start(MainWindow window, Daemon daemon)
    {
        Window = window;
        Daemon = daemon;
        _refresh = window.DispatcherQueue.CreateTimer();
        _refresh.Interval = TimeSpan.FromMilliseconds(200);
        _refresh.IsRepeating = false;
        _refresh.Tick += (_, _) => _ = RefreshAsync();
        daemon.CatalogChanged += () =>
        {
            _refresh.Stop();
            _refresh.Start();
        };
        daemon.ConfigChanged += () => _ = RefreshConfigAsync();
        daemon.NetworkChanged += network =>
        {
            Network = network;
            NetworkChanged?.Invoke();
        };
        daemon.PropertyChanged += (_, args) =>
        {
            if (args.PropertyName != nameof(Daemon.Connected) || daemon.Connected) return;
            _load?.Cancel();
            _playlistsLoad?.Cancel();
            _playlistsGeneration++;
            _configRevision = null;
            Source = null;
            Sources = [];
            Playlists = new();
            PlaylistsGeneration++;
            FavoritesKnown = false;
            FavoriteEdits.Clear();
            _confirmedFavorites = new HashSet<string>(StringComparer.Ordinal);
            InvalidateRatings();
            SourceChanged?.Invoke();
            PlaylistsChanged?.Invoke();
        };
    }

    public static async Task RefreshAsync()
    {
        if (!Daemon.Connected) return;
        _load?.Cancel();
        using var request = CancellationTokenSource.CreateLinkedTokenSource(Lifetime);
        _load = request;
        var token = request.Token;
        try
        {
            var sources = await Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: token);
            if (token.IsCancellationRequested) return;
            Sources = sources.Sources;
            var active = sources.Sources.FirstOrDefault(source => source.Active);
            var sourceChanged = active?.Id != Source?.Id;
            if (sourceChanged)
            {
                InvalidateRatings();
                Playlists = new();
                PlaylistsGeneration++;
                PlaylistsChanged?.Invoke();
            }
            Source = active;
            SourceChanged?.Invoke();
            // Pages read playlists and favorites as they load, so announce the library once those are in.
            await Task.WhenAll(RefreshFavoritesAsync(token), RefreshPlaylistsAsync(token), RefreshNetworkAsync(token), RefreshGenresAsync(token), RefreshConfigAsync());
            if (token.IsCancellationRequested) return;
            if (!sourceChanged) RefreshRatingsOnLibrary();
            LibraryGeneration++;
            LibraryChanged?.Invoke();
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            Error(error);
        }
        catch (RpcException)
        {
        }
        finally
        {
            if (ReferenceEquals(_load, request)) _load = null;
        }
    }

    // Every playlist refresh (including default-token manual calls) shares one generation and cancellation owner,
    // so a late response from an older source or refresh never overwrites a newer one.
    public static async Task RefreshPlaylistsAsync(CancellationToken token = default)
    {
        var generation = ++_playlistsGeneration;
        _playlistsLoad?.Cancel();
        var linked = token == default
            ? CancellationTokenSource.CreateLinkedTokenSource(Lifetime)
            : CancellationTokenSource.CreateLinkedTokenSource(Lifetime, token);
        _playlistsLoad = linked;
        try
        {
            var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: linked.Token);
            if (generation != _playlistsGeneration || linked.IsCancellationRequested) return;
            Playlists = catalog;
            PlaylistsGeneration++;
            PlaylistsChanged?.Invoke();
        }
        catch (RpcException)
        {
        }
        catch (OperationCanceledException)
        {
        }
        finally
        {
            if (ReferenceEquals(_playlistsLoad, linked)) _playlistsLoad = null;
            linked.Dispose();
        }
    }

    private static async Task RefreshFavoritesAsync(CancellationToken token)
    {
        try
        {
            var favorites = await Daemon.Api.GetFavoritesAsync(new GetFavoritesRequest(), cancellationToken: token);
            if (token.IsCancellationRequested) return;
            FavoriteEdits.Clear();
            _confirmedFavorites = new HashSet<string>(favorites.Refs, StringComparer.Ordinal);
            Favorites = new HashSet<string>(favorites.Refs, StringComparer.Ordinal);
            FavoritesKnown = true;
        }
        catch (RpcException)
        {
            if (token.IsCancellationRequested) return;
            FavoritesKnown = false;
        }
        FavoritesChanged?.Invoke();
    }

    public static async Task RefreshConfigAsync()
    {
        try
        {
            var view = await Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: Lifetime);
            // The config event and a catalog refresh can both be asking; keep whichever answer is newest.
            if (_configRevision is { } seen && view.Revision < seen) return;
            _configRevision = view.Revision;
            ConfigView = view;
            ConfigChanged?.Invoke();
        }
        catch (RpcException)
        {
        }
    }

    private static async Task RefreshGenresAsync(CancellationToken token)
    {
        try
        {
            var genres = await Daemon.Api.GetGenresAsync(new GetGenresRequest(), cancellationToken: token);
            if (token.IsCancellationRequested) return;
            HasGenres = genres.Genres.Any(genre => genre.Length > 0);
        }
        catch (RpcException)
        {
            if (token.IsCancellationRequested) return;
            HasGenres = false;
        }
        SourceChanged?.Invoke();
    }

    private static async Task RefreshNetworkAsync(CancellationToken token)
    {
        try
        {
            var network = await Daemon.Api.GetNetworkStatusAsync(new GetNetworkStatusRequest(), cancellationToken: token);
            if (token.IsCancellationRequested) return;
            Network = network;
            NetworkChanged?.Invoke();
        }
        catch (RpcException)
        {
        }
    }

    public static bool IsFavorite(string key) => Favorites.Contains(key);

    public static void SetFavorite(string key, bool favorite)
    {
        var edit = ++_favoriteEditId;
        FavoriteEdits[key] = edit;
        if (favorite) Favorites.Add(key);
        else Favorites.Remove(key);
        FavoritesChanged?.Invoke();
        _ = CommitFavoriteAsync(key, favorite, edit);
    }

    private static async Task CommitFavoriteAsync(string key, bool favorite, long edit)
    {
        if (await Daemon.TrySetFavoriteAsync(key, favorite))
        {
            if (FavoriteEdits.TryGetValue(key, out var current) && current == edit)
            {
                if (favorite) _confirmedFavorites.Add(key);
                else _confirmedFavorites.Remove(key);
            }
            return;
        }
        // A newer edit or a fresh server snapshot superseded this optimistic change.
        if (!FavoriteEdits.TryGetValue(key, out var latest) || latest != edit) return;
        if (_confirmedFavorites.Contains(key)) Favorites.Add(key);
        else Favorites.Remove(key);
        FavoritesChanged?.Invoke();
    }

    public static void Navigate(Type page, object? parameter = null) => Window.Navigate(page, parameter);

    public static void Notify(string message, InfoBarSeverity severity = InfoBarSeverity.Informational) =>
        Window.ShowNotice(message, severity);

    public static void Error(RpcException error, string? actionLabel = null, Action? action = null)
    {
        if (error.StatusCode != StatusCode.Cancelled)
            Window.ShowNotice(error.Status.Detail, InfoBarSeverity.Error, actionLabel, action);
    }

    /// <summary>Applies one config edit, reporting a refusal (a pinned or invalid setting) or a failure as a notice;
    /// true only when the daemon applied it. A successful RPC can still carry a refusal.</summary>
    public static async Task<bool> Edit(ConfigEdit edit)
    {
        try
        {
            var report = await Daemon.Api.EditConfigAsync(new EditConfigRequest { Edits = { edit } }, cancellationToken: Lifetime);
            var refused = report.Outcomes.FirstOrDefault(outcome => outcome.OutcomeCase != EditOutcome.OutcomeOneofCase.Applied);
            if (refused is null) return true;
            Notify(refused.Invalid?.Reason ?? "That setting is managed elsewhere and can't change here.", InfoBarSeverity.Warning);
            return false;
        }
        catch (RpcException error)
        {
            Error(error);
            return false;
        }
    }

    /// <summary>Runs a daemon call, reporting its failure as a notice; false when it failed.</summary>
    public static async Task<bool> Try(Func<CancellationToken, Task> call)
    {
        try
        {
            await call(Lifetime);
            return true;
        }
        catch (RpcException error)
        {
            Error(error);
            return false;
        }
    }
}
