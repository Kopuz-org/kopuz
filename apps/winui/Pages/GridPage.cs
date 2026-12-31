using Grpc.Core;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Kopuz.Pages;

/// <summary>A page of cards: title, count, filter and sort over a wrapping grid that pages in as it scrolls.</summary>
public class GridPage : KopuzPage
{
    private readonly DispatcherQueueTimer _filterTimer;
    private readonly BreadcrumbBar _breadcrumbs = new() { Visibility = Visibility.Collapsed, Margin = new Thickness(0, 0, 0, 4) };
    private readonly List<Action?> _crumbActions = [];
    private readonly TextBlock _title = new() { Style = Res("PageTitle") };
    private readonly TextBlock _count = new() { Style = Res("Secondary") };
    private readonly AutoSuggestBox _filter = new() { Width = 240, QueryIcon = new SymbolIcon(Symbol.Filter), VerticalAlignment = VerticalAlignment.Bottom };
    private readonly DropDownButton _sort = new();
    private readonly Microsoft.UI.Xaml.Controls.Primitives.ToggleButton _gridView = ViewToggle("\uF0E2", "Grid view");
    private readonly Microsoft.UI.Xaml.Controls.Primitives.ToggleButton _listView = ViewToggle("\uE8FD", "List view");
    private bool? _isListMode;
    private bool _suppressFilter;
    private bool _filterPending;

    private static readonly string ViewsPath = Path.Combine(App.SettingsPath, "list-views");
    private static readonly HashSet<string> ListModes = ReadListModes();

