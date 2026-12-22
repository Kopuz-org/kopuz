using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Kopuz.Controls;

/// <summary>An album, artist, playlist or station card: cover, title, subtitle, and a play button on hover.</summary>
public sealed partial class TileView : UserControl
{
    public static readonly DependencyProperty SizeProperty = DependencyProperty.Register(
        nameof(Size), typeof(double), typeof(TileView), new PropertyMetadata(168d, (target, _) => ((TileView)target).Apply()));

    private static readonly SolidColorBrush TransparentBrush = new(Microsoft.UI.Colors.Transparent);
    private static readonly CornerRadius SquareRadius = new(8);
    private static readonly Thickness CardBorder = new(1);
    private static readonly Thickness ZeroBorder = new(0);
    private static readonly Dictionary<Windows.UI.Color, LinearGradientBrush> WashBrushes = new();

    internal static LinearGradientBrush WashBrush(Windows.UI.Color wash)
    {
        if (WashBrushes.TryGetValue(wash, out var cached)) return cached;
        var brush = new LinearGradientBrush
        {
            StartPoint = new Windows.Foundation.Point(0, 0),
            EndPoint = new Windows.Foundation.Point(1, 1),
            GradientStops =
            {
                new GradientStop { Color = wash, Offset = 0 },
                new GradientStop { Color = Windows.UI.Color.FromArgb(255, (byte)(wash.R / 2), (byte)(wash.G / 2), (byte)(wash.B / 2)), Offset = 1 },
            },
        };
        if (WashBrushes.Count < 64) WashBrushes[wash] = brush;
        return brush;
    }

    private double _lastSize = -1;
    private bool? _lastRound;
    private bool? _lastWasWash;
    private bool _hover;
    private bool _tooltipsApplied;
    private bool _playTooltipApplied;
    private bool _clickable;

    public TileView()
    {
        InitializeComponent();
        DataContextChanged += (_, _) =>
        {
            SetHover(false);
            _tooltipsApplied = false;
            Apply();
        };
    }

    public double Size
    {
        get => (double)GetValue(SizeProperty);
        set => SetValue(SizeProperty, value);
    }

    /// <summary>True inside a standalone Shelf (no GridViewItem wrapper), so the card handles click, hover highlight and keyboard Enter.</summary>
    public bool Clickable
    {
        get => _clickable;
        set
        {
            _clickable = value;
            IsTabStop = value;
        }
    }

    private Tile? Tile => DataContext as Tile;

    private void Apply()
    {
        var tile = Tile;
        var size = Size;
        var sizeChanged = _lastSize != size;
        if (sizeChanged)
        {
            _lastSize = size;
            Root.Width = size + 12;
            CoverHost.Width = CoverHost.Height = size;
            Placeholder.FontSize = Math.Max(24, size / 4.2);
        }

        var round = tile?.Round == true;
        if (_lastRound != round || (round && sizeChanged))
        {
            _lastRound = round;
            CoverFrame.CornerRadius = round ? new CornerRadius(size / 2) : SquareRadius;
            Labels.HorizontalAlignment = round ? HorizontalAlignment.Center : HorizontalAlignment.Stretch;
            TitleText.TextAlignment = SubtitleText.TextAlignment = round ? TextAlignment.Center : TextAlignment.Left;
        }

        var title = tile?.Title ?? "";
        if (!string.Equals(TitleText.Text, title, StringComparison.Ordinal)) TitleText.Text = title;
        var subtitle = tile?.Subtitle ?? "";
        if (!string.Equals(SubtitleText.Text, subtitle, StringComparison.Ordinal)) SubtitleText.Text = subtitle;
        var subVis = tile?.SubtitleVisibility ?? Visibility.Collapsed;
        if (SubtitleText.Visibility != subVis) SubtitleText.Visibility = subVis;
        var glyph = tile?.Glyph ?? "\uE8D6";
        if (!string.Equals(Placeholder.Glyph, glyph, StringComparison.Ordinal)) Placeholder.Glyph = glyph;
        if (_clickable)
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(this, tile?.ToString() ?? "");

        if (tile?.Wash is { } wash)
        {
            _lastWasWash = true;
            CoverFrame.Background = WashBrush(wash);
            CoverFrame.BorderThickness = ZeroBorder;
            Placeholder.Visibility = Visibility.Collapsed;
            WashTitle.Visibility = Visibility.Visible;
            if (!string.Equals(WashTitle.Text, title, StringComparison.Ordinal)) WashTitle.Text = title;
            Labels.Visibility = Visibility.Collapsed;
        }
        else if (_lastWasWash != false)
        {
            _lastWasWash = false;
            CoverFrame.ClearValue(Border.BackgroundProperty);
            CoverFrame.BorderThickness = CardBorder;
            Placeholder.Visibility = Visibility.Visible;
            WashTitle.Visibility = Visibility.Collapsed;
            Labels.Visibility = Visibility.Visible;
        }

        var artKey = tile?.ArtKey;
        if (Art.GetKey(Cover) != artKey) Art.SetKey(Cover, artKey);
        if (PlayOverlay is not null)
        {
            var playVis = tile?.Play is null ? Visibility.Collapsed : Visibility.Visible;
            if (PlayOverlay.Visibility != playVis) PlayOverlay.Visibility = playVis;
        }
    }

