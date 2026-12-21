using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Shapes;

namespace Kopuz.Controls;

/// <summary>The full-window player: the cover over its own blurred wash, the song, visualizer, and lyrics, queue, or plugins beside it.</summary>
public sealed partial class NowPlayingView : UserControl
{
    private const int VisualizerBars = 24;
    private static string _side = "Lyrics";
    private bool _choosing;
    private bool _ambient;
    private bool _visualizer;
    private readonly Rectangle[] _bars = new Rectangle[VisualizerBars];
    private readonly DispatcherQueueTimer _vizTimer;
    private double _vizPhase;

    public NowPlayingView()
    {
        InitializeComponent();
        Queue.HeaderVisible = false;
        BuildVisualizer();
        _vizTimer = DispatcherQueue.CreateTimer();
        _vizTimer.Interval = TimeSpan.FromMilliseconds(33);
        _vizTimer.Tick += (_, _) => StepVisualizer();
        Loaded += (_, _) =>
        {
            Session.Daemon.TrackChanged += Update;
            Session.FavoritesChanged += UpdateFavorite;
            Session.ConfigChanged += Update;
            Update();
            ApplySide();
        };
        Unloaded += (_, _) =>
        {
            _vizTimer.Stop();
            Session.Daemon.TrackChanged -= Update;
            Session.FavoritesChanged -= UpdateFavorite;
            Session.ConfigChanged -= Update;
        };
        SizeChanged += (_, args) => ApplySize(args.NewSize);
        KeyDown += OnKeyDown;
    }

    private void BuildVisualizer()
    {
        VisualizerHost.ColumnSpacing = 4;
        for (var i = 0; i < VisualizerBars; i++)
        {
            VisualizerHost.ColumnDefinitions.Add(new ColumnDefinition());
            var bar = new Rectangle
            {
                Height = 4,
                RadiusX = 2,
                RadiusY = 2,
                VerticalAlignment = VerticalAlignment.Bottom,
                Fill = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush"),
                Opacity = 0.85,
            };
            Grid.SetColumn(bar, i);
            VisualizerHost.Children.Add(bar);
            _bars[i] = bar;
        }
    }

    private void StepVisualizer()
    {
        if (!_visualizer || Visibility != Visibility.Visible) return;
        var playing = Session.Daemon.Playing;
        _vizPhase += playing ? 0.24 : 0.04;
        for (var i = 0; i < VisualizerBars; i++)
        {
            var target = playing
                ? 6 + 28 * Math.Abs(Math.Sin(_vizPhase * (0.7 + (i % 5) * 0.18) + i * 0.55) * Math.Cos(_vizPhase * 0.41 + i * 0.27))
                : 4;
            _bars[i].Height = _bars[i].Height * 0.55 + target * 0.45;
        }
    }

    private bool _active;
    private int _activationGeneration;

    public void Activate()
    {
        _active = true;
        _activationGeneration++;
        ApplySide();
        Lyrics.Active = _side == "Lyrics";
        if (_visualizer) _vizTimer.Start();
        UpdateFullscreenIcon();
        _ = LoadPluginPanelsAsync();
        Focus(FocusState.Programmatic);
    }

    public void Deactivate()
    {
        _active = false;
        _activationGeneration++;
        _vizTimer.Stop();
        Lyrics.Active = false;
        Queue.Show(SidePane.None);
        if (Session.Window.AppWindow.Presenter.Kind == AppWindowPresenterKind.FullScreen)
            Session.Window.AppWindow.SetPresenter(AppWindowPresenterKind.Default);
    }

    private void Update()
    {
        var track = Session.Daemon.Track;
        TitleText.Text = track?.Title ?? WireText.T("Nothing playing");
        UpdateFullscreenIcon();
        ArtistText.Text = track?.Artist ?? "";
        AlbumText.Text = track?.Album ?? "";
        ArtistLink.IsEnabled = track?.Credits.Any(credit => credit.HasKey) == true;
        AlbumLink.Visibility = !_ambient && track?.Album.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        AlbumLink.IsEnabled = track?.AlbumId.Length > 0;
        QualityText.Text = Quality(track);
        var key = Art.For(track);
        Art.SetKey(Cover, key);
        ApplyBackground(key);
        UpdateFavorite();
        if (_active) _ = LoadPluginPanelsAsync();
    }

    private async Task LoadPluginPanelsAsync()
    {
        if (!_active) return;
        var generation = _activationGeneration;
        var key = Session.Daemon.Track?.Key;
        var count = await PluginPanels.PopulateAsync(PluginsHost, PanelPlace.NowPlaying, key is not null ? new RenderPluginPanelRequest { TrackKey = key } : null);
        // A newer track's load or a deactivation superseded this visit.
        if (!_active || generation != _activationGeneration || count == PluginPanels.Superseded) return;
        PluginsTab.Visibility = count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (count == 0 && _side == "Plugins")
        {
            _side = "Lyrics";
            ApplySide();
        }
    }

