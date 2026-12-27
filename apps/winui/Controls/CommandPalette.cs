using System.Numerics;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Kopuz.Controls;

/// <summary>One row of the palette: what it shows, and what picking it does.</summary>
internal sealed record PaletteItem(string Title, string Glyph, Action Run)
{
    public string? Subtitle { get; init; }
    public string? ArtKey { get; init; }
    public bool Round { get; init; }
    /// <summary>The shortcut that does the same, shown at the row's end.</summary>
    public string? Hint { get; init; }
    /// <summary>Set for commands and places, so the palette can offer them again under Recent.</summary>
    public string? Id { get; init; }
    /// <summary>Picking the row types this into the box instead of running anything.</summary>
    public string? Fill { get; init; }
}

internal sealed record PaletteSection(string Title, IReadOnlyList<PaletteItem> Items);

/// <summary>Ctrl+K: one box over the window for commands, places and the library, as in the GPUI app.</summary>
internal sealed class CommandPalette : Grid
{
    private const double PanelWidth = 620;

    private readonly TextBox _input;
    private readonly ProgressBar _busy;
    private readonly StackPanel _list;
    private readonly ScrollViewer _scroll;
    private readonly Rectangle _scrim;
    private readonly Border _panel;
    private readonly Border _divider;
    private readonly List<(PaletteItem Item, Border Row)> _rows = [];
    private readonly DispatcherQueueTimer _debounce;
    private CancellationTokenSource? _search;
    private UIElement? _focusBefore;
    private Windows.Foundation.Point? _lastPointerPos;
    private int _selected;

    public CommandPalette()
    {
        Visibility = Visibility.Collapsed;
        Canvas.SetZIndex(this, 20);
        TabFocusNavigation = KeyboardNavigationMode.Cycle;

        _scrim = new Rectangle { Fill = global::Kopuz.Theme.Brush("SmokeFillColorDefaultBrush") };
        _scrim.Tapped += (_, _) => Close();
        Children.Add(_scrim);

        _input = new TextBox
        {
            PlaceholderText = WireText.T("Search, or type > for commands, @ artists, # albums, : playlists"),
            BorderThickness = new Thickness(0), FontSize = 16, Padding = new Thickness(12, 10, 12, 10),
            IsSpellCheckEnabled = false,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_input, WireText.T("Command palette"));
        _input.TextChanged += (_, _) => Refresh();
        _input.PreviewKeyDown += OnInputKey;

        _busy = new ProgressBar { IsIndeterminate = false, Visibility = Visibility.Collapsed, Margin = new Thickness(12, 0, 12, 0) };
        _list = new StackPanel { Padding = new Thickness(6, 2, 6, 6) };
        _scroll = new ScrollViewer { Content = _list, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };

        var footer = new TextBlock
        {
            Text = $"↑↓ {WireText.T("Move")}   Enter {WireText.T("Open")}   Esc {WireText.T("Close")}   " +
                $">  {WireText.T("Commands")}   @ {WireText.T("Artists")}   # {WireText.T("Albums")}   : {WireText.T("Playlists")}",
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Margin = new Thickness(14, 8, 14, 8),
            TextTrimming = TextTrimming.CharacterEllipsis,
        };

        var layout = new Grid();
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _divider = new Border { BorderThickness = new Thickness(0, 1, 0, 0) };
        SetRow(_busy, 1);
        SetRow(_scroll, 2);
        SetRow(_divider, 3);
        _divider.Child = footer;
        layout.Children.Add(_input);
        layout.Children.Add(_busy);
        layout.Children.Add(_scroll);
        layout.Children.Add(_divider);

        var shadow = new ThemeShadow();
        shadow.Receivers.Add(_scrim);
        _panel = new Border
        {
            Child = layout, Width = PanelWidth, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top,
            CornerRadius = new CornerRadius(8), BorderThickness = new Thickness(1),
            Shadow = shadow, Translation = new Vector3(0, 0, 32),
            TabFocusNavigation = KeyboardNavigationMode.Cycle,
        };
        Children.Add(_panel);

        _debounce = DispatcherQueue.CreateTimer();
        _debounce.Interval = TimeSpan.FromMilliseconds(150);
        _debounce.IsRepeating = false;
        _debounce.Tick += (_, _) => _ = SearchAsync();
        SizeChanged += (_, _) => Place();
        Loaded += (_, _) => global::Kopuz.Theme.Changed += ApplyThemeBrushes;
        Unloaded += (_, _) => global::Kopuz.Theme.Changed -= ApplyThemeBrushes;
    }