    private void SetHover(bool hover)
    {
        if (_hover == hover) return;
        _hover = hover;
        if (_clickable)
        {
            Root.CornerRadius = hover ? SquareRadius : default;
            Root.Background = hover ? global::Kopuz.Theme.Brush("SubtleFillColorSecondaryBrush") : TransparentBrush;
        }

        if (hover && Tile?.Play is not null && PlayOverlay is null)
            FindName(nameof(PlayOverlay));

        if (PlayOverlay is not null)
        {
            var canPlay = Tile?.Play is not null;
            PlayOverlay.Visibility = canPlay ? Visibility.Visible : Visibility.Collapsed;
            var opacity = hover && canPlay ? 1 : 0;
            if (PlayOverlay.Opacity != opacity) PlayOverlay.Opacity = opacity;
            var hit = hover && canPlay;
            if (PlayOverlay.IsHitTestVisible != hit) PlayOverlay.IsHitTestVisible = hit;
        }
    }

    private void ActivateHover()
    {
        if (ScrollActivity.IsScrolling) return;
        SetHover(true);
        if (PlayOverlay is not null && !_playTooltipApplied)
        {
            _playTooltipApplied = true;
            ToolTipService.SetToolTip(PlayOverlay, WireText.T("Play"));
        }
        if (!_tooltipsApplied && Tile is { } tile)
        {
            _tooltipsApplied = true;
            ToolTipService.SetToolTip(Root, tile.Wash is not null ? tile.Title : null);
            ToolTipService.SetToolTip(TitleText, tile.Title);
        }
    }

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args) => ActivateHover();

    private void OnPointerMoved(object sender, PointerRoutedEventArgs args)
    {
        if (!_hover) ActivateHover();
    }

    private void OnPointerExited(object sender, PointerRoutedEventArgs args) => SetHover(false);

    private void OnTapped(object sender, TappedRoutedEventArgs args)
    {
        if (!_clickable || Tile?.Open is not { } open) return;
        if (args.OriginalSource is DependencyObject source && IsInButton(source)) return;
        open();
        args.Handled = true;
    }

    private void OnKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (!_clickable) return;
        if (args.Key is VirtualKey.Enter or VirtualKey.Space && Tile?.Open is { } open)
        {
            open();
            args.Handled = true;
        }
    }

    private bool IsInButton(DependencyObject element)
    {
        for (var node = element; node is not null && !ReferenceEquals(node, this); node = VisualTreeHelper.GetParent(node))
        {
            if (node is ButtonBase) return true;
        }
        return false;
    }

    private void OnPlay(object sender, RoutedEventArgs args) => Tile?.Play?.Invoke();

    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs args)
    {
        if (Tile?.Menu is not { } build) return;
        var menu = new MenuFlyout();
        build(menu);
        Actions.Show(menu, Root, args.TryGetPosition(Root, out var point) ? point : null);
        args.Handled = true;
    }
}