    /// <summary>The cover, a picture of the user's own, or nothing behind the player, darkened as the settings say.</summary>
    private void ApplyBackground(string? key)
    {
        var config = Session.Config;
        var custom = config?.CustomBackgroundPath is { Length: > 0 } path && File.Exists(path) ? path : null;
        if (custom is not null)
        {
            Art.SetKey(Backdrop, null);
            Backdrop.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri(custom)) { DecodePixelWidth = 1280 };
        }
        else
        {
            if (Art.GetKey(Backdrop) is null) Backdrop.Source = null;
            Art.SetKey(Backdrop, config?.CoverArtBackground != false ? key : null);
        }
        Darken.Opacity = Math.Clamp((config?.CoverArtDarkening ?? 0) / 100.0, 0, 0.95);
    }

    private static string Quality(TrackInfo? track)
    {
        if (track is null) return "";
        var format = track.HasFormat ? track.Format : null;
        var depth = track.BitDepth > 0 ? $"{track.BitDepth}-bit" : null;
        var rate = track.Khz > 0 ? $"{track.Khz / 1000.0:0.#} kHz" : null;
        var bitrate = track.BitDepth == 0 && track.Bitrate > 0 ? $"{track.Bitrate} kbps" : null;
        return Format.Join(format, depth, rate, bitrate);
    }

    private void UpdateFavorite()
    {
        var track = Session.Daemon.Track;
        var favorite = track is not null && Session.IsFavorite(track.Key);
        FavoriteButton.Visibility = Session.FavoritesKnown ? Visibility.Visible : Visibility.Collapsed;
        FavoriteButton.IsChecked = favorite;
        var label = WireText.T(favorite ? "Remove from favorites" : "Add to favorites");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(FavoriteButton, label);
        ToolTipService.SetToolTip(FavoriteButton, label);
        FavoriteGlyph.Glyph = favorite ? "" : "";
    }

    private void ApplySize(Windows.Foundation.Size size)
    {
        var wide = size.Width >= 960;
        SideColumn.Width = wide && _side != "None" ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
        SideHost.Visibility = wide && _side != "None" ? Visibility.Visible : Visibility.Collapsed;
        SideTabs.Visibility = wide ? Visibility.Visible : Visibility.Collapsed;
        var room = Math.Min(wide && _side != "None" ? size.Width / 2 - 80 : size.Width - 96, size.Height - 330);
        var cover = Math.Clamp(room, 160, 520);
        CoverFrame.Width = CoverFrame.Height = cover;
        ArtStack.MaxWidth = Math.Max(cover, 320);
    }

    private void ApplySide()
    {
        _choosing = true;
        SideTabs.SelectedItem = _side switch
        {
            "Queue" => QueueTab,
            "Plugins" => PluginsTab,
            "None" => NoneTab,
            _ => LyricsTab,
        };
        _choosing = false;
        Lyrics.Visibility = _side == "Lyrics" ? Visibility.Visible : Visibility.Collapsed;
        Queue.Visibility = _side == "Queue" ? Visibility.Visible : Visibility.Collapsed;
        PluginsScroll.Visibility = _side == "Plugins" ? Visibility.Visible : Visibility.Collapsed;
        Lyrics.Active = _active && _side == "Lyrics";
        Queue.Show(_active && _side == "Queue" ? SidePane.Queue : SidePane.None);
        ApplySize(new Windows.Foundation.Size(ActualWidth, ActualHeight));
    }

    private void OnToggleVisualizer(object sender, RoutedEventArgs args)
    {
        _visualizer = VisualizerToggle.IsChecked == true;
        VisualizerHost.Visibility = _visualizer ? Visibility.Visible : Visibility.Collapsed;
        if (_visualizer) _vizTimer.Start();
        else _vizTimer.Stop();
    }

    private void OnToggleAmbient(object sender, RoutedEventArgs args)
    {
        _ambient = AmbientToggle.IsChecked == true;
        AlbumLink.Visibility = !_ambient && Session.Daemon.Track?.Album.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        QualityText.Visibility = _ambient ? Visibility.Collapsed : Visibility.Visible;
        if (_ambient && _side != "None")
        {
            _side = "None";
            ApplySide();
        }
    }

    private void OnToggleFullscreen(object sender, RoutedEventArgs args)
    {
        var window = Session.Window.AppWindow;
        var full = window.Presenter.Kind == AppWindowPresenterKind.FullScreen;
        window.SetPresenter(full ? AppWindowPresenterKind.Default : AppWindowPresenterKind.FullScreen);
        UpdateFullscreenIcon();
    }

    private void UpdateFullscreenIcon()
    {
        var full = Session.Window.AppWindow.Presenter.Kind == AppWindowPresenterKind.FullScreen;
        FullscreenGlyph.Glyph = full ? "\uE73F" : "\uE740";
        var fullscreenLabel = WireText.T(full ? "Exit fullscreen (F11)" : "Fullscreen (F11)");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(FullscreenButton, fullscreenLabel);
        ToolTipService.SetToolTip(FullscreenButton, fullscreenLabel);
    }

    private void OnSideChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_choosing || sender.SelectedItem?.Tag is not string tag) return;
        _side = tag;
        ApplySide();
    }

    private void OnMoreOpening(object? sender, object args) => Actions.PlayingMenu(MoreMenu);

    private void OnClose(object sender, RoutedEventArgs args) => Session.Window.ShowNowPlaying(false);

    private void OnKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == Windows.System.VirtualKey.F11)
        {
            OnToggleFullscreen(sender, args);
            args.Handled = true;
            return;
        }
        if (args.Key != Windows.System.VirtualKey.Escape) return;
        Session.Window.ShowNowPlaying(false);
        args.Handled = true;
    }

    private void OnFavorite(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track is { } track) Session.SetFavorite(track.Key, !Session.IsFavorite(track.Key));
    }

    private void OnArtist(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track?.Credits.FirstOrDefault(credit => credit.HasKey) is not { } credit) return;
        Session.Window.ShowNowPlaying(false);
        Session.Navigate(typeof(Pages.ArtistPage), new ArtistInfo { Key = credit.Key, Name = credit.Name });
    }

    private void OnAlbum(object sender, RoutedEventArgs args)
    {
        if (Session.Daemon.Track?.AlbumId is not { Length: > 0 } album) return;
        Session.Window.ShowNowPlaying(false);
        Session.Navigate(typeof(Pages.DetailPage), new Detail.Album(album));
    }
}
