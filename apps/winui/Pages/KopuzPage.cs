using Grpc.Core;
using Table = Kopuz.V1.Table;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Kopuz.Pages;

/// <summary>
/// A page that reads from the daemon: it loads when shown, reloads when the library or source changes,
/// keeps its rows' playing and favorite marks current, and cancels its reads when left.
/// </summary>
public class KopuzPage : Page
{
    private CancellationTokenSource? _visit;
    private CancellationTokenSource? _load;
    private readonly List<TrackSet> _sets = [];
    private readonly List<IResumableFeed> _feeds = [];
    private long _loadedFull = -1;
    private Dictionary<Table, long>? _loadedTables;
    private long _loadedPlaylists = -1;
    private string? _loadedLocale;
    private Look? _styledLook;
    private bool _styled;
    private bool _active;

    /// <summary>The Kopuz look sets page titles heavy and large, as the GPUI app does; Windows keeps Segoe's title ramp.</summary>
    private static void StyleTitles(DependencyObject root)
    {
        var kopuz = Session.Window.Look == Look.Kopuz;
        var title = (Style)Application.Current.Resources["PageTitle"];
        for (var index = 0; index < Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(root); index++)
        {
            var child = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(root, index);
            if (child is ItemsStackPanel or ItemsWrapGrid or ItemsRepeater or Controls.Shelf or Microsoft.UI.Xaml.Controls.Primitives.SelectorItem)
                continue;
            if (child is TextBlock block && ReferenceEquals(block.Style, title))
            {
                block.FontWeight = kopuz ? Microsoft.UI.Text.FontWeights.Bold : Microsoft.UI.Text.FontWeights.SemiBold;
                block.FontSize = kopuz ? 34 : 28;
            }
            StyleTitles(child);
        }
    }

    protected object? Parameter { get; private set; }

    protected bool IsActivePage => _active;

    /// <summary>The nav item this page belongs under, so the pane can mark it.</summary>
    public virtual string? Section => null;

    /// <summary>Tables whose live invalidations reload this page while it is visible.</summary>
    protected virtual IReadOnlyList<Table> WatchedTables => [];

    /// <summary>Tables that mark a cached page stale for its next visit without interrupting the user while it is shown.</summary>
    protected virtual IReadOnlyList<Table> RevisitTables => [];

    /// <summary>Pages that show playlists re-read when the playlist catalog changes.</summary>
    protected virtual bool ReloadsOnPlaylists => false;

    protected override void OnNavigatedTo(NavigationEventArgs args)
    {
        base.OnNavigatedTo(args);
        _active = true;
        if (!_styled)
        {
            _styled = true;
            Loading += (_, _) => UiText.Apply(this);
            Loaded += (_, _) =>
            {
                if (_styledLook != Session.Window.Look)
                {
                    _styledLook = Session.Window.Look;
                    StyleTitles(this);
                }
                UiText.Apply(this);
            };
        }
        var revisit = _loadedFull >= 0 && Equals(Parameter, args.Parameter);
        Parameter = args.Parameter;
        _visit?.Cancel();
        _visit?.Dispose();
        _visit = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        Session.TablesChanged += OnTablesChanged;
        Session.PlaylistsChanged += OnPlaylistsChanged;
        Session.FavoritesChanged += RefreshFavorites;
        Session.Daemon.TrackChanged += RefreshPlaying;
        Session.Daemon.PropertyChanged += OnDaemonChanged;
        var currentLibrary = !ReloadsOnLibrary || (_loadedFull == Session.FullRefreshGeneration && AreTablesCurrent());
        var currentPlaylists = !ReloadsOnPlaylists || _loadedPlaylists == Session.PlaylistsGeneration;
        if (revisit && Session.Daemon.Connected && NavigationCacheMode != NavigationCacheMode.Disabled
            && currentLibrary && currentPlaylists && _loadedLocale == WireText.ActiveLocale)
        {
            // The kept feeds' token died with the last visit; give them this visit's so they can page on.
            var resumed = CancellationTokenSource.CreateLinkedTokenSource(_visit.Token);
            _load = resumed;
            foreach (var feed in _feeds) feed.Resume(resumed.Token);
            OnResumed(resumed.Token);
            RefreshRows();
            return;
        }
        Reload();
    }

    protected override void OnNavigatedFrom(NavigationEventArgs args)
    {
        base.OnNavigatedFrom(args);
        _active = false;
        Session.TablesChanged -= OnTablesChanged;
        Session.PlaylistsChanged -= OnPlaylistsChanged;
        Session.FavoritesChanged -= RefreshFavorites;
        Session.Daemon.TrackChanged -= RefreshPlaying;
        Session.Daemon.PropertyChanged -= OnDaemonChanged;
        _visit?.Cancel();
        _visit?.Dispose();
        _visit = null;
        DropLoad();
    }

