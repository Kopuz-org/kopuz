using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>Every song, or every favorite: a sortable, filterable, multi-select list that pages in as it scrolls.</summary>
public sealed partial class SongsPage : KopuzPage
{
    private const uint PageSize = 60;

    private sealed class ViewState
    {
        public string Search = "";
        public TrackSort Sort = TrackSort.Unspecified;
        public bool DurationSort;
        public bool Reverse;
        public bool DownloadedOnly;
        public string? Genre;
        public double ScrollOffset;
    }

    private static readonly Dictionary<string, ViewState> _states = new();
    private readonly DispatcherQueueTimer _filter;
    private string _modeKey = "Songs";
    private bool _stateInitialized;
    private bool _restoringState;
    private bool _filterPending;
    private TrackSort _sort = TrackSort.Unspecified;
    private bool _durationSort;
    private bool _reverse;
    private bool _downloadedOnly;
    private string? _genre;
    private TrackSet? _set;
    private Feed<TrackItem>? _feed;

    public SongsPage()
    {
        InitializeComponent();
        TrackDrag.Enable(List);
        FeedScroll.Attach(List);
        _filter = DispatcherQueue.CreateTimer();
        _filter.Interval = TimeSpan.FromMilliseconds(250);
        _filter.IsRepeating = false;
        _filter.Tick += (_, _) => Reload();
        Header.SortRequested += OnHeaderSort;
        BuildSortMenu();
    }

    private bool Favorites => Parameter as string == "Favorites";

    public override string? Section => Favorites ? "Favorites" : "Songs";

    protected override IReadOnlyList<Table> WatchedTables => Favorites ? [Table.Tracks, Table.Favorites] : [Table.Tracks];

    private ViewState StateFor(string key) =>
        _states.TryGetValue(key, out var existing) ? existing : _states[key] = new ViewState();

    private void SaveCurrentState()
    {
        var state = StateFor(_modeKey);
        state.Search = FilterBox.Text;
        state.Sort = _sort;
        state.DurationSort = _durationSort;
        state.Reverse = _reverse;
        state.DownloadedOnly = _downloadedOnly;
        state.Genre = _genre;
        if (FeedScroll.FindScrollViewer(List) is { } scroller) state.ScrollOffset = scroller.VerticalOffset;
    }

    protected override void OnNavigatedTo(NavigationEventArgs args)
    {
        var nextKey = args.Parameter as string == "Favorites" ? "Favorites" : "Songs";
        if (!_stateInitialized || nextKey != _modeKey)
        {
            if (_stateInitialized)
            {
                SaveCurrentState();
                List.ItemsSource = null;
            }
            _modeKey = nextKey;
            _stateInitialized = true;
            var saved = StateFor(_modeKey);
            _restoringState = true;
            FilterBox.Text = saved.Search;
            _sort = saved.Sort;
            _durationSort = saved.DurationSort;
            _reverse = saved.Reverse;
            _downloadedOnly = saved.DownloadedOnly;
            _genre = saved.Genre;
            DownloadedFilterButton.IsChecked = _downloadedOnly;
            _restoringState = false;
        }
        base.OnNavigatedTo(args);
        _filterPending = false;
    }

    protected override void OnResumed(CancellationToken token)
    {
        if (_filterPending)
        {
            _filterPending = false;
            Reload();
        }
    }

    protected override void OnNavigatedFrom(NavigationEventArgs args)
    {
        if (_filter.IsRunning)
        {
            _filter.Stop();
            _filterPending = true;
        }
        SaveCurrentState();
        base.OnNavigatedFrom(args);
    }

    private TrackFilter Filter()
    {
        var filter = new TrackFilter { Reverse = _reverse };
        if (_durationSort)
        {
            filter.Sort = TrackSort.Fields;
            filter.SortFields.Add(new SortCriterion { Field = TrackSortField.Duration, Descending = _reverse });
            filter.Reverse = false;
        }
        else
        {
            filter.Sort = _sort;
        }
        if (Favorites) filter.Favorite = true;
        if (_downloadedOnly) filter.Downloaded = true;
        if (_genre is { Length: > 0 }) filter.Genre = _genre;
        var search = FilterBox.Text.Trim();
        if (search.Length > 0) filter.Search = search;
        return filter;
    }

