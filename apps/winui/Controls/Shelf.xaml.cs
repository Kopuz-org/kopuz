using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Kopuz.Controls;

/// <summary>A titled, horizontally scrolling row of tiles, paged by its arrow buttons like the Microsoft Store's.</summary>
public sealed partial class Shelf : UserControl
{
    private ScrollViewer? _scroller;
    private bool _hooked;
    private Action? _seeAll;

    public Shelf()
    {
        InitializeComponent();
    }

    public Shelf(string title, IReadOnlyList<Tile> tiles, Action? seeAll = null, string? strapline = null) : this()
    {
        HeaderText.Text = WireText.T(title);
        if (strapline is { Length: > 0 })
        {
            StraplineText.Text = WireText.T(strapline);
            StraplineText.Visibility = Visibility.Visible;
        }
        Items.ItemsSource = tiles;
        _seeAll = seeAll;
        SeeAllButton.Visibility = seeAll is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void OnItemClick(object sender, ItemClickEventArgs args) => (args.ClickedItem as Tile)?.Open?.Invoke();

    /// <summary>A small button beside the row's title, such as Refresh on a mix.</summary>
    public void AddHeaderButton(string glyph, string name, Func<Task> run)
    {
        var label = WireText.T(name);
        var button = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Content = new FontIcon { Glyph = glyph, FontSize = 14 } };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, label);
        ToolTipService.SetToolTip(button, label);
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            try { await run(); }
            finally { button.IsEnabled = true; }
        };
        HeaderActions.Children.Insert(0, button);
    }

    private void OnSeeAll(object sender, RoutedEventArgs args) => _seeAll?.Invoke();

    private void OnItemsLoaded(object sender, RoutedEventArgs args)
    {
        _scroller ??= Find<ScrollViewer>(Items);
        if (_scroller is null) return;
        if (!_hooked)
        {
            _hooked = true;
            SideScroll.Attach(_scroller);
            _scroller.ViewChanged += (_, _) => UpdateArrows();
            _scroller.SizeChanged += (_, _) => UpdateArrows();
        }
        UpdateArrows();
    }

    private void UpdateArrows()
    {
        if (_scroller is null) return;
        LeftButton.IsEnabled = _scroller.HorizontalOffset > 1;
        RightButton.IsEnabled = _scroller.HorizontalOffset < _scroller.ScrollableWidth - 1;
        var scrolls = _scroller.ScrollableWidth > 1;
        LeftButton.Visibility = RightButton.Visibility = scrolls ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnLeft(object sender, RoutedEventArgs args) => Page(-1);

    private void OnRight(object sender, RoutedEventArgs args) => Page(1);

    private void Page(int direction)
    {
        if (_scroller is null) return;
        var step = Math.Max(200, _scroller.ViewportWidth - 180);
        _scroller.ChangeView(Math.Clamp(_scroller.HorizontalOffset + direction * step, 0, _scroller.ScrollableWidth), null, null, global::Kopuz.Theme.ReduceAnimations);
    }

    private static T? Find<T>(DependencyObject root) where T : DependencyObject
    {
        for (var index = 0; index < VisualTreeHelper.GetChildrenCount(root); index++)
        {
            var child = VisualTreeHelper.GetChild(root, index);
            if (child is T found) return found;
            if (Find<T>(child) is { } deeper) return deeper;
        }
        return null;
    }
}