    private static HashSet<string> ReadListModes()
    {
        try { return File.ReadAllLines(ViewsPath).Where(line => line.Length > 0).ToHashSet(); }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return []; }
    }

    private static Microsoft.UI.Xaml.Controls.Primitives.ToggleButton ViewToggle(string glyph, string name)
    {
        var label = WireText.T(name);
        var toggle = new Microsoft.UI.Xaml.Controls.Primitives.ToggleButton { Content = new FontIcon { Glyph = glyph, FontSize = 14 }, Style = Res("SubtleToggle") };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, label);
        ToolTipService.SetToolTip(toggle, label);
        return toggle;
    }

    /// <summary>Cards in a wrapping grid, or as rows: GPUI's view toggle, remembered per page.</summary>
    private void SetList(bool list, bool save = true)
    {
        _gridView.IsChecked = !list;
        _listView.IsChecked = list;
        if (_isListMode != list)
        {
            _isListMode = list;
            Cards.ItemsPanel = (ItemsPanelTemplate)Application.Current.Resources[list ? "TileStackPanel" : "TileWrapPanel"];
            Cards.ItemTemplate = (DataTemplate)Application.Current.Resources[list ? "TileRowTemplate" : "TileTemplate"];
            Cards.ItemContainerStyle = Res(list ? "TileRowItem" : "TileItem");
            Cards.Padding = list ? new Thickness(28, 8, 28, 32) : new Thickness(30, 8, 24, 32);
        }
        if (!save) return;
        if (list) ListModes.Add(GetType().Name);
        else ListModes.Remove(GetType().Name);
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(ViewsPath)!);
            File.WriteAllLines(ViewsPath, ListModes);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
        }
    }
    private readonly TextBlock _sortLabel = new();
    private readonly MenuFlyout _sortMenu = new() { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedLeft };
    private readonly StackPanel _commands = new() { Orientation = Orientation.Horizontal, Spacing = 8 };
    private readonly ContentPresenter _state = new();
    private int _order;

    protected GridView Cards { get; } = new()
    {
        SelectionMode = ListViewSelectionMode.None,
        IsItemClickEnabled = true,
        ShowsScrollingPlaceholders = false,
        Padding = new Thickness(30, 8, 24, 32),
        ItemsPanel = (ItemsPanelTemplate)Application.Current.Resources["TileWrapPanel"],
        ItemTemplate = (DataTemplate)Application.Current.Resources["TileTemplate"],
        ItemContainerStyle = Res("TileItem"),
    };

    protected GridPage()
    {
        NavigationCacheMode = NavigationCacheMode.Enabled;
        _filterTimer = DispatcherQueue.CreateTimer();
        _filterTimer.Interval = TimeSpan.FromMilliseconds(250);
        _filterTimer.IsRepeating = false;
        _filterTimer.Tick += (_, _) => Reload();
        _filter.TextChanged += (_, _) =>
        {
            if (_suppressFilter) return;
            _filterTimer.Stop();
            _filterTimer.Start();
        };
        _breadcrumbs.ItemClicked += (_, args) =>
        {
            if (args.Index >= 0 && args.Index < _crumbActions.Count) _crumbActions[args.Index]?.Invoke();
        };
        Cards.ItemClick += (_, args) => (args.ClickedItem as Tile)?.Open?.Invoke();
        FeedScroll.Attach(Cards);
        _sort.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "\uE8CB", FontSize = 14 }, _sortLabel } };
        _sort.Flyout = _sortMenu;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_filter, UiText.Localize(_filter, "Name", "Filter"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_sort, UiText.Localize(_sort, "Name", "Sort"));

        var top = new Grid { Padding = new Thickness(36, 28, 36, 0), ColumnSpacing = 16 };
        top.ColumnDefinitions.Add(new ColumnDefinition());
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.Children.Add(new StackPanel { Spacing = 2, Children = { _breadcrumbs, _title, _count } });
        Microsoft.UI.Xaml.Controls.Grid.SetColumn(_filter, 1);
        top.Children.Add(_filter);

        _gridView.Click += (_, _) => SetList(false);
        _listView.Click += (_, _) => SetList(true);
        var views = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2, Children = { _gridView, _listView } };
        var bar = new Grid { Padding = new Thickness(36, 16, 36, 8), ColumnSpacing = 12 };
        bar.ColumnDefinitions.Add(new ColumnDefinition());
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var leftBar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { _commands, _sort } };
        var barScroll = new ScrollViewer
        {
            Content = leftBar,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
        };
        bar.Children.Add(barScroll);
        Microsoft.UI.Xaml.Controls.Grid.SetColumn(views, 1);
        views.HorizontalAlignment = HorizontalAlignment.Right;
        bar.Children.Add(views);
        Loaded += (_, _) => SetList(ListModes.Contains(GetType().Name), save: false);

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition());
        Microsoft.UI.Xaml.Controls.Grid.SetRow(bar, 1);
        Microsoft.UI.Xaml.Controls.Grid.SetRow(Cards, 2);
        Microsoft.UI.Xaml.Controls.Grid.SetRow(_state, 2);
        root.Children.Add(top);
        root.Children.Add(bar);
        root.Children.Add(Cards);
        root.Children.Add(_state);
        Content = root;
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];

    protected string Title { set { _title.Text = UiText.Localize(_title, "Text", value); _title.Name = ""; } }

    protected void SetDataTitle(string title)
    {
        _title.Text = title;
        _title.Name = "MetaValue";
    }

    protected void SetBreadcrumbs(params (string Label, Action? Open)[] crumbs)
    {
        _crumbActions.Clear();
        if (crumbs.Length == 0)
        {
            _breadcrumbs.Visibility = Visibility.Collapsed;
            _breadcrumbs.ItemsSource = null;
            return;
        }
        var labels = new List<string>(crumbs.Length);
        foreach (var (label, open) in crumbs)
        {
            labels.Add(label);
            _crumbActions.Add(open);
        }
        _breadcrumbs.ItemsSource = labels;
        _breadcrumbs.Visibility = Visibility.Visible;
    }

    protected void ClearFilter()
    {
        _filterPending = false;
        _filterTimer.Stop();
        _suppressFilter = true;
        _filter.Text = "";
        _suppressFilter = false;
    }

    protected string FilterPlaceholder { set => _filter.PlaceholderText = UiText.Localize(_filter, "PlaceholderText", value); }
    protected string Query => _filter.Text.Trim();
    protected int Order => _order;

    protected override void OnNavigatedTo(NavigationEventArgs args)
    {
        if (args.NavigationMode != NavigationMode.Back) ApplyParameter(args.Parameter);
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
        if (_filterTimer.IsRunning)
        {
            _filterTimer.Stop();
            _filterPending = true;
        }
        base.OnNavigatedFrom(args);
    }

    /// <summary>A parameter can preselect an order by its label.</summary>
    protected virtual void ApplyParameter(object? parameter)
    {
        if (parameter is string label && Array.FindIndex(Orders, order => order == label) is >= 0 and var index) _order = index;
    }

    protected virtual string[] Orders => [];

    protected void SetOrders()
    {
        _sortMenu.Items.Clear();
        var orders = Orders;
        _sort.Visibility = orders.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        for (var index = 0; index < orders.Length; index++)
        {
            var at = index;
            var item = new RadioMenuFlyoutItem { Text = WireText.T(orders[index]), GroupName = "order", IsChecked = index == _order };
            item.Click += (_, _) =>
            {
                if (_order == at) return;
                _order = at;
                Reload();
            };
            _sortMenu.Items.Add(item);
        }
        if (orders.Length > 0) _sortLabel.Text = $"{WireText.T("Sort:")} {WireText.T(orders[Math.Clamp(_order, 0, orders.Length - 1)])}";
    }

    protected void AddCommand(string label, string glyph, Action action, bool accent = false)
    {
        var button = new Button
        {
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = glyph, FontSize = 14 }, new TextBlock { Text = WireText.T(label) } } },
        };
        if (accent) button.Style = Res("AccentButtonStyle");
        button.Click += (_, _) => action();
        _commands.Children.Add(button);
    }

    protected void ClearCommands() => _commands.Children.Clear();

    protected void ShowFeed(Feed<Tile> feed, string one, Func<UIElement> empty)
    {
        Own(feed);
        var attached = false;
        if (Cards.ItemsSource is null)
        {
            _state.Content = LoadingView();
            Cards.Footer = FeedFooter(feed);
            Cards.ItemsSource = feed;
            attached = true;
        }
        feed.PageLoaded += () =>
        {
            if (!attached)
            {
                attached = true;
                Cards.Footer = FeedFooter(feed);
                Cards.ItemsSource = feed;
            }
            _count.Text = feed.Total is { } total ? Format.Count(total, one) : feed.HasMoreItems ? "" : Format.Count(feed.Count, one);
            _state.Content = feed.Count > 0 ? null : empty();
        };
        feed.Failed += error =>
        {
            if (feed.Count == 0)
            {
                if (!attached)
                {
                    attached = true;
                    Cards.Footer = null;
                    Cards.ItemsSource = null;
                }
                _state.Content = Message("\uE783", "Something went wrong", Session.DescribeError(error), ("Try again", Reload, false));
            }
            else
            {
                Session.Error(error, "Try again", () => _ = feed.RetryAsync());
            }
        };
    }

    protected void ShowTiles(IReadOnlyList<Tile> tiles, string one, Func<UIElement> empty)
    {
        Cards.Footer = null;
        Cards.ItemsSource = tiles;
        _count.Text = Format.Count(tiles.Count, one);
        _state.Content = tiles.Count > 0 ? null : empty();
    }

    protected UIElement NoMatches() =>
        Message("\uE721", "No matches", WireText.F("No results found for \"{ $query }\"", Query), ("Clear filter", () => _filter.Text = "", false));

    protected override void ShowError(RpcException error)
    {
        Cards.Footer = null;
        Cards.ItemsSource = null;
        _count.Text = "";
        _state.Content = Message("\uE783", "Something went wrong", Session.DescribeError(error), ("Try again", Reload, false));
    }

    protected override void ShowDisconnected()
    {
        Cards.Footer = null;
        Cards.ItemsSource = null;
        _count.Text = "";
        _state.Content = Disconnected();
    }
}