    private bool HasActiveFilters => FilterBox.Text.Trim().Length > 0 || _downloadedOnly || _genre is { Length: > 0 };

    protected override void ShowDisconnected()
    {
        List.Footer = null;
        List.ItemsSource = null;
        CountText.Text = "";
        State.Content = Disconnected();
    }

    protected override Task LoadAsync(CancellationToken token)
    {
        TitleText.Text = WireText.T(Favorites ? "Favorites" : "Songs");
        FilterBox.PlaceholderText = WireText.T(Favorites ? "Filter favorites" : "Filter songs");
        var capabilities = Session.Capabilities;
        RefreshButton.Visibility = !Favorites && (capabilities.ScanFolders || capabilities.Sync) ? Visibility.Visible : Visibility.Collapsed;
        PlaylistSelectionButton.Visibility = Session.CanEditPlaylists ? Visibility.Visible : Visibility.Collapsed;
        if (!capabilities.Downloads && _downloadedOnly) _downloadedOnly = false;
        DownloadedFilterButton.Visibility = capabilities.Downloads ? Visibility.Visible : Visibility.Collapsed;
        DownloadedFilterButton.IsChecked = _downloadedOnly;
        GenreFilterButton.Visibility = Session.Genres.Count > 0 || _genre is not null ? Visibility.Visible : Visibility.Collapsed;
        GenreFilterLabel.Text = _genre is { Length: > 0 } ? _genre : WireText.T("Genre");
        UpdateSortLabel();

        var filter = Filter();
        Feed<TrackItem>? feed = null;
        TrackSet? set = null;
        feed = new Feed<TrackItem>(async (offset, cancel) =>
        {
            var page = await Session.Daemon.Api.GetTracksAsync(new TracksRequest
            {
                Filter = filter, Page = new Page { Offset = offset, Limit = PageSize },
            }, cancellationToken: cancel);
            feed!.Total = page.Total;
            var items = page.Items.Select((track, index) => new TrackItem(track, set!, (int)offset + index)).ToList();
            return (items, offset + (uint)items.Count < page.Total);
        }, token);
        _feed = feed;
        Own(feed);
        set = Track(new TrackSet(TrackColumns.Library, () => new QueueContext { Filter = filter }, feed));
        _set = set;
        var attached = false;
        if (List.ItemsSource is null)
        {
            State.Content = LoadingView(Favorites ? "Loading favorites…" : "Loading songs…");
            List.Footer = FeedFooter(feed);
            List.ItemsSource = feed;
            attached = true;
        }
        feed.PageLoaded += () =>
        {
            if (!attached)
            {
                attached = true;
                List.Footer = FeedFooter(feed);
                List.ItemsSource = feed;
            }
            CountText.Text = feed.Total is { } total ? Format.Count(total, "song") : "";
            State.Content = feed.Count > 0 ? null : Empty();
            PlayAllButton.IsEnabled = ShuffleAllButton.IsEnabled = SortButton.IsEnabled = feed.Count > 0;
            UpdateJumpButton();
        };
        feed.Failed += error =>
        {
            if (feed.Count == 0)
            {
                if (!attached)
                {
                    attached = true;
                    List.Footer = null;
                    List.ItemsSource = null;
                }
                State.Content = Message("\uE783", "Couldn't load your songs", Session.DescribeError(error), ("Try again", Reload, false));
            }
            else
            {
                Session.Error(error, "Try again", () => _ = feed.RetryAsync());
            }
        };
        return feed.LoadNextAsync();
    }

    protected override void OnRowsRefreshed() => UpdateJumpButton();

