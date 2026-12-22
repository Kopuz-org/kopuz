using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Kopuz.Controls;

/// <summary>An album, artist, playlist or station card: cover, title, subtitle, and a play button on hover.</summary>
public sealed partial class TileView : UserControl
{
    public static readonly DependencyProperty SizeProperty = DependencyProperty.Register(
        nameof(Size), typeof(double), typeof(TileView), new PropertyMetadata(168d, (target, _) => ((TileView)target).Apply()));

    private double _lastSize = -1;
    private bool? _lastRound;
    private bool? _lastWasWash;
    private bool _tooltipsApplied;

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

    private Tile? Tile => DataContext as Tile;

    private void Apply()
    {
        var tile = Tile;
        var size = Size;
        if (_lastSize != size)
        {
            _lastSize = size;
            Root.Width = size + 12;
            CoverHost.Width = CoverHost.Height = size;
            Placeholder.FontSize = RoundPlaceholder.FontSize = Math.Max(24, size / 4.2);
        }

        var round = tile?.Round == true;
        if (_lastRound != round)
        {
            _lastRound = round;
            CoverFrame.Visibility = round ? Visibility.Collapsed : Visibility.Visible;
            RoundHost.Visibility = round ? Visibility.Visible : Visibility.Collapsed;
            Labels.HorizontalAlignment = round ? HorizontalAlignment.Center : HorizontalAlignment.Stretch;
            TitleText.TextAlignment = SubtitleText.TextAlignment = round ? TextAlignment.Center : TextAlignment.Left;
        }

        TitleText.Text = tile?.Title ?? "";
        SubtitleText.Text = tile?.Subtitle ?? "";
        SubtitleText.Visibility = tile?.SubtitleVisibility ?? Visibility.Collapsed;
        var glyph = tile?.Glyph ?? "\uE8D6";
        if (round) RoundPlaceholder.Glyph = glyph;
        else Placeholder.Glyph = glyph;

        if (tile?.Wash is { } wash)
        {
            _lastWasWash = true;
            CoverFrame.Background = new LinearGradientBrush
            {
                StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(1, 1),
                GradientStops =
                {
                    new GradientStop { Color = wash, Offset = 0 },
                    new GradientStop { Color = Windows.UI.Color.FromArgb(255, (byte)(wash.R / 2), (byte)(wash.G / 2), (byte)(wash.B / 2)), Offset = 1 },
                },
            };
            CoverFrame.BorderThickness = new Thickness(0);
            Placeholder.Visibility = Visibility.Collapsed;
            WashTitle.Visibility = Visibility.Visible;
            WashTitle.Text = tile.Title;
            Labels.Visibility = Visibility.Collapsed;
        }
        else if (_lastWasWash != false)
        {
            _lastWasWash = false;
            CoverFrame.ClearValue(Border.BackgroundProperty);
            CoverFrame.BorderThickness = new Thickness(1);
            Placeholder.Visibility = Visibility.Visible;
            WashTitle.Visibility = Visibility.Collapsed;
            Labels.Visibility = Visibility.Visible;
        }

        var coverKey = round ? null : tile?.ArtKey;
        var roundKey = round ? tile?.ArtKey : null;
        if (Art.GetKey(Cover) != coverKey) Art.SetKey(Cover, coverKey);
        if (Art.GetKey(RoundBrush) != roundKey) Art.SetKey(RoundBrush, roundKey);
        PlayOverlay.Visibility = tile?.Play is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void SetHover(bool hover)
    {
        PlayOverlay.Opacity = hover ? 1 : 0;
        PlayOverlay.IsHitTestVisible = hover && Tile?.Play is not null;
    }

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args)
    {
        if (!_tooltipsApplied && Tile is { } tile)
        {
            _tooltipsApplied = true;
            ToolTipService.SetToolTip(Root, tile.Wash is not null ? tile.Title : null);
            ToolTipService.SetToolTip(TitleText, tile.Title);
        }
        SetHover(true);
    }

    private void OnPointerExited(object sender, PointerRoutedEventArgs args) => SetHover(false);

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
