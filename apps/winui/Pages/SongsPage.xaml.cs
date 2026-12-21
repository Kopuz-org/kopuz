using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Page = Kopuz.V1.Page;

namespace Kopuz.Pages;

/// <summary>Every song, or every favorite: a sortable, filterable, multi-select list that pages in as it scrolls.</summary>
public sealed partial class SongsPage : KopuzPage
{
    private const uint PageSize = 120;
    private readonly DispatcherQueueTimer _filter;
    private TrackSort _sort = TrackSort.Unspecified;
    private bool _reverse;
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

    private TrackFilter Filter()
    {
        var filter = new TrackFilter { Sort = _sort, Reverse = _reverse };
        if (Favorites) filter.Favorite = true;
        var search = FilterBox.Text.Trim();
        if (search.Length > 0) filter.Search = search;
        return filter;
    }

    protected override void ShowDisconnected()
    {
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
        feed.PageLoaded += () =>
        {
            CountText.Text = feed.Total is { } total ? Format.Count(total, "song") : "";
            State.Content = feed.Count > 0 ? null : Empty();
            PlayAllButton.IsEnabled = ShuffleAllButton.IsEnabled = SortButton.IsEnabled = feed.Count > 0;
        };
        feed.Failed += error =>
        {
            if (feed.Count == 0)
                State.Content = Message("", "Couldn't load your songs", error.Status.Detail, ("Try again", Reload, false));
            else
                Session.Error(error, "Try again", () => _ = feed.RetryAsync());
        };
        State.Content = LoadingView(Favorites ? "Loading favorites…" : "Loading songs…");
        List.ItemsSource = feed;
        return feed.LoadNextAsync();
    }

    private UIElement Empty()
    {
        if (FilterBox.Text.Trim().Length > 0)
            return Message("", "No matches", WireText.F("No results found for \"{ $query }\"", FilterBox.Text.Trim()), ("Clear filter", () => FilterBox.Text = "", false));
        if (Favorites)
            return Message("", "No favorites yet", "Select the heart on any song to keep it here.");
        return Message("", "Your library is empty", "Add a music folder or connect a service to see your songs here.",
            ("Add a music folder", () => _ = Actions.AddMusicFolderAsync(), true), ("Music sources", () => Session.Navigate(typeof(SourcesPage)), false));
    }

    private void OnFilterChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        _filter.Stop();
        _filter.Start();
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
            item.Click += (_, _) => SetSort(sort, reverse);
            SortMenu.Items.Add(item);
        }
    }

    private void SetSort(TrackSort sort, bool reverse)
    {
        if (_sort == sort && _reverse == reverse) return;
        _sort = sort;
        _reverse = reverse;
        Reload();
    }

    private void OnHeaderSort(string field)
    {
        var sort = field switch
        {
            "Artist" => TrackSort.Artist,
            "Album" => TrackSort.Album,
            _ => TrackSort.Title,
        };
        SetSort(sort, _sort == sort && !_reverse);
    }

    private void UpdateSortLabel()
    {
        var order = Orders.FirstOrDefault(entry => entry.Sort == _sort);
        SortLabel.Text = $"{WireText.T("Sort:")} {WireText.T(order.Label ?? "Default")}";
        foreach (var item in SortMenu.Items.OfType<RadioMenuFlyoutItem>()) item.IsChecked = item.Tag is TrackSort sort && sort == _sort;
        Header.ShowSort(_sort switch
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
            Session.Notify(items.Count == 1 ? "Added to the queue" : $"Added {items.Count} songs to the queue");
        }
    }

    private void OnPlaylistSelection(object sender, RoutedEventArgs args)
    {
        var menu = new MenuFlyout();
        Actions.AddPlaylistSubmenu(menu, Selected().Select(item => item.Track).ToArray());
        if (menu.Items[0] is MenuFlyoutSubItem submenu)
        {
            var flat = new MenuFlyout();
            foreach (var item in submenu.Items.ToList())
            {
                submenu.Items.Remove(item);
                flat.Items.Add(item);
            }
            flat.ShowAt((FrameworkElement)sender);
        }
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