    private void UpdateJumpButton()
    {
        var key = Session.Daemon.Track?.Key;
        var found = key is not null && _feed?.Any(item => item.Key == key) == true;
        JumpPlayingButton.Visibility = found ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnJumpPlaying(object sender, RoutedEventArgs args)
    {
        var key = Session.Daemon.Track?.Key;
        if (key is null || _feed is null) return;
        var item = _feed.FirstOrDefault(row => row.Key == key);
        if (item is not null) List.ScrollIntoView(item, ScrollIntoViewAlignment.Leading);
    }

    private UIElement Empty()
    {
        if (HasActiveFilters)
            return Message("\uE721", "No matches",
                FilterBox.Text.Trim().Length > 0
                    ? WireText.F("No results found for \"{ $query }\"", FilterBox.Text.Trim())
                    : WireText.T("No songs match the active filters."),
                ("Clear filters", ClearFilters, false));
        if (Favorites)
            return Message("\uEB51", "No favorites yet", "Select the heart on any song to keep it here.");
        return Message("\uEC4F", "Your library is empty", "Add a music folder or connect a service to see your songs here.",
            ("Add a music folder", () => _ = Actions.AddMusicFolderAsync(), true), ("Music sources", () => Session.Navigate(typeof(SourcesPage)), false));
    }

    private void ClearFilters()
    {
        _filterPending = false;
        _filter.Stop();
        _restoringState = true;
        FilterBox.Text = "";
        _downloadedOnly = false;
        _genre = null;
        DownloadedFilterButton.IsChecked = false;
        _restoringState = false;
        Reload();
    }

    private void OnFilterChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (_restoringState) return;
        _filter.Stop();
        _filter.Start();
    }

    private void OnDownloadedFilter(object sender, RoutedEventArgs args)
    {
        _downloadedOnly = DownloadedFilterButton.IsChecked == true;
        Reload();
    }

    private void OnGenreMenuOpening(object? sender, object args)
    {
        GenreMenu.Items.Clear();
        var all = new RadioMenuFlyoutItem { Text = WireText.T("All genres"), GroupName = "genre", IsChecked = _genre is null };
        all.Click += (_, _) =>
        {
            if (_genre is null) return;
            _genre = null;
            Reload();
        };
        GenreMenu.Items.Add(all);
        foreach (var genre in Session.Genres.OrderBy(g => g, StringComparer.CurrentCultureIgnoreCase))
        {
            var pick = genre;
            var item = new RadioMenuFlyoutItem { Text = pick, GroupName = "genre", IsChecked = _genre == pick };
            item.Click += (_, _) =>
            {
                if (_genre == pick) return;
                _genre = pick;
                Reload();
            };
            GenreMenu.Items.Add(item);
        }
    }

    // ---- Sorting ----

    private static readonly (string Label, TrackSort Sort, bool Reverse)[] Orders =
    [
        ("Default", TrackSort.Unspecified, false),
        ("Title", TrackSort.Title, false),
        ("Artist", TrackSort.Artist, false),
        ("Album", TrackSort.Album, false),
        ("Recently added", TrackSort.DateAdded, true),
        ("Most played", TrackSort.PlayCount, true),
    ];

    private void BuildSortMenu()
    {
        foreach (var (label, sort, reverse) in Orders)
        {
            var item = new RadioMenuFlyoutItem { Text = WireText.T(label), GroupName = "sort", Tag = sort };
            item.Click += (_, _) => SetSort(sort, reverse, duration: false);
            SortMenu.Items.Add(item);
        }
        var dur = new RadioMenuFlyoutItem { Text = WireText.T("Duration"), GroupName = "sort", Tag = "Duration" };
        dur.Click += (_, _) => SetSort(TrackSort.Fields, reverse: false, duration: true);
        SortMenu.Items.Add(dur);
    }

    private void SetSort(TrackSort sort, bool reverse, bool duration)
    {
        if (_sort == sort && _reverse == reverse && _durationSort == duration) return;
        _sort = sort;
        _reverse = reverse;
        _durationSort = duration;
        Reload();
    }