    private void ApplyThemeBrushes()
    {
        _scrim.Fill = global::Kopuz.Theme.Brush("SmokeFillColorDefaultBrush");
        _panel.Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorTertiaryBrush");
        _panel.BorderBrush = global::Kopuz.Theme.Brush("SurfaceStrokeColorDefaultBrush");
        _divider.BorderBrush = global::Kopuz.Theme.Brush("DividerStrokeColorDefaultBrush");
    }

    /// <summary>What shows at once for the typed text.</summary>
    public Func<string, IReadOnlyList<PaletteSection>>? Immediate { get; set; }

    /// <summary>The fuller list once the daemon answers, or null when the typed text needs no lookup.</summary>
    public Func<string, CancellationToken, Task<IReadOnlyList<PaletteSection>>?>? Search { get; set; }

    /// <summary>A row was picked, with the text that was in the box.</summary>
    public event Action<PaletteItem, string>? Picked;

    public bool IsOpen => Visibility == Visibility.Visible;

    public void Open()
    {
        if (IsOpen)
        {
            _input.Focus(FocusState.Keyboard);
            return;
        }
        _focusBefore = XamlRoot is null ? null : FocusManager.GetFocusedElement(XamlRoot) as UIElement;
        _lastPointerPos = null;
        ApplyThemeBrushes();
        Visibility = Visibility.Visible;
        Place();
        if (_input.Text.Length > 0) _input.Text = "";
        else Refresh();
        _input.Focus(FocusState.Keyboard);
    }

    public void Close(bool restoreFocus = true)
    {
        if (!IsOpen) return;
        _debounce.Stop();
        _search?.Cancel();
        _busy.IsIndeterminate = false;
        _busy.Visibility = Visibility.Collapsed;
        Visibility = Visibility.Collapsed;
        if (restoreFocus && _focusBefore is { XamlRoot: not null } before) before.Focus(FocusState.Programmatic);
        _focusBefore = null;
    }

    private void Place()
    {
        if (!IsOpen || ActualHeight <= 0) return;
        _panel.Margin = new Thickness(0, Math.Max(48, ActualHeight * .15), 0, 0);
        _panel.Width = Math.Min(PanelWidth, Math.Max(240, ActualWidth - 32));
        _scroll.MaxHeight = Math.Max(160, ActualHeight * .6);
    }

    private void Refresh()
    {
        _debounce.Stop();
        _search?.Cancel();
        _busy.IsIndeterminate = false;
        _busy.Visibility = Visibility.Collapsed;
        Show(Immediate?.Invoke(_input.Text) ?? [], keep: false);
        _debounce.Start();
    }

    private async Task SearchAsync()
    {
        if (!IsOpen || Search is null) return;
        var typed = _input.Text;
        var request = new CancellationTokenSource();
        _search = request;
        try
        {
            var pending = Search(typed, request.Token);
            if (pending is null) return;
            _busy.IsIndeterminate = true;
            _busy.Visibility = Visibility.Visible;
            var sections = await pending;
            if (!request.IsCancellationRequested && IsOpen && typed == _input.Text) Show(sections, keep: true);
        }
        catch (OperationCanceledException)
        {
        }
        catch (Grpc.Core.RpcException) when (request.IsCancellationRequested)
        {
        }
        finally
        {
            if (ReferenceEquals(_search, request))
            {
                _search = null;
                _busy.IsIndeterminate = false;
                _busy.Visibility = Visibility.Collapsed;
            }
            request.Dispose();
        }
    }

