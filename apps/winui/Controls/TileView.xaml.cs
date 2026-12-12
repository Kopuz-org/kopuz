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

    public TileView()
    {
        InitializeComponent();
        _frameBackground = CoverFrame.Background;
        DataContextChanged += (_, _) => Apply();
    }

    public double Size
    {
        get => (double)GetValue(SizeProperty);
        set => SetValue(SizeProperty, value);
    }

    private readonly Brush _frameBackground;

    private Tile? Tile => DataContext as Tile;

    private void Apply()
    {
        var tile = Tile;
        var size = Size;
        Root.Width = size + 12;
        CoverHost.Width = CoverHost.Height = size;
        var round = tile?.Round == true;
        CoverFrame.Visibility = round ? Visibility.Collapsed : Visibility.Visible;
        RoundCover.Visibility = RoundImage.Visibility = round ? Visibility.Visible : Visibility.Collapsed;
        Labels.HorizontalAlignment = round ? HorizontalAlignment.Center : HorizontalAlignment.Stretch;
        TitleText.TextAlignment = SubtitleText.TextAlignment = round ? TextAlignment.Center : TextAlignment.Left;
        TitleText.Text = tile?.Title ?? "";
        SubtitleText.Text = tile?.Subtitle ?? "";
        SubtitleText.Visibility = tile?.SubtitleVisibility ?? Visibility.Collapsed;
        Placeholder.Glyph = tile?.Glyph ?? "";
        Placeholder.FontSize = Math.Max(24, size / 4.2);
        if (tile?.Wash is { } wash)
        {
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
        else
        {
            CoverFrame.Background = _frameBackground;
            CoverFrame.BorderThickness = new Thickness(1);
            Placeholder.Visibility = Visibility.Visible;
            WashTitle.Visibility = Visibility.Collapsed;
            Labels.Visibility = Visibility.Visible;
        }
        Art.SetKey(Cover, round ? null : tile?.ArtKey);
        Art.SetKey(RoundBrush, round ? tile?.ArtKey : null);
        PlayOverlay.Visibility = tile?.Play is null ? Visibility.Collapsed : Visibility.Visible;
        ToolTipService.SetToolTip(TitleText, tile?.Title);
    }

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args) => PlayOverlay.Opacity = 1;

    private void OnPointerExited(object sender, PointerRoutedEventArgs args) => PlayOverlay.Opacity = 0;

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
