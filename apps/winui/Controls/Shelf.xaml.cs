using System.Collections.Specialized;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Controls;

/// <summary>Data model for a virtualized horizontal shelf so <see cref="Shelf"/> containers recycle in place.</summary>
public sealed class ShelfModel
{
    public required string Title { get; init; }
    public required IReadOnlyList<Tile> Tiles { get; init; }
    public Action? SeeAll { get; init; }
    public string? Strapline { get; init; }
    public string? Tag { get; init; }
    public (string Glyph, string Name, Func<Task> Run)? HeaderButton { get; init; }
}

/// <summary>A titled, horizontally sliding row of tiles with zero nested ScrollViewers and in-place TileView reuse.</summary>
public sealed partial class Shelf : UserControl
{
    private const double TileSlotWidth = 184; // 180px TileView + 4px spacing
    private const double StripPaddingX = 60;  // 30px left + 30px right

    private readonly StripScroller _scroller;
    private IReadOnlyList<Tile> _tiles = [];
    private INotifyCollectionChanged? _observable;
    private int _boundCount;
    private Action? _seeAll;
    private Button? _extraButton;
    private FontIcon? _extraGlyph;
    private Func<Task>? _extraRun;
    private bool _loaded;

    public Shelf()
    {
        InitializeComponent();
        _scroller = new StripScroller(Viewport, Strip, TotalWidth, _ =>
        {
            EnsureMaterialized();
            UpdateArrows();
        });
        DataContextChanged += (_, args) =>
        {
            if (args.NewValue is ShelfModel model) Bind(model);
        };
        Loaded += (_, _) =>
        {
            _loaded = true;
            if (_tiles.Count == 0 && DataContext is ShelfModel model) Bind(model);
            if (_observable is not null) _observable.CollectionChanged += OnTilesChanged;
            EnsureMaterialized();
            UpdateArrows();
        };
        Unloaded += (_, _) =>
        {
            _loaded = false;
            if (_observable is not null) _observable.CollectionChanged -= OnTilesChanged;
        };
    }

    public Shelf(string title, IReadOnlyList<Tile> tiles, Action? seeAll = null, string? strapline = null) : this()
    {
        Bind(title, tiles, seeAll, strapline, headerButton: null);
    }

    public void Bind(ShelfModel model)
    {
        Tag = model.Tag;
        Bind(model.Title, model.Tiles, model.SeeAll, model.Strapline, model.HeaderButton);
    }

    private void Bind(string title, IReadOnlyList<Tile> tiles, Action? seeAll, string? strapline,
        (string Glyph, string Name, Func<Task> Run)? headerButton)
    {
        if (_loaded && _observable is not null) _observable.CollectionChanged -= OnTilesChanged;

        var titleText = WireText.T(title);
        if (!string.Equals(HeaderText.Text, titleText, StringComparison.Ordinal)) HeaderText.Text = titleText;
        if (strapline is { Length: > 0 })
        {
            var strap = WireText.T(strapline);
            if (!string.Equals(StraplineText.Text, strap, StringComparison.Ordinal)) StraplineText.Text = strap;
            if (StraplineText.Visibility != Visibility.Visible) StraplineText.Visibility = Visibility.Visible;
        }
        else if (StraplineText.Visibility != Visibility.Collapsed)
        {
            StraplineText.Text = "";
            StraplineText.Visibility = Visibility.Collapsed;
        }

        _seeAll = seeAll;
        var seeAllVis = seeAll is null ? Visibility.Collapsed : Visibility.Visible;
        if (SeeAllButton.Visibility != seeAllVis) SeeAllButton.Visibility = seeAllVis;

        if (headerButton is { } action)
        {
            AddHeaderButton(action.Glyph, action.Name, action.Run);
        }
        else if (_extraButton is not null)
        {
            _extraRun = null;
            _extraButton.Visibility = Visibility.Collapsed;
        }

        var tilesChanged = !ReferenceEquals(_tiles, tiles);
        _tiles = tiles;
        _observable = tiles as INotifyCollectionChanged;
        if (_loaded && _observable is not null) _observable.CollectionChanged += OnTilesChanged;

        if (tilesChanged)
        {
            _boundCount = 0;
            _scroller.Reset();
            SyncVisibleTiles(initialFloor: 8);
        }
        else
        {
            EnsureMaterialized(initialFloor: 8);
        }
        UpdateArrows();
    }