    private string CurrentHighlightTerm()
    {
        var trimmed = _input.Text.TrimStart();
        if (trimmed.Length > 0 && trimmed[0] is '>' or '@' or '#' or ':') return trimmed[1..].Trim();
        return trimmed.Trim();
    }

    /// <summary>Draws the sections; with <paramref name="keep"/>, the highlight stays on the row it was on when that row is still there.</summary>
    private void Show(IReadOnlyList<PaletteSection> sections, bool keep)
    {
        var was = keep && _selected < _rows.Count ? _rows[_selected].Item : null;
        if (was?.Id == "search-fallback") was = null;
        var highlight = CurrentHighlightTerm();
        _list.Children.Clear();
        _rows.Clear();
        foreach (var section in sections)
        {
            if (section.Items.Count == 0) continue;
            _list.Children.Add(new TextBlock
            {
                Text = WireText.T(section.Title), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), Margin = new Thickness(10, 10, 0, 4),
            });
            foreach (var item in section.Items) _list.Children.Add(Row(item, highlight));
        }
        if (_rows.Count == 0)
            _list.Children.Add(new TextBlock
            {
                Text = WireText.T(_input.Text.Trim().Length == 0 ? "Nothing to show yet." : "No matches."),
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), Margin = new Thickness(10, 14, 10, 14),
            });
        var again = was is null ? -1 : _rows.FindIndex(row => row.Item.Title == was.Title && row.Item.Subtitle == was.Subtitle && row.Item.Glyph == was.Glyph);
        Select(Math.Max(0, again), scroll: again <= 0);
    }

    private static TextBlock BuildTitleBlock(string title, string query)
    {
        var block = new TextBlock { TextTrimming = TextTrimming.CharacterEllipsis };
        if (query.Length > 0)
        {
            var at = title.IndexOf(query, StringComparison.OrdinalIgnoreCase);
            if (at >= 0 && at + query.Length <= title.Length)
            {
                if (at > 0) block.Inlines.Add(new Run { Text = title[..at] });
                block.Inlines.Add(new Run { Text = title.Substring(at, query.Length), FontWeight = FontWeights.SemiBold });
                if (at + query.Length < title.Length) block.Inlines.Add(new Run { Text = title[(at + query.Length)..] });
                return block;
            }
        }
        block.Text = title;
        return block;
    }

    private Border Row(PaletteItem item, string highlight)
    {
        var index = _rows.Count;
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(32) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var art = new Grid();
        art.Children.Add(new FontIcon { Glyph = item.Glyph, FontSize = 14, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        if (item.ArtKey is { } key)
        {
            var image = new Image { Stretch = Stretch.UniformToFill };
            Art.SetSize(image, 64);
            Art.SetKey(image, key);
            art.Children.Add(image);
        }
        grid.Children.Add(new Border
        {
            Width = 32, Height = 32, CornerRadius = new CornerRadius(item.Round ? 16 : 4), Child = art,
            Background = item.ArtKey is null ? null : global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
        });

        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(BuildTitleBlock(item.Title, highlight));
        if (item.Subtitle is { Length: > 0 } subtitle)
            text.Children.Add(new TextBlock
            {
                Text = subtitle, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), TextTrimming = TextTrimming.CharacterEllipsis,
            });
        SetColumn(text, 1);
        grid.Children.Add(text);

        if (item.Hint is { } hint)
        {
            var keycap = new Border
            {
                Padding = new Thickness(6, 1, 6, 2), CornerRadius = new CornerRadius(4), VerticalAlignment = VerticalAlignment.Center,
                Background = global::Kopuz.Theme.Brush("ControlFillColorSecondaryBrush"),
                Child = new TextBlock
                {
                    Text = hint, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                    Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                },
            };
            SetColumn(keycap, 2);
            grid.Children.Add(keycap);
        }

        var row = new Border { Child = grid, Padding = new Thickness(8, 5, 10, 5), CornerRadius = new CornerRadius(4), Background = Transparent };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(row, Spoken(item));
        row.PointerMoved += (_, args) =>
        {
            var pos = args.GetCurrentPoint(this).Position;
            if (_lastPointerPos is { } prev && Math.Abs(pos.X - prev.X) < 1 && Math.Abs(pos.Y - prev.Y) < 1) return;
            _lastPointerPos = pos;
            if (_selected != index) Select(index, scroll: false);
        };
        row.Tapped += (_, args) =>
        {
            args.Handled = true;
            Pick(index);
        };
        _rows.Add((item, row));
        return row;
    }

    private static readonly Brush Transparent = new SolidColorBrush(Microsoft.UI.Colors.Transparent);

    private static string Spoken(PaletteItem item) =>
        string.Join(", ", new[] { item.Title, item.Subtitle, item.Hint }.Where(part => !string.IsNullOrEmpty(part)));

    private void Select(int index, bool scroll = true)
    {
        if (_selected < _rows.Count) _rows[_selected].Row.Background = Transparent;
        _selected = _rows.Count == 0 ? 0 : Math.Clamp(index, 0, _rows.Count - 1);
        if (_rows.Count == 0) return;
        var row = _rows[_selected].Row;
        row.Background = global::Kopuz.Theme.Brush("SubtleFillColorSecondaryBrush");
        // Focus stays in the search box, so a screen reader hears the highlighted row only through this.
        if (scroll) Announce($"{Spoken(_rows[_selected].Item)}, {_selected + 1} of {_rows.Count}");
        if (!scroll) return;
        if (_selected == 0) _scroll.ChangeView(null, 0, null, true);
        else row.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false, VerticalAlignmentRatio = .5 });
    }

    private void Announce(string text)
    {
        var peer = Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer.FromElement(_input)
            ?? Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer.CreatePeerForElement(_input);
        peer?.RaiseNotificationEvent(Microsoft.UI.Xaml.Automation.Peers.AutomationNotificationKind.ItemAdded,
            Microsoft.UI.Xaml.Automation.Peers.AutomationNotificationProcessing.ImportantMostRecent, text, "palette-selection");
    }

    private void Pick(int index)
    {
        if (index >= _rows.Count) return;
        var item = _rows[index].Item;
        var typed = _input.Text;
        if (item.Fill is { } fill)
        {
            _input.Text = fill;
            _input.SelectionStart = fill.Length;
            return;
        }
        Close(restoreFocus: false);
        Picked?.Invoke(item, typed);
        item.Run();
    }

    private void OnInputKey(object sender, KeyRoutedEventArgs args)
    {
        switch (args.Key)
        {
            case Windows.System.VirtualKey.Down:
                if (_rows.Count > 0) Select((_selected + 1) % _rows.Count);
                break;
            case Windows.System.VirtualKey.Up:
                if (_rows.Count > 0) Select((_selected + _rows.Count - 1) % _rows.Count);
                break;
            case Windows.System.VirtualKey.Home when _rows.Count > 0 && _input.SelectionStart == 0 && _input.SelectionLength == 0:
                Select(0);
                break;
            case Windows.System.VirtualKey.End when _rows.Count > 0 && _input.SelectionLength == 0 && _input.SelectionStart == _input.Text.Length:
                Select(_rows.Count - 1);
                break;
            case Windows.System.VirtualKey.PageDown:
                Select(_selected + 8);
                break;
            case Windows.System.VirtualKey.PageUp:
                Select(_selected - 8);
                break;
            case Windows.System.VirtualKey.Tab:
                // Trap Tab inside the palette instead of focusing controls hidden behind the scrim.
                if (_rows.Count > 0)
                {
                    var shift = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Shift)
                        .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
                    Select(shift ? (_selected + _rows.Count - 1) % _rows.Count : (_selected + 1) % _rows.Count);
                }
                break;
            case Windows.System.VirtualKey.Enter:
                Pick(_selected);
                break;
            case Windows.System.VirtualKey.Escape:
                Close();
                break;
            default:
                return;
        }
        args.Handled = true;
    }
}
