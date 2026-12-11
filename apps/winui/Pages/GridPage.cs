using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace Kopuz.Pages;

/// <summary>A page of cards: title, count, filter and sort over a wrapping grid that pages in as it scrolls.</summary>
public abstract class GridPage : KopuzPage
{
    private readonly DispatcherQueueTimer _filterTimer;
    private readonly TextBlock _title = new() { Style = Style("PageTitle") };
    private readonly TextBlock _count = new() { Style = Style("Secondary") };
    private readonly AutoSuggestBox _filter = new() { Width = 240, QueryIcon = new SymbolIcon(Symbol.Filter), VerticalAlignment = VerticalAlignment.Bottom };
    private readonly DropDownButton _sort = new();
    private readonly TextBlock _sortLabel = new();
    private readonly MenuFlyout _sortMenu = new() { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedLeft };
    private readonly StackPanel _commands = new() { Orientation = Orientation.Horizontal, Spacing = 8 };
    private readonly ContentPresenter _state = new();
    private int _order;

    protected GridView Cards { get; } = new()
    {
        SelectionMode = ListViewSelectionMode.None,
        IsItemClickEnabled = true,
        Padding = new Thickness(30, 8, 24, 32),
        ItemTemplate = (DataTemplate)Application.Current.Resources["TileTemplate"],
        ItemContainerStyle = Style("TileItem"),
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
            _filterTimer.Stop();
            _filterTimer.Start();
        };
        Cards.ItemClick += (_, args) => (args.ClickedItem as Tile)?.Open?.Invoke();
        _sort.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = "", FontSize = 14 }, _sortLabel } };
        _sort.Flyout = _sortMenu;

        var top = new Grid { Padding = new Thickness(36, 28, 36, 0), ColumnSpacing = 16 };
        top.ColumnDefinitions.Add(new ColumnDefinition());
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.Children.Add(new StackPanel { Spacing = 2, Children = { _title, _count } });
        Microsoft.UI.Xaml.Controls.Grid.SetColumn(_filter, 1);
        top.Children.Add(_filter);

        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Padding = new Thickness(36, 16, 36, 8), Children = { _commands, _sort } };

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

    private static Style Style(string key) => (Style)Application.Current.Resources[key];

    protected string Title { set => _title.Text = value; }
    protected string FilterPlaceholder { set => _filter.PlaceholderText = value; }
    protected string Query => _filter.Text.Trim();
    protected int Order => _order;

    protected override void OnNavigatedTo(NavigationEventArgs args)
    {
        if (args.NavigationMode != NavigationMode.Back) ApplyParameter(args.Parameter);
        base.OnNavigatedTo(args);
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
            var item = new RadioMenuFlyoutItem { Text = orders[index], GroupName = "order", IsChecked = index == _order };
            item.Click += (_, _) =>
            {
                if (_order == at) return;
                _order = at;
                Reload();
            };
            _sortMenu.Items.Add(item);
        }
        if (orders.Length > 0) _sortLabel.Text = $"Sort: {orders[Math.Clamp(_order, 0, orders.Length - 1)]}";
    }

    protected void AddCommand(string label, string glyph, Action action, bool accent = false)
    {
        var button = new Button
        {
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { new FontIcon { Glyph = glyph, FontSize = 14 }, new TextBlock { Text = label } } },
        };
        if (accent) button.Style = Style("AccentButtonStyle");
        button.Click += (_, _) => action();
        _commands.Children.Add(button);
    }

    protected void ClearCommands() => _commands.Children.Clear();

    protected void ShowFeed(Feed<Tile> feed, string one, Func<UIElement> empty)
    {
        _state.Content = new ProgressRing { IsActive = true };
        Cards.ItemsSource = feed;
        feed.PageLoaded += () =>
        {
            _count.Text = feed.Total is { } total ? Format.Count(total, one) : feed.HasMoreItems ? "" : Format.Count(feed.Count, one);
            _state.Content = feed.Count > 0 ? null : empty();
        };
        feed.Failed += error => _state.Content = Message("", "Something went wrong", error.Status.Detail, ("Try again", Reload, false));
    }

    protected void ShowTiles(IReadOnlyList<Tile> tiles, string one, Func<UIElement> empty)
    {
        Cards.ItemsSource = tiles;
        _count.Text = Format.Count(tiles.Count, one);
        _state.Content = tiles.Count > 0 ? null : empty();
    }

    protected UIElement NoMatches() =>
        Message("", "No matches", $"Nothing here matches “{Query}”.", ("Clear filter", () => _filter.Text = "", false));

    protected override void ShowDisconnected()
    {
        Cards.ItemsSource = null;
        _count.Text = "";
        _state.Content = Disconnected();
    }
}
