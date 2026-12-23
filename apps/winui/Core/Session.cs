using Google.Protobuf;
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
    private static readonly HashSet<string> InFlightFavorites = new(StringComparer.Ordinal);
    private static HashSet<string> _confirmedFavorites = new(StringComparer.Ordinal);
    private static long _favoriteEditId;
    private static int _connectionEpoch;

    public static Daemon Daemon { get; private set; } = null!;
    public static MainWindow Window { get; private set; } = null!;
    public static CancellationToken Lifetime => Window.Lifetime;
    public static XamlRoot? XamlRoot => Window?.IsClosed == false ? Window.Content?.XamlRoot : null;
    public static bool WindowClosed => Window is null || Window.IsClosed;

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
    /// <summary>Counts plugin changes, so Settings -> Plugins updates when TABLE_PLUGINS invalidates.</summary>
    public static long PluginsGeneration { get; private set; }
    public static bool HasGenres { get; private set; } = true;
    public static IReadOnlyList<string> Genres { get; private set; } = [];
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
    public static event Action? PluginsChanged;
    public static event Action? HubChanged;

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
            if (WindowClosed) return;
            _refresh.Stop();
            _refresh.Start();
        };
        daemon.TableInvalidated += table =>
        {
            if (WindowClosed) return;
            if (table == Table.Plugins)
            {
                PluginsGeneration++;
                PluginsChanged?.Invoke();
            }
            else if (table == Table.Hub)
            {
                _ = Extras.RefreshJamAsync();
                HubChanged?.Invoke();
            }
        };
        daemon.ConfigChanged += () => _ = RefreshConfigAsync();
        daemon.NetworkChanged += network =>
        {
            Network = network;
            NetworkChanged?.Invoke();
        };
        daemon.PropertyChanged += (_, args) =>
        {
            if (args.PropertyName != nameof(Daemon.Connected)) return;
            _connectionEpoch++;
            if (daemon.Connected) return;
            _refresh?.Stop();
            _load?.Cancel();
            _playlistsLoad?.Cancel();
            _playlistsGeneration++;
            _configRevision = null;
            Source = null;
            Sources = [];
            Playlists = new();
            PlaylistsGeneration++;
            Favorites = new HashSet<string>(StringComparer.Ordinal);
            FavoritesKnown = false;
            FavoriteEdits.Clear();
            InFlightFavorites.Clear();
            _confirmedFavorites = new HashSet<string>(StringComparer.Ordinal);
            HasGenres = false;
            InvalidateRatings();
            SourceChanged?.Invoke();
            PlaylistsChanged?.Invoke();
            FavoritesChanged?.Invoke();
        };
    }

    public static void Stop()
    {
        _refresh?.Stop();
        _load?.Cancel();
        _playlistsLoad?.Cancel();
    }

    public static async Task RefreshAsync()
    {
        if (!Daemon.Connected || WindowClosed) return;
        _load?.Cancel();
        CancellationTokenSource request;
        try { request = CancellationTokenSource.CreateLinkedTokenSource(Lifetime); }
        catch (ObjectDisposedException) { return; }
        _load = request;
        var token = request.Token;
        var epoch = _connectionEpoch;
        try
        {
            var sources = await Daemon.Api.GetSourcesAsync(new GetSourcesRequest(), cancellationToken: token);
            if (token.IsCancellationRequested || epoch != _connectionEpoch) return;
            Sources = sources.Sources;
            var active = sources.Sources.FirstOrDefault(source => source.Active);
            var sourceChanged = active?.Id != Source?.Id;
            if (sourceChanged)
            {
                InvalidateRatings();
                Playlists = new();
                PlaylistsGeneration++;
                Favorites = new HashSet<string>(StringComparer.Ordinal);
                FavoritesKnown = false;
                FavoriteEdits.Clear();
                InFlightFavorites.Clear();
                _confirmedFavorites = new HashSet<string>(StringComparer.Ordinal);
                HasGenres = false;
                Art.Clear();
                PlaylistsChanged?.Invoke();
                FavoritesChanged?.Invoke();
            }
            Source = active;
            SourceChanged?.Invoke();
            // Pages read playlists and favorites as they load, so announce the library once those are in.
            await Task.WhenAll(
                RefreshFavoritesAsync(token),
                RefreshPlaylistsAsync(token),
                RefreshNetworkAsync(token),
                RefreshGenresAsync(token),
                RefreshConfigAsync(token));
            if (token.IsCancellationRequested || epoch != _connectionEpoch) return;
            if (!sourceChanged) RefreshRatingsOnLibrary();
            LibraryGeneration++;
            LibraryChanged?.Invoke();
        }
        catch (RpcException error) when (!token.IsCancellationRequested && error.StatusCode != StatusCode.Cancelled)
        {
            Error(error);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
        }
        finally
        {
            if (ReferenceEquals(_load, request)) _load = null;
            request.Dispose();
        }
    }

    // Every playlist refresh (including default-token manual calls) shares one generation and cancellation owner,
    // so a late response from an older source or refresh never overwrites a newer one.
    public static async Task RefreshPlaylistsAsync(CancellationToken token = default)
    {
        if (WindowClosed) return;
        var generation = ++_playlistsGeneration;
        _playlistsLoad?.Cancel();
        CancellationTokenSource linked;
        try
        {
            linked = token == default
                ? CancellationTokenSource.CreateLinkedTokenSource(Lifetime)
                : CancellationTokenSource.CreateLinkedTokenSource(Lifetime, token);
        }
        catch (ObjectDisposedException) { return; }
        _playlistsLoad = linked;
        try
        {
            var catalog = await Daemon.Api.GetPlaylistsAsync(new GetPlaylistsRequest(), cancellationToken: linked.Token);
            if (generation != _playlistsGeneration || linked.IsCancellationRequested) return;
            Playlists = catalog;
            PlaylistsGeneration++;
            PlaylistsChanged?.Invoke();
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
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
            _confirmedFavorites = new HashSet<string>(favorites.Refs, StringComparer.Ordinal);
            var merged = new HashSet<string>(favorites.Refs, StringComparer.Ordinal);
            // Preserve optimistic state for keys whose SetFavorite RPC is still in flight.
            foreach (var key in InFlightFavorites)
            {
                if (Favorites.Contains(key)) merged.Add(key);
                else merged.Remove(key);
            }
            Favorites = merged;
            FavoritesKnown = true;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            if (token.IsCancellationRequested) return;
            FavoritesKnown = false;
        }
        FavoritesChanged?.Invoke();
    }

    public static void ApplyConfigView(ConfigView? view)
    {
        if (view is null) return;
        if (_configRevision is { } seen && view.Revision < seen) return;
        _configRevision = view.Revision;
        ConfigView = view;
        ConfigChanged?.Invoke();
    }

    public static async Task RefreshConfigAsync(CancellationToken token = default)
    {
        if (WindowClosed || !Daemon.Connected) return;
        var epoch = _connectionEpoch;
        CancellationTokenSource? linked = null;
        try
        {
            var callToken = token == default
                ? Lifetime
                : (linked = CancellationTokenSource.CreateLinkedTokenSource(Lifetime, token)).Token;
            var view = await Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: callToken);
            if (epoch != _connectionEpoch || callToken.IsCancellationRequested) return;
            ApplyConfigView(view);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
        }
        finally
        {
            linked?.Dispose();
        }
    }

    private static async Task RefreshGenresAsync(CancellationToken token)
    {
        try
        {
            var genres = await Daemon.Api.GetGenresAsync(new GetGenresRequest(), cancellationToken: token);
            if (token.IsCancellationRequested) return;
            Genres = genres.Genres.Where(genre => genre.Length > 0).ToList();
            HasGenres = Genres.Count > 0;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            if (token.IsCancellationRequested) return;
            Genres = [];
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
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
        }
    }

    public static bool IsFavorite(string key) => Favorites.Contains(key);

    public static void ApplyLocalFavorite(string key, bool favorite)
    {
        if (favorite)
        {
            Favorites.Add(key);
            _confirmedFavorites.Add(key);
        }
        else
        {
            Favorites.Remove(key);
            _confirmedFavorites.Remove(key);
        }
        FavoritesChanged?.Invoke();
    }

    public static void SetFavorite(string key, bool favorite)
    {
        var edit = ++_favoriteEditId;
        FavoriteEdits[key] = edit;
        InFlightFavorites.Add(key);
        if (favorite) Favorites.Add(key);
        else Favorites.Remove(key);
        FavoritesChanged?.Invoke();
        _ = CommitFavoriteAsync(key, favorite, edit);
    }

    public static void SetFavorites(IEnumerable<string> keys, bool favorite)
    {
        var list = keys.Distinct(StringComparer.Ordinal).ToList();
        if (list.Count == 0) return;
        var edits = new List<(string Key, long Edit)>(list.Count);
        foreach (var key in list)
        {
            var edit = ++_favoriteEditId;
            FavoriteEdits[key] = edit;
            InFlightFavorites.Add(key);
            if (favorite) Favorites.Add(key);
            else Favorites.Remove(key);
            edits.Add((key, edit));
        }
        FavoritesChanged?.Invoke();
        _ = CommitFavoritesBatchAsync(edits, favorite);
    }

    private static async Task CommitFavoritesBatchAsync(List<(string Key, long Edit)> edits, bool favorite)
    {
        var changed = false;
        foreach (var (key, edit) in edits)
        {
            if (!FavoriteEdits.TryGetValue(key, out var current) || current != edit) continue;
            var ok = await Daemon.TrySetFavoriteAsync(key, favorite);
            if (FavoriteEdits.TryGetValue(key, out var latest) && latest == edit)
            {
                InFlightFavorites.Remove(key);
                if (ok)
                {
                    if (favorite) _confirmedFavorites.Add(key);
                    else _confirmedFavorites.Remove(key);
                }
                else
                {
                    if (_confirmedFavorites.Contains(key)) Favorites.Add(key);
                    else Favorites.Remove(key);
                    changed = true;
                }
            }
        }
        if (changed) FavoritesChanged?.Invoke();
    }

    private static async Task CommitFavoriteAsync(string key, bool favorite, long edit)
    {
        var ok = await Daemon.TrySetFavoriteAsync(key, favorite);
        if (!FavoriteEdits.TryGetValue(key, out var latest) || latest != edit) return;
        InFlightFavorites.Remove(key);
        if (ok)
        {
            if (favorite) _confirmedFavorites.Add(key);
            else _confirmedFavorites.Remove(key);
            return;
        }
        if (_confirmedFavorites.Contains(key)) Favorites.Add(key);
        else Favorites.Remove(key);
        FavoritesChanged?.Invoke();
    }

    public static void Navigate(Type page, object? parameter = null) => Window.Navigate(page, parameter);

    public static void Notify(string message, InfoBarSeverity severity = InfoBarSeverity.Informational, string? actionLabel = null, Action? action = null, bool persistent = false) =>
        Window.ShowNotice(message, severity, actionLabel, action, persistent);

    public static string DescribeError(RpcException error)
    {
        try
        {
            var entry = error.Trailers.FirstOrDefault(item =>
                item.IsBinary && item.Key.Equals("grpc-status-details-bin", StringComparison.OrdinalIgnoreCase));
            if (entry is not null)
            {
                var detail = ErrorDetail.Parser.ParseFrom(entry.ValueBytes);
                var mapped = detail.Reason switch
                {
                    ErrorReason.CredentialRejected => WireText.T("Your session expired or credentials were rejected. Sign in again in Music sources."),
                    ErrorReason.NetworkDown => WireText.T("No internet connection."),
                    ErrorReason.OfflineMode => WireText.T("Kopuz is in offline mode."),
                    ErrorReason.SettingLocked => WireText.T("That setting is managed elsewhere and can't change here."),
                    ErrorReason.IntegrationUnreachable => WireText.T("Couldn't reach the service."),
                    ErrorReason.SignInTimedOut => WireText.T("Sign-in timed out. Try again."),
                    ErrorReason.BrowserProfileSignedOut => WireText.T("That browser profile isn't signed in."),
                    ErrorReason.BrowserCookiesUnreadable => WireText.T("Couldn't read browser cookies."),
                    ErrorReason.InvalidServerUrl or ErrorReason.InvalidSmbUrl => WireText.T("Enter a valid server address."),
                    _ => null,
                };
                if (!string.IsNullOrEmpty(mapped)) return mapped;
            }
        }
        catch (InvalidProtocolBufferException)
        {
        }
        var raw = error.Status.Detail;
        if (!string.IsNullOrWhiteSpace(raw)) return raw;
        return error.StatusCode switch
        {
            StatusCode.Unavailable => WireText.T("Couldn't reach the Kopuz service."),
            StatusCode.DeadlineExceeded => WireText.T("The request timed out."),
            StatusCode.PermissionDenied => WireText.T("Permission denied."),
            StatusCode.Unauthenticated => WireText.T("Sign in required."),
            StatusCode.Unimplemented => WireText.T("Not supported by this music source."),
            _ => WireText.T("Something went wrong."),
        };
    }

    public static SettingKey KeyOf(ConfigEdit edit) => (SettingKey)(int)edit.EditCase;

    public static string DescribeLock(SettingLock? entry)
    {
        if (entry is null) return WireText.T("That setting is managed elsewhere and can't change here.");
        return entry.ByCase switch
        {
            SettingLock.ByOneofCase.EnvVar => WireText.F("Pinned by environment variable { $source }", entry.EnvVar),
            SettingLock.ByOneofCase.DropIn => WireText.F("Pinned by drop-in file { $source }", entry.DropIn),
            SettingLock.ByOneofCase.ManagedFile => WireText.F("Pinned by settings file { $source }", entry.ManagedFile),
            _ => WireText.T("That setting is managed elsewhere and can't change here."),
        };
    }

    public static void Error(RpcException error, string? actionLabel = null, Action? action = null)
    {
        if (error.StatusCode != StatusCode.Cancelled && !WindowClosed)
            Window.ShowNotice(DescribeError(error), InfoBarSeverity.Error, actionLabel, action);
    }

    /// <summary>Applies one config edit, reporting a refusal (a pinned or invalid setting) or a failure as a notice;
    /// true only when the daemon applied it. A successful RPC can still carry a refusal.</summary>
    public static async Task<bool> Edit(ConfigEdit edit)
    {
        try
        {
            var report = await Daemon.Api.EditConfigAsync(new EditConfigRequest { Edits = { edit } }, cancellationToken: Lifetime);
            if (report.View is not null) ApplyConfigView(report.View);
            var refused = report.Outcomes.FirstOrDefault(outcome => outcome.OutcomeCase != EditOutcome.OutcomeOneofCase.Applied);
            if (refused is null) return true;
            if (refused.OutcomeCase == EditOutcome.OutcomeOneofCase.Locked)
            {
                var lockedKey = KeyOf(edit);
                var lockInfo = report.View?.Locks.FirstOrDefault(l => l.Key == lockedKey) ?? ConfigView?.Locks.FirstOrDefault(l => l.Key == lockedKey);
                Notify(DescribeLock(lockInfo), InfoBarSeverity.Warning);
            }
            else
            {
                Notify(refused.Invalid?.Reason ?? WireText.T("That setting is managed elsewhere and can't change here."), InfoBarSeverity.Warning);
            }
            return false;
        }
        catch (RpcException error)
        {
            Error(error);
            return false;
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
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
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }
}
