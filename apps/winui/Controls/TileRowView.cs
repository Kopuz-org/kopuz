using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Kopuz.Controls;

/// <summary>A card shown as a list row: cover, title and subtitle, and a play button on hover, for the list view of a grid page.</summary>
public sealed class TileRowView : Grid
{
    private readonly Border _frame = new() { Width = 48, Height = 48, CornerRadius = new CornerRadius(4) };
    private readonly Image _cover = new() { Stretch = Stretch.UniformToFill };
    private readonly FontIcon _glyph = new() { FontSize = 18 };
    private readonly TextBlock _title = new() { TextTrimming = TextTrimming.CharacterEllipsis, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
    private readonly TextBlock _subtitle = new() { TextTrimming = TextTrimming.CharacterEllipsis, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
    private readonly Button _play = new() { Opacity = 0, Padding = new Thickness(8), Content = new FontIcon { Glyph = "\uF5B0", FontSize = 12 } };
    private bool _hover;
    private bool _focused;
    private bool? _lastRound;
    private bool? _lastWasWash;
    private bool _tooltipApplied;

    public TileRowView()
    {
        ColumnSpacing = 14;
        Padding = new Thickness(4, 6, 4, 6);
        Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        ColumnDefinitions.Add(new ColumnDefinition());
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Art.SetSize(_cover, 96);
        _frame.Child = new Grid { Children = { _glyph, _cover } };
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 2, Children = { _title, _subtitle } };
        SetColumn(text, 1);
        SetColumn(_play, 2);
        _play.Style = (Style)Application.Current.Resources["SubtleButton"];
        _play.VerticalAlignment = VerticalAlignment.Center;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_play, WireText.T("Play"));
        _play.Click += (_, _) => (DataContext as Tile)?.Play?.Invoke();
        Children.Add(_frame);
        Children.Add(text);
        Children.Add(_play);
        PointerEntered += (_, _) =>
        {
            _hover = true;
            if (!_tooltipApplied && DataContext is Tile t)
            {
                _tooltipApplied = true;
                ToolTipService.SetToolTip(_title, t.Title);
            }
            _play.Opacity = 1;
        };
        PointerExited += (_, _) => { _hover = false; _play.Opacity = _focused ? 1 : 0; };
        _play.GotFocus += (_, _) => { _focused = true; _play.Opacity = 1; };
        _play.LostFocus += (_, _) => { _focused = false; _play.Opacity = _hover ? 1 : 0; };
        DataContextChanged += (_, _) =>
        {
            _hover = false;
            _focused = false;
            _tooltipApplied = false;
            _play.Opacity = 0;
            Apply(forceTheme: false);
        };
        Loaded += (_, _) =>
        {
            global::Kopuz.Theme.Changed += OnThemeChanged;
            Apply(forceTheme: true);
        };
        Unloaded += (_, _) => global::Kopuz.Theme.Changed -= OnThemeChanged;
        ContextRequested += OnContextRequested;
    }

    private void OnThemeChanged() => Apply(forceTheme: true);

    private void Apply(bool forceTheme)
    {
        if (DataContext is not Tile tile)
        {
            if (Art.GetKey(_cover) is not null) Art.SetKey(_cover, null);
            return;
        }
        if (_lastRound != tile.Round)
        {
            _lastRound = tile.Round;
            _frame.CornerRadius = new CornerRadius(tile.Round ? 24 : 4);
        }
        if (tile.Wash is { } wash)
        {
            _lastWasWash = true;
            _frame.Background = new LinearGradientBrush
            {
                StartPoint = new Windows.Foundation.Point(0, 0),
                EndPoint = new Windows.Foundation.Point(1, 1),
                GradientStops =
                {
                    new GradientStop { Color = wash, Offset = 0 },
                    new GradientStop { Color = Windows.UI.Color.FromArgb(255, (byte)(wash.R / 2), (byte)(wash.G / 2), (byte)(wash.B / 2)), Offset = 1 },
                },
            };
            _glyph.Foreground = new SolidColorBrush(Microsoft.UI.Colors.White);
        }
        else if (_lastWasWash != false || forceTheme)
        {
            _lastWasWash = false;
            _frame.Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush");
            _glyph.Foreground = global::Kopuz.Theme.Brush("TextFillColorTertiaryBrush");
        }
        if (forceTheme || _subtitle.Foreground is null)
            _subtitle.Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush");
        _glyph.Glyph = tile.Glyph;
        _title.Text = tile.Title;
        _subtitle.Text = tile.Subtitle;
        _subtitle.Visibility = tile.SubtitleVisibility;
        _play.Visibility = tile.Play is null ? Visibility.Collapsed : Visibility.Visible;
        if (Art.GetKey(_cover) != tile.ArtKey) Art.SetKey(_cover, tile.ArtKey);
    }

    private void OnContextRequested(UIElement sender, ContextRequestedEventArgs args)
    {
        if (DataContext is not Tile { Menu: { } build }) return;
        var menu = new MenuFlyout();
        build(menu);
        Actions.Show(menu, this, args.TryGetPosition(this, out var point) ? point : null);
        args.Handled = true;
    }
}