    private double TotalWidth() => _tiles.Count == 0 ? 0 : StripPaddingX + _tiles.Count * TileSlotWidth - 4;

    private void OnTilesChanged(object? sender, NotifyCollectionChangedEventArgs args)
    {
        if (args.Action == NotifyCollectionChangedAction.Reset)
        {
            _boundCount = 0;
            _scroller.Reset();
            SyncVisibleTiles(initialFloor: 8);
        }
        else
        {
            EnsureMaterialized();
        }
        UpdateArrows();
    }

    private int NeededCount(int initialFloor)
    {
        var viewport = Viewport.ActualWidth > 0 ? Viewport.ActualWidth : 1280;
        var needed = (int)Math.Ceiling((_scroller.Offset + viewport) / TileSlotWidth) + 2;
        return Math.Min(_tiles.Count, Math.Max(initialFloor, needed));
    }

    /// <summary>Reuses existing TileView instances in-place when this Shelf is recycled for another row.</summary>
    private void SyncVisibleTiles(int initialFloor)
    {
        var target = NeededCount(initialFloor);
        for (var i = 0; i < target; i++)
        {
            TileView view;
            if (i < Strip.Children.Count)
            {
                view = (TileView)Strip.Children[i];
                if (view.Visibility != Visibility.Visible) view.Visibility = Visibility.Visible;
            }
            else
            {
                view = new TileView { Clickable = true };
                Strip.Children.Add(view);
            }
            view.DataContext = _tiles[i];
        }
        for (var i = target; i < Strip.Children.Count; i++)
        {
            var extra = (TileView)Strip.Children[i];
            if (extra.DataContext is not null) extra.DataContext = null;
            if (extra.Visibility != Visibility.Collapsed) extra.Visibility = Visibility.Collapsed;
        }
        _boundCount = target;
    }

    private void EnsureMaterialized(int initialFloor = 0)
    {
        var target = NeededCount(initialFloor);
        if (_boundCount >= target) return;
        for (var i = _boundCount; i < target; i++)
        {
            TileView view;
            if (i < Strip.Children.Count)
            {
                view = (TileView)Strip.Children[i];
                if (view.Visibility != Visibility.Visible) view.Visibility = Visibility.Visible;
            }
            else
            {
                view = new TileView { Clickable = true };
                Strip.Children.Add(view);
            }
            view.DataContext = _tiles[i];
        }
        _boundCount = target;
    }

    /// <summary>A small button beside the row's title, such as Refresh on a mix.</summary>
    public void AddHeaderButton(string glyph, string name, Func<Task> run)
    {
        var label = WireText.T(name);
        _extraRun = run;
        if (_extraButton is null)
        {
            _extraGlyph = new FontIcon { Glyph = glyph, FontSize = 14 };
            _extraButton = new Button
            {
                Style = (Style)Application.Current.Resources["SubtleButton"],
                Content = _extraGlyph,
            };
            _extraButton.Click += async (_, _) =>
            {
                if (_extraRun is not { } handler) return;
                _extraButton.IsEnabled = false;
                try { await handler(); }
                finally { _extraButton.IsEnabled = true; }
            };
            HeaderActions.Children.Insert(0, _extraButton);
        }
        else
        {
            _extraGlyph!.Glyph = glyph;
            _extraButton.IsEnabled = true;
            _extraButton.Visibility = Visibility.Visible;
        }
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_extraButton, label);
        ToolTipService.SetToolTip(_extraButton, label);
    }

    private void OnSeeAll(object sender, RoutedEventArgs args) => _seeAll?.Invoke();

    private void OnViewportSizeChanged(object sender, SizeChangedEventArgs args)
    {
        _scroller.Clamp();
        EnsureMaterialized();
        UpdateArrows();
    }

    private void UpdateArrows()
    {
        var max = _scroller.MaxOffset;
        var scrolls = max > 1;
        LeftButton.Visibility = RightButton.Visibility = scrolls ? Visibility.Visible : Visibility.Collapsed;
        LeftButton.IsEnabled = _scroller.Offset > 1;
        RightButton.IsEnabled = _scroller.Offset < max - 1;
    }

    private void OnLeft(object sender, RoutedEventArgs args) => _scroller.Page(-1);

    private void OnRight(object sender, RoutedEventArgs args) => _scroller.Page(1);
}