    private void OnHeaderSort(string field)
    {
        if (field == "Duration")
        {
            SetSort(TrackSort.Fields, _durationSort && !_reverse, duration: true);
            return;
        }
        var sort = field switch
        {
            "Artist" => TrackSort.Artist,
            "Album" => TrackSort.Album,
            _ => TrackSort.Title,
        };
        SetSort(sort, !_durationSort && _sort == sort && !_reverse, duration: false);
    }

    private void UpdateSortLabel()
    {
        var label = _durationSort ? "Duration" : Orders.FirstOrDefault(entry => entry.Sort == _sort).Label ?? "Default";
        SortLabel.Text = $"{WireText.T("Sort:")} {WireText.T(label)}";
        foreach (var item in SortMenu.Items.OfType<RadioMenuFlyoutItem>())
            item.IsChecked = _durationSort ? item.Tag as string == "Duration" : item.Tag is TrackSort sort && sort == _sort;
        Header.ShowSort(_durationSort ? "Duration" : _sort switch
        {
            TrackSort.Title => "Title",
            TrackSort.Artist => "Artist",
            TrackSort.Album => "Album",
            _ => null,
        }, _reverse);
    }

    // ---- Playing and selection ----

    private void OnPlayAll(object sender, RoutedEventArgs args) => _set?.Play();

    private void OnShuffleAll(object sender, RoutedEventArgs args) => _set?.Play(shuffle: true);

    private IReadOnlyList<TrackItem> Selected() => List.SelectedItems.OfType<TrackItem>().OrderBy(item => item.Index).ToList();

    private void OnSelectionChanged(object sender, SelectionChangedEventArgs args)
    {
        var count = List.SelectedItems.Count;
        SelectionCommands.Visibility = count > 1 ? Visibility.Visible : Visibility.Collapsed;
        PlayCommands.Visibility = count > 1 ? Visibility.Collapsed : Visibility.Visible;
        SelectionText.Text = WireText.F("{ $count } selected", count.ToString());
    }

    private void OnPlaySelection(object sender, RoutedEventArgs args)
    {
        var items = Selected();
        if (items.Count > 0 && _set is not null) Session.Daemon.Play(new QueueContext { Tracks = _set.Keys(items) });
    }

    private void OnQueueSelection(object sender, RoutedEventArgs args)
    {
        var items = Selected();
        if (items.Count > 0 && _set is not null)
        {
            Session.Daemon.ChangeQueue(new QueueContext { Tracks = _set.Keys(items) }, QueueMode.Append);
            Session.Notify(items.Count == 1 ? "Added to the queue" : WireText.F("Added { $count } songs to the queue", items.Count.ToString()));
        }
    }

    private void OnPlaylistSelection(object sender, RoutedEventArgs args)
    {
        var menu = new MenuFlyout();
        Actions.AddPlaylistSubmenu(menu, Selected().Select(item => item.Track).ToArray());
        if (menu.Items.Count > 0 && menu.Items[0] is MenuFlyoutSubItem submenu)
        {
            var flat = new MenuFlyout();
            foreach (var item in submenu.Items.ToList())
            {
                submenu.Items.Remove(item);
                flat.Items.Add(item);
            }
            UiText.Apply(flat);
            flat.ShowAt((FrameworkElement)sender);
        }
    }

    private void OnMoreSelection(object sender, RoutedEventArgs args)
    {
        var items = Selected();
        if (items.Count > 0) Actions.Show(Actions.SelectionMenu(items), (FrameworkElement)sender);
    }

    private void OnClearSelection(object sender, RoutedEventArgs args) => List.SelectedItems.Clear();

    private void OnListKeyDown(object sender, KeyRoutedEventArgs args)
    {
        switch (args.Key)
        {
            case Windows.System.VirtualKey.Enter when List.SelectedItem is TrackItem item:
                item.Owner.Play(item);
                args.Handled = true;
                break;
            case Windows.System.VirtualKey.Escape when List.SelectedItems.Count > 0:
                List.SelectedItems.Clear();
                args.Handled = true;
                break;
        }
    }

    private void OnRefreshLibrary(object sender, RoutedEventArgs args) => _ = Actions.RefreshLibraryAsync();
}
