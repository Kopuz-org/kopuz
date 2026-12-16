using Kopuz.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Kopuz;

/// <summary>
/// The two shells. Windows: the navigation pane on Mica with search in the title bar. Kopuz: the GPUI app's layout,
/// a top bar of section tabs, search and tools over the page, with its playlists panel beside it.
/// </summary>
public sealed partial class MainWindow
{
    private static readonly string PlaylistsPanelPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kopuz", "WinUI", "playlists-panel");

    private static readonly (string Tag, string Label, string Glyph)[] KopuzSections =
    [
        ("Home", "Home", ""), ("Library", "Library", ""), ("Discover", "Discover", ""), ("Radio", "Radio", ""), ("Favorites", "Favorites", ""),
    ];

    private static readonly (string Tag, string Label)[] Facets =
    [
        ("Songs", "Songs"), ("Albums", "Albums"), ("Artists", "Artists"), ("Playlists", "Playlists"), ("Genres", "Genres"),
    ];

    private readonly Dictionary<string, Button> _kopuzTabs = new();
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

    private Button Pill(string label, string? glyph, Action click)
    {
        var content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (glyph is not null) content.Children.Add(new FontIcon { Glyph = glyph, FontSize = 14 });
        content.Children.Add(new TextBlock { Text = label, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        var button = new Button
        {
            Content = content, Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(12, 7, 12, 7),
            CornerRadius = new CornerRadius(8),
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, label);
        button.Click += (_, _) => click();
        return button;
    }

    private void BuildKopuzShell()
    {
        if (_shellBuilt) return;
        _shellBuilt = true;
        foreach (var (tag, label, glyph) in KopuzSections)
        {
            var button = Pill(label, glyph, () => NavigateTo(tag == "Library" ? "Songs" : tag));
            _kopuzTabs[tag] = button;
            KopuzTabs.Children.Add(button);
        }
        foreach (var (tag, label) in Facets)
        {
            var button = Pill(label, null, () => NavigateTo(tag));
            button.Padding = new Thickness(14, 5, 14, 5);
            button.CornerRadius = new CornerRadius(16);
            _facets[tag] = button;
            LibraryFacets.Children.Add(button);
        }
        Session.PlaylistsChanged += UpdatePlaylistsPanel;
        Session.SourceChanged += () => UpdateKopuzChrome((ContentFrame.Content as KopuzPage)?.Section);
    }

    /// <summary>Moves the search box and source switcher to whichever bar the look puts them in, and swaps the chrome around the page.</summary>
    private void ApplyShell()
    {
        if (_shell == _look)
        {
            // Same layout, but a new palette replaced the brushes the chrome and the play button hold.
            if (_look == Look.Kopuz)
            {
                Player.ApplyLook(true);
                UpdateKopuzChrome((ContentFrame.Content as KopuzPage)?.Section);
            }
            return;
        }
        _shell = _look;
        var kopuz = _look == Look.Kopuz;
        if (kopuz) BuildKopuzShell();
        Move(SearchBox, kopuz ? KopuzSearchSlot : AppTitleBar, 3);
        Move(SourceButton, kopuz ? KopuzSourceSlot : AppTitleBar, 4);
        SearchBox.MaxWidth = kopuz ? 520 : 520;
        SearchBox.PlaceholderText = kopuz ? "Search for artists, albums or tracks…   Ctrl+E" : "Search songs, albums, artists";
        Nav.IsPaneVisible = !kopuz;
        Root.RowDefinitions[0].Height = new GridLength(kopuz ? 36 : 48);
        AppTitleBar.Height = kopuz ? 36 : 48;
        KopuzTopBar.Visibility = kopuz ? Visibility.Visible : Visibility.Collapsed;
        BackButton.Visibility = kopuz ? Visibility.Collapsed : Visibility.Visible;
        FrameHost.CornerRadius = kopuz ? new CornerRadius(0) : new CornerRadius(8, 0, 0, 0);
        FrameHost.BorderThickness = kopuz ? new Thickness(0) : new Thickness(1, 1, 0, 0);
        AppTitle.HorizontalAlignment = HorizontalAlignment.Left;
        Player.ApplyLook(kopuz);
        UpdatePlaylistsPanel();
        UpdateKopuzChrome((ContentFrame.Content as KopuzPage)?.Section);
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
        foreach (var (tag, button) in _kopuzTabs)
        {
            var on = tag == active;
            button.Background = on ? lit : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            button.Foreground = on ? primary : muted;
            button.Visibility = tag != "Discover" || Session.Capabilities.Discover ? Visibility.Visible : Visibility.Collapsed;
        }
        LibraryFacets.Visibility = section is "Songs" or "Albums" or "Artists" or "Playlists" or "Genres" ? Visibility.Visible : Visibility.Collapsed;
        foreach (var (tag, button) in _facets)
        {
            var on = tag == section;
            button.Background = on ? global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush") : lit;
            button.Foreground = on ? global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush") : primary;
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
        PlaylistsList.ItemsSource = Session.Playlists.Playlists.Select(playlist => new Tile
        {
            Title = playlist.Name, Subtitle = playlist.TrackKeys.Count.ToString(), Value = playlist,
            Open = () => Navigate(typeof(DetailPage), new Detail.Playlist(playlist.Id)),
        }).ToList();
        PanelNewPlaylist.Visibility = Session.CanEditPlaylists ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnPanelPlaylist(object sender, ItemClickEventArgs args) => (args.ClickedItem as Tile)?.Open?.Invoke();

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
    }

    private void OnForward(object sender, RoutedEventArgs args)
    {
        if (ContentFrame.CanGoForward) ContentFrame.GoForward();
    }

    private void OnKopuzActivity(object sender, RoutedEventArgs args) => NavigateTo("Activity");

    private void OnKopuzDownloader(object sender, RoutedEventArgs args) => NavigateTo("Downloader");

    private void OnKopuzSettings(object sender, RoutedEventArgs args) => NavigateTo("Settings");
}
