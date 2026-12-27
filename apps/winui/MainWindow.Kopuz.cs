using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Kopuz;

/// <summary>
/// The two shells. Windows: the navigation pane on Mica with search in the title bar. Kopuz: the GPUI app's layout,
/// a top bar of section tabs, search and tools over the page, with its playlists panel beside it.
/// </summary>
public sealed partial class MainWindow
{
    private static readonly string PlaylistsPanelPath = Path.Combine(App.SettingsPath, "playlists-panel");

    private static readonly (string Tag, string Label, string Glyph)[] KopuzSections =
    [
        ("Home", "Home", "\uE80F"), ("Library", "Library", "\uE8F1"), ("Discover", "Discover", "\uE774"), ("Radio", "Radio", "\uEC05"), ("Favorites", "Favorites", "\uEB51"),
    ];

    private static readonly (string Tag, string Label)[] Facets =
    [
        ("Songs", "Songs"), ("Albums", "Albums"), ("Artists", "Artists"), ("Playlists", "Playlists"), ("Genres", "Genres"),
    ];

    private readonly Dictionary<string, Button> _kopuzTabs = new();
    private readonly Dictionary<string, TextBlock> _kopuzTabLabels = new();
    private readonly Dictionary<string, Button> _facets = new();
    private bool _shellBuilt;
    private Look? _shell;

    private bool? _playlistsPanelOpen;