    private void OnDaemonChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs args)
    {
        if (args.PropertyName != nameof(Daemon.Connected)) return;
        if (!Session.Daemon.Connected)
        {
            DropLoad();
            _loadedFull = -1;
            _loadedTables = null;
            ShowDisconnected();
        }
        else if (ReloadsOnReconnect || ReloadsOnLibrary) Reload();
    }

    protected virtual void OnResumed(CancellationToken token)
    {
    }

    /// <summary>A page that ignores library refreshes still reloads when the daemon comes back.</summary>
    protected virtual bool ReloadsOnReconnect => false;

    private void OnTablesChanged(IReadOnlySet<Table> tables, bool all)
    {
        if (!ReloadsOnLibrary) return;
        if (all)
        {
            Reload();
            return;
        }
        var watched = WatchedTables;
        for (var i = 0; i < watched.Count; i++)
        {
            if (tables.Contains(watched[i]))
            {
                Reload();
                return;
            }
        }
    }

    private Dictionary<Table, long>? SnapshotTables()
    {
        var watched = WatchedTables;
        var revisit = RevisitTables;
        if (watched.Count == 0 && revisit.Count == 0) return null;
        var snapshot = new Dictionary<Table, long>(watched.Count + revisit.Count);
        for (var i = 0; i < watched.Count; i++)
            snapshot[watched[i]] = Session.TableGeneration(watched[i]);
        for (var i = 0; i < revisit.Count; i++)
            snapshot[revisit[i]] = Session.TableGeneration(revisit[i]);
        return snapshot;
    }

    private bool AreTablesCurrent()
    {
        var watched = WatchedTables;
        var revisit = RevisitTables;
        if (watched.Count == 0 && revisit.Count == 0) return true;
        if (_loadedTables is null) return false;
        for (var i = 0; i < watched.Count; i++)
            if (!_loadedTables.TryGetValue(watched[i], out var seen) || seen != Session.TableGeneration(watched[i]))
                return false;
        for (var i = 0; i < revisit.Count; i++)
            if (!_loadedTables.TryGetValue(revisit[i], out var seen) || seen != Session.TableGeneration(revisit[i]))
                return false;
        return true;
    }

    /// <summary>Settings and the like keep their state while scans and syncs change the library.</summary>
    protected virtual bool ReloadsOnLibrary => true;

    private void OnPlaylistsChanged()
    {
        if (ReloadsOnPlaylists) Reload();
    }

    /// <summary>Cancel and release the current load. Its feed may still be paging with its token, so this happens only
    /// when the load is replaced or the page is left, never when the first page returns.</summary>
    private void DropLoad()
    {
        _load?.Cancel();
        _load?.Dispose();
        _load = null;
    }

    internal void RefreshLanguage()
    {
        if (_active && _visit is not null && !_visit.IsCancellationRequested) Reload();
    }

    protected void Reload()
    {
        if (!_active) return;
        DropLoad();
        // What shows is being replaced; until the new load finishes, a revisit must load again rather than keep it.
        _loadedFull = -1;
        _loadedTables = null;
        if (!Session.Daemon.Connected)
        {
            ShowDisconnected();
            return;
        }
        var visit = _visit?.Token ?? Session.Lifetime;
        var load = CancellationTokenSource.CreateLinkedTokenSource(visit);
        _load = load;
        _ = RunAsync(load);
    }

    private async Task RunAsync(CancellationTokenSource load)
    {
        try
        {
            _sets.Clear();
            _feeds.Clear();
            var fullGeneration = Session.FullRefreshGeneration;
            var tableSnapshot = SnapshotTables();
            var playlists = Session.PlaylistsGeneration;
            await LoadAsync(load.Token);
            if (!load.IsCancellationRequested)
            {
                UiText.Apply(this);
                _loadedFull = fullGeneration;
                _loadedTables = tableSnapshot;
                _loadedPlaylists = playlists;
                _loadedLocale = WireText.ActiveLocale;
            }
        }
        catch (RpcException error) when (!load.IsCancellationRequested)
        {
            ShowError(error);
        }
        catch (RpcException)
        {
        }
        catch (OperationCanceledException)
        {
        }
        finally
        {
            if (load.IsCancellationRequested && ReferenceEquals(_load, load)) DropLoad();
        }
    }

    /// <summary>Reads what the page shows; a failure lands in <see cref="ShowError"/>.</summary>
    protected virtual Task LoadAsync(CancellationToken token) => Task.CompletedTask;

    protected virtual void ShowDisconnected()
    {
    }

    protected virtual void ShowError(RpcException error) => Session.Error(error);

    /// <summary>A paged feed this page keeps, resumed on a cached revisit.</summary>
    internal void Own(IResumableFeed feed) => _feeds.Add(feed);

    /// <summary>Rows in this set get their playing and favorite marks updated while the page shows.</summary>
    protected TrackSet Track(TrackSet set)
    {
        _sets.Add(set);
        return set;
    }

    private void RefreshRows()
    {
        foreach (var set in _sets) set.Refresh();
        OnRowsRefreshed();
    }

    private void RefreshPlaying()
    {
        foreach (var set in _sets) set.RefreshPlaying();
        OnRowsRefreshed();
    }

    private void RefreshFavorites()
    {
        foreach (var set in _sets) set.RefreshFavorites();
        OnRowsRefreshed();
    }

    protected virtual void OnRowsRefreshed()
    {
    }

    /// <summary>The centered message pages show for empty, failed and disconnected states.</summary>
    protected static StackPanel Message(string glyph, string title, string detail, params (string Label, Action Run, bool Accent)[] actions)
    {
        var panel = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Padding = new Thickness(24, 48, 24, 48) };
        panel.Children.Add(new FontIcon { Glyph = glyph, FontSize = 44, Margin = new Thickness(0, 0, 0, 8), Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush") });
        panel.Children.Add(new TextBlock { Text = WireText.T(title), Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"], TextAlignment = TextAlignment.Center, TextWrapping = TextWrapping.Wrap, MaxWidth = 460 });
        if (detail.Length > 0)
            panel.Children.Add(new TextBlock { Text = WireText.T(detail), TextAlignment = TextAlignment.Center, TextWrapping = TextWrapping.Wrap, MaxWidth = 460, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        if (actions.Length > 0)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 12, 0, 0) };
            foreach (var (label, run, accent) in actions)
            {
                var button = new Button { Content = WireText.T(label) };
                if (accent) button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
                button.Click += (_, _) => run();
                row.Children.Add(button);
            }
            panel.Children.Add(row);
        }
        return panel;
    }

    /// <summary>A left-aligned column as wide as the page allows, up to <paramref name="max"/>, the way Windows Settings lays out.</summary>
    protected static ScrollViewer Column(FrameworkElement body, double max = 1000)
    {
        body.HorizontalAlignment = HorizontalAlignment.Left;
        body.MaxWidth = max;
        var scroller = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = body,
        };
        void SyncWidth(double available)
        {
            if (available > 0) body.Width = Math.Min(max, available);
        }
        scroller.SizeChanged += (_, args) => SyncWidth(args.NewSize.Width);
        scroller.Loaded += (_, _) => SyncWidth(scroller.ActualWidth);
        return scroller;
    }

    protected static StackPanel Disconnected() =>
        Message("\uE8CD", "Connecting to Kopuz…", "Your music will appear as soon as the Kopuz service answers.");

    /// <summary>A centered progress indicator with context text for screen readers and sighted users.</summary>
    protected static StackPanel LoadingView(string text = "Loading…")
    {
        text = WireText.T(text);
        var ring = new ProgressRing { IsActive = true };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(ring, text);
        return new StackPanel
        {
            Spacing = 12,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Padding = new Thickness(24, 48, 24, 48),
            Children =
            {
                ring,
                new TextBlock { Text = text, Style = (Style)Application.Current.Resources["Secondary"], TextAlignment = TextAlignment.Center },
            },
        };
    }

    /// <summary>A compact footer showing incremental loading progress or an inline Retry button when a page fetch fails.</summary>
    internal static StackPanel FeedFooter(IIncrementalFeed feed)
    {
        var ring = new ProgressRing { Width = 20, Height = 20, IsActive = false, Visibility = Visibility.Collapsed };
        var errorText = new TextBlock
        {
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        var retry = new Button { Content = WireText.T("Try again"), Visibility = Visibility.Collapsed };
        retry.Click += (_, _) => _ = feed.RetryAsync();
        var host = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 10,
            HorizontalAlignment = HorizontalAlignment.Center,
            Margin = new Thickness(0, 12, 0, 20),
            Visibility = Visibility.Collapsed,
            Children = { ring, errorText, retry },
        };
        void Sync()
        {
            var loading = feed.IsLoading;
            var hasError = !loading && feed.LastError is { Length: > 0 };
            ring.IsActive = loading;
            ring.Visibility = loading ? Visibility.Visible : Visibility.Collapsed;
            errorText.Text = feed.LastError ?? "";
            errorText.Visibility = hasError ? Visibility.Visible : Visibility.Collapsed;
            retry.Visibility = hasError ? Visibility.Visible : Visibility.Collapsed;
            host.Visibility = loading || hasError ? Visibility.Visible : Visibility.Collapsed;
        }
        feed.LoadingChanged += Sync;
        Sync();
        return host;
    }
}