    /// <summary>Read from disk once; the choice holds for the session even when saving it fails.</summary>
    private bool PlaylistsPanelOpen
    {
        get
        {
            if (_playlistsPanelOpen is { } open) return open;
            try { _playlistsPanelOpen = File.ReadAllText(PlaylistsPanelPath).Trim() != "closed"; }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException) { _playlistsPanelOpen = true; }
            return _playlistsPanelOpen.Value;
        }
        set
        {
            _playlistsPanelOpen = value;
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(PlaylistsPanelPath)!);
                File.WriteAllText(PlaylistsPanelPath, value ? "open" : "closed");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
            }
        }
    }

    private Button Pill(string label, string? glyph, Action click, out TextBlock text)
    {
        var content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (glyph is not null) content.Children.Add(new FontIcon { Glyph = glyph, FontSize = 14 });
        text = new TextBlock { Text = label, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        content.Children.Add(text);
        var button = new Button
        {
            Content = content, Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(12, 7, 12, 7),
            CornerRadius = new CornerRadius(8),
        };
        AutomationProperties.SetName(button, label);
        ToolTipService.SetToolTip(button, label);
        button.Click += (_, _) => click();
        return button;
    }

    private void BuildKopuzShell()
    {
        if (_shellBuilt) return;
        _shellBuilt = true;
        foreach (var (tag, label, glyph) in KopuzSections)
        {
            var button = Pill(label, glyph, () => NavigateTo(tag == "Library" ? "Songs" : tag), out var text);
            _kopuzTabs[tag] = button;
            _kopuzTabLabels[tag] = text;
            KopuzTabs.Children.Add(button);
        }
        foreach (var (tag, label) in Facets)
        {
            var button = Pill(label, null, () => NavigateTo(tag), out _);
            button.Padding = new Thickness(14, 5, 14, 5);
            button.CornerRadius = new CornerRadius(16);
            _facets[tag] = button;
            LibraryFacets.Children.Add(button);
        }
        Session.PlaylistsChanged += UpdatePlaylistsPanel;
        Session.SourceChanged += OnKopuzSourceChanged;
    }

    private void OnKopuzSourceChanged() => UpdateKopuzChrome((ContentFrame.Content as KopuzPage)?.Section);

    private void UpdateKopuzTopBarDensity(double width)
    {
        if (_look != Look.Kopuz || !_shellBuilt || width <= 0) return;
        var compact = width < 1040;
        foreach (var (tag, text) in _kopuzTabLabels)
            text.Visibility = compact ? Visibility.Collapsed : Visibility.Visible;
        foreach (var (_, button) in _kopuzTabs)
            button.Padding = compact ? new Thickness(8, 7, 8, 7) : new Thickness(12, 7, 12, 7);
    }

    /// <summary>Moves the search box and source switcher to whichever bar the look puts them in, and swaps the chrome around the page.</summary>
    private void ApplyShell()
    {
        if (_shell == _look)
        {
            if (_look == Look.Kopuz)
            {
                Player.ApplyLook(true);
                MiniTransport.ApplyLook(true);
                UpdateKopuzChrome((ContentFrame.Content as KopuzPage)?.Section);
            }
            return;
        }
        _shell = _look;
        var kopuz = _look == Look.Kopuz;
        if (kopuz) BuildKopuzShell();
        Move(SearchBox, kopuz ? KopuzSearchSlot : AppTitleBar, 3);
        Move(SourceButton, kopuz ? KopuzSourceSlot : AppTitleBar, 4);
        var searchShortcut = Shortcuts.Text("search");
        SearchBox.PlaceholderText = kopuz
            ? $"{WireText.T("Search songs, albums, artists")}   {(searchShortcut is { Length: > 0 } ? searchShortcut : "Ctrl+E")}"
            : WireText.T("Search songs, albums, artists");
        Nav.IsPaneVisible = !kopuz;
        var titleHeight = kopuz ? 32 : 48;
        Root.RowDefinitions[0].Height = new GridLength(titleHeight);
        AppTitleBar.Height = titleHeight;
        if (NowPlayingHost.Visibility != Visibility.Visible)
            AppWindow.TitleBar.PreferredHeightOption = kopuz ? TitleBarHeightOption.Standard : TitleBarHeightOption.Tall;
        KopuzTopBar.Visibility = kopuz ? Visibility.Visible : Visibility.Collapsed;
        if (_firstRun is null)
            BackButton.Visibility = kopuz ? Visibility.Collapsed : Visibility.Visible;
        ApplyShellBorders();
        AppTitle.HorizontalAlignment = HorizontalAlignment.Left;
        Player.ApplyLook(kopuz);
        MiniTransport.ApplyLook(kopuz);
        UpdatePlaylistsPanel();
        UpdateKopuzChrome((ContentFrame.Content as KopuzPage)?.Section);
        UpdateKopuzTopBarDensity(Root.ActualWidth);
        UpdateDragRegions();
    }

    private void Move(FrameworkElement element, Panel target, int column)
    {
        foreach (var holder in new Panel[] { AppTitleBar, KopuzSearchSlot, KopuzSourceSlot })
        {
            if (ReferenceEquals(holder, target)) continue;
            for (var at = holder.Children.Count - 1; at >= 0; at--)
                if (ReferenceEquals(holder.Children[at], element)) holder.Children.RemoveAt(at);
        }
        if (!target.Children.Any(child => ReferenceEquals(child, element))) target.Children.Add(element);
        Grid.SetColumn(element, ReferenceEquals(target, AppTitleBar) ? column : 0);
    }

    private void UpdateKopuzChrome(string? section)
    {
        if (_look != Look.Kopuz || !_shellBuilt) return;
        var library = section is "Songs" or "Albums" or "Artists" or "Playlists" or "Genres" || section?.StartsWith("playlist:", StringComparison.Ordinal) == true;
        var active = library ? "Library" : section;
        var lit = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush");
        var primary = global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush");
        var muted = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush");
        var showDiscover = Session.Capabilities.Discover || Session.Capabilities.CompletePlayHistory;
        foreach (var (tag, button) in _kopuzTabs)
        {
            var on = tag == active;
            button.Background = on ? lit : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            button.Foreground = on ? primary : muted;
            button.BorderThickness = on && global::Kopuz.Theme.HighContrast ? new Thickness(1) : new Thickness(0);
            button.BorderBrush = on && global::Kopuz.Theme.HighContrast ? primary : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            AutomationProperties.SetItemStatus(button, on ? "Selected" : "");
            button.Visibility = tag != "Discover" || showDiscover ? Visibility.Visible : Visibility.Collapsed;
        }
        LibraryFacets.Visibility = section is "Songs" or "Albums" or "Artists" or "Playlists" or "Genres" ? Visibility.Visible : Visibility.Collapsed;
        var accent = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush");
        var onAccent = global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush");
        foreach (var (tag, button) in _facets)
        {
            var on = tag == section;
            button.Background = on ? accent : lit;
            button.Foreground = on ? onAccent : primary;
            button.Resources["ButtonBackgroundPointerOver"] = on ? accent : lit;
            button.Resources["ButtonForegroundPointerOver"] = on ? onAccent : primary;
            AutomationProperties.SetItemStatus(button, on ? "Selected" : "");
            button.Visibility = tag != "Genres" || Session.HasGenres ? Visibility.Visible : Visibility.Collapsed;
        }
        KopuzBack.IsEnabled = ContentFrame.CanGoBack;
        KopuzForward.IsEnabled = ContentFrame.CanGoForward;
        KopuzActivityBadge.Visibility = ActivityBadge.Visibility;
        KopuzActivityBadge.Value = ActivityBadge.Value;
    }

    private void UpdatePlaylistsPanel()
    {
        var open = _look == Look.Kopuz && PlaylistsPanelOpen;
        PlaylistsPanel.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        LibraryColumn.Width = open ? new GridLength(260) : new GridLength(0);
        KopuzPlaylistsToggle.IsChecked = open;
        if (!open) return;
        var currentPlaylist = (ContentFrame.Content as KopuzPage)?.Section is { } sec && sec.StartsWith("playlist:", StringComparison.Ordinal)
            ? sec["playlist:".Length..] : null;
        PlaylistsList.ItemsSource = Session.Playlists.Playlists.Select(playlist => new Tile
        {
            Title = playlist.Name,
            Subtitle = playlist.Id == currentPlaylist ? $"● {playlist.TrackKeys.Count}" : playlist.TrackKeys.Count.ToString(),
            Value = playlist,
            Open = () => Navigate(typeof(DetailPage), new Detail.Playlist(playlist.Id)),
            Menu = menu => Actions.PlaylistMenu(menu, playlist),
        }).ToList();
        PanelNewPlaylist.Visibility = Session.CanEditPlaylists ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnPanelPlaylist(object sender, ItemClickEventArgs args) => (args.ClickedItem as Tile)?.Open?.Invoke();

    private void OnPanelPlaylistContext(UIElement sender, ContextRequestedEventArgs args)
    {
        if (sender is not FrameworkElement element || element.DataContext is not Tile { Menu: { } fill }) return;
        var menu = new MenuFlyout();
        fill(menu);
        Actions.Show(menu, element, args.TryGetPosition(element, out var point) ? point : null);
        args.Handled = true;
    }

    private void OnPanelNewPlaylist(object sender, RoutedEventArgs args) => _ = NewPlaylistAsync();

    private void OnKopuzPlaylists(object sender, RoutedEventArgs args)
    {
        PlaylistsPanelOpen = KopuzPlaylistsToggle.IsChecked == true;
        UpdatePlaylistsPanel();
    }

    private void OnKopuzPlaylistsClose(object sender, RoutedEventArgs args)
    {
        PlaylistsPanelOpen = false;
        UpdatePlaylistsPanel();
        KopuzPlaylistsToggle.Focus(FocusState.Programmatic);
    }

    private void OnForward(object sender, RoutedEventArgs args) => GoForward();

    private void OnKopuzActivity(object sender, RoutedEventArgs args) => NavigateTo("Activity");

    private void OnKopuzDownloader(object sender, RoutedEventArgs args) => NavigateTo("Downloader");

    private void OnKopuzHub(object sender, RoutedEventArgs args) => NavigateTo("Hub");

    private void OnKopuzSettings(object sender, RoutedEventArgs args) => NavigateTo("Settings");
}
