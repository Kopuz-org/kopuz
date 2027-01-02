using Grpc.Core;
using Kopuz.V1;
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
    private const double VisualizerMaxHeight = 36.0;
    private static string _side = "Lyrics";
    private string _preAmbientSide = "Lyrics";
    private bool _choosing;
    private bool _ambient;
    private bool _visualizer;
    private bool _windowVisible = true;
    private readonly Rectangle[] _bars = new Rectangle[VisualizerBars];
    private readonly Microsoft.UI.Xaml.Media.ScaleTransform[] _barScales = new Microsoft.UI.Xaml.Media.ScaleTransform[VisualizerBars];
    private readonly double[] _barHeights = new double[VisualizerBars];
    private CancellationTokenSource? _vizCts;

    public NowPlayingView()
    {
        InitializeComponent();
        Queue.HeaderVisible = false;
        BottomTransport.Active = false;
        BuildVisualizer();
        Loaded += (_, _) =>
        {
            Session.Daemon.TrackChanged += Update;
            Session.Daemon.StateChanged += SyncVisualizerTimer;
            Session.FavoritesChanged += UpdateFavorite;
            Session.ConfigChanged += Update;
            Session.PluginsChanged += OnPluginsChanged;
            global::Kopuz.Theme.Changed += OnThemeChanged;
            Update();
            ApplySide();
        };
        Unloaded += (_, _) =>
        {
            StopVisualizerStream();
            Session.Daemon.TrackChanged -= Update;
            Session.Daemon.StateChanged -= SyncVisualizerTimer;
            Session.FavoritesChanged -= UpdateFavorite;
            Session.ConfigChanged -= Update;
            Session.PluginsChanged -= OnPluginsChanged;
            global::Kopuz.Theme.Changed -= OnThemeChanged;
        };
        SizeChanged += (_, args) => ApplySize(args.NewSize);
        KeyDown += OnKeyDown;
    }

    private void BuildVisualizer()
    {
        VisualizerHost.ColumnSpacing = 4;
        var fill = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush", dark: true);
        for (var i = 0; i < VisualizerBars; i++)
        {
            VisualizerHost.ColumnDefinitions.Add(new ColumnDefinition());
            var scale = new Microsoft.UI.Xaml.Media.ScaleTransform { ScaleY = 4.0 / VisualizerMaxHeight };
            var bar = new Rectangle
            {
                Height = VisualizerMaxHeight,
                RadiusX = 2,
                RadiusY = 2,
                VerticalAlignment = VerticalAlignment.Bottom,
                RenderTransformOrigin = new Windows.Foundation.Point(0.5, 1.0),
                RenderTransform = scale,
                Fill = fill,
                Opacity = 0.85,
            };
            Grid.SetColumn(bar, i);
            VisualizerHost.Children.Add(bar);
            _bars[i] = bar;
            _barScales[i] = scale;
            _barHeights[i] = 4.0;
        }
    }

    private void OnThemeChanged()
    {
        var fill = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush", dark: true);
        foreach (var bar in _bars) bar.Fill = fill;
        ApplyHighContrast();
        SyncVisualizerTimer();
    }

    private void ApplyHighContrast()
    {
        var hc = global::Kopuz.Theme.HighContrast;
        RequestedTheme = hc ? ElementTheme.Default : ElementTheme.Dark;
        Backdrop.Visibility = BackdropAcrylic.Visibility = BackdropScrim.Visibility = Darken.Visibility =
            hc ? Visibility.Collapsed : Visibility.Visible;
        Root.Background = hc
            ? global::Kopuz.Theme.Brush("ApplicationPageBackgroundThemeBrush")
            : new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(255, 11, 11, 11));
    }

    private void SyncVisualizerTimer()
    {
        var shouldRun = _active && _windowVisible && _visualizer && Session.Daemon.Connected && Session.Daemon.Playing && !global::Kopuz.Theme.ReduceAnimations;
        if (shouldRun)
        {
            if (_vizCts is null) StartVisualizerStream();
        }
        else
        {
            StopVisualizerStream();
            if (_visualizer) ResetVisualizerBars();
        }
    }

    private void ResetVisualizerBars()
    {
        for (var i = 0; i < VisualizerBars; i++)
        {
            _barHeights[i] = 4.0;
            _barScales[i].ScaleY = 4.0 / VisualizerMaxHeight;
        }
    }

    private void StopVisualizerStream()
    {
        var cts = Interlocked.Exchange(ref _vizCts, null);
        if (cts is null) return;
        try { cts.Cancel(); } catch (ObjectDisposedException) { }
        cts.Dispose();
    }

    private void StartVisualizerStream()
    {
        var cts = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
        _vizCts = cts;
        _ = RunVisualizerStreamAsync(cts);
    }

    private async Task RunVisualizerStreamAsync(CancellationTokenSource cts)
    {
        var token = cts.Token;
        try
        {
            while (!token.IsCancellationRequested)
            {
                try
                {
                    using var call = Session.Daemon.Api.WatchSpectrum(
                        new WatchSpectrumRequest { Bands = VisualizerBars, Fps = 30 },
                        cancellationToken: token);
                    await foreach (var frame in call.ResponseStream.ReadAllAsync(token))
                    {
                        if (token.IsCancellationRequested || !_visualizer || !_active || !_windowVisible || Visibility != Visibility.Visible)
                            return;
                        ApplySpectrumFrame(frame);
                    }
                }
                catch (RpcException) when (!token.IsCancellationRequested)
                {
                }
                if (_visualizer) ResetVisualizerBars();
                if (!_visualizer || !_active || !_windowVisible || !Session.Daemon.Connected || !Session.Daemon.Playing)
                    break;
                await Task.Delay(1000, token);
            }
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
        }
        finally
        {
            if (ReferenceEquals(_vizCts, cts))
            {
                _vizCts = null;
                cts.Dispose();
            }
            if (_visualizer) ResetVisualizerBars();
        }
    }

    private void ApplySpectrumFrame(SpectrumFrame frame)
    {
        if (!frame.Active || frame.Bands.Count == 0)
        {
            ResetVisualizerBars();
            return;
        }
        var count = frame.Bands.Count;
        for (var i = 0; i < VisualizerBars; i++)
        {
            var raw = i < count ? frame.Bands[i] : 0f;
            var level = float.IsFinite(raw) ? Math.Clamp(raw, 0f, 1f) : 0f;
            var target = 4.0 + (VisualizerMaxHeight - 4.0) * level;
            _barHeights[i] = _barHeights[i] * 0.4 + target * 0.6;
            _barScales[i].ScaleY = _barHeights[i] / VisualizerMaxHeight;
        }
    }

    private bool _active;
    private int _activationGeneration;

    public void Activate()
    {
        _active = true;
        _activationGeneration++;
        BottomTransport.Active = true;
        ApplyHighContrast();
        Update();
        ApplySide();
        Lyrics.Active = _side == "Lyrics";
        Lyrics.SetWindowVisible(_windowVisible);
        SyncVisualizerTimer();
        UpdateFullscreenIcon();
        CloseButton.Focus(FocusState.Programmatic);
    }

    public void Deactivate()
    {
        _active = false;
        _activationGeneration++;
        StopVisualizerStream();
        BottomTransport.Active = false;
        Lyrics.Active = false;
        Queue.Show(SidePane.None);
        // Release large 840px/1280px surfaces while Now Playing is closed so they don't pin RAM/VRAM.
        Art.SetKey(Cover, null);
        Art.SetKey(Backdrop, null);
        Backdrop.Source = null;
        if (Session.Window.AppWindow.Presenter.Kind == AppWindowPresenterKind.FullScreen)
            Session.Window.AppWindow.SetPresenter(AppWindowPresenterKind.Default);
    }

    public void SetWindowVisible(bool visible)
    {
        _windowVisible = visible;
        Lyrics.SetWindowVisible(visible);
        SyncVisualizerTimer();
    }

    public void SelectSide(SidePane pane)
    {
        _side = pane switch
        {
            SidePane.Queue => "Queue",
            SidePane.Lyrics => "Lyrics",
            _ => "None",
        };
        ExitAmbientIfSideVisible();
        ApplySide();
    }

    private void ExitAmbientIfSideVisible()
    {
        if (_side == "None" || !_ambient) return;
        _ambient = false;
        AmbientToggle.IsChecked = false;
        AlbumLink.Visibility = Session.Daemon.Track?.Album.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        QualityText.Visibility = Visibility.Visible;
    }

    public void ToggleFullscreen() => OnToggleFullscreen(this, new RoutedEventArgs());

    public void RefreshLanguage()
    {
        Update();
        BottomTransport.RefreshLanguage();
        BottomVolume.RefreshLanguage();
        Queue.RefreshLanguage();
    }

    private void OnPluginsChanged()
    {
        if (_active) _ = LoadPluginPanelsAsync();
    }

    private void Update()
    {
        if (!_active) return;
        var track = Session.Daemon.Track;
        TitleText.Text = track?.Title ?? WireText.T("Nothing playing");
        UpdateFullscreenIcon();
        ArtistText.Text = track?.Artist ?? "";
        AlbumText.Text = track?.Album ?? "";
        ArtistLink.IsEnabled = track?.Credits.Any(credit => credit.HasKey) == true;
        AlbumLink.Visibility = !_ambient && track?.Album.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        AlbumLink.IsEnabled = track?.AlbumId.Length > 0;
        MoreButton.IsEnabled = track is not null;
        QualityText.Text = Quality(track);
        var key = Art.For(track);
        Art.SetKey(Cover, key);
        ApplyBackground(key);
        UpdateFavorite();
        SyncVisualizerTimer();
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
        ApplyHighContrast();
        if (global::Kopuz.Theme.HighContrast) return;
        var config = Session.Config;
        var custom = config?.CustomBackgroundPath is { Length: > 0 } path && File.Exists(path) ? path : null;
        if (custom is not null && Uri.TryCreate(custom, UriKind.Absolute, out var uri))
        {
            Art.SetKey(Backdrop, null);
            Backdrop.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(uri) { DecodePixelWidth = 1280 };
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
        FavoriteButton.IsEnabled = track is not null && Session.FavoritesKnown;
        FavoriteButton.IsChecked = favorite;
        var label = WireText.T(favorite ? "Remove from favorites" : "Add to favorites");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(FavoriteButton, label);
        ToolTipService.SetToolTip(FavoriteButton, label);
        FavoriteGlyph.Glyph = favorite ? "\uEB52" : "\uEB51";
    }

    private void ApplySize(Windows.Foundation.Size size)
    {
        if (size.Width <= 0 || size.Height <= 0) return;
        var wide = size.Width >= 960;
        var showSide = _side != "None";
        SideTabs.Visibility = Visibility.Visible;
        BottomVolume.Compact = size.Width < 760;

        if (wide)
        {
            Stage.ColumnSpacing = showSide ? 48 : 0;
            ArtColumn.Width = new GridLength(1, GridUnitType.Star);
            SideColumn.Width = showSide ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
            ArtStack.Visibility = Visibility.Visible;
            SideHost.Visibility = showSide ? Visibility.Visible : Visibility.Collapsed;
        }
        else
        {
            // Below 960px, switch full-width between Artwork and the selected side tab so Lyrics/Queue stay reachable.
            Stage.ColumnSpacing = 0;
            ArtColumn.Width = showSide ? new GridLength(0) : new GridLength(1, GridUnitType.Star);
            SideColumn.Width = showSide ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
            ArtStack.Visibility = showSide ? Visibility.Collapsed : Visibility.Visible;
            SideHost.Visibility = showSide ? Visibility.Visible : Visibility.Collapsed;
        }

        var room = Math.Min(wide && showSide ? size.Width / 2 - 80 : size.Width - 96, size.Height - 330);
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
        SyncVisualizerTimer();
    }

    private void OnToggleAmbient(object sender, RoutedEventArgs args)
    {
        _ambient = AmbientToggle.IsChecked == true;
        AlbumLink.Visibility = !_ambient && Session.Daemon.Track?.Album.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        QualityText.Visibility = _ambient ? Visibility.Collapsed : Visibility.Visible;
        if (_ambient)
        {
            if (_side != "None")
            {
                _preAmbientSide = _side;
                _side = "None";
                ApplySide();
            }
        }
        else if (_side == "None" && _preAmbientSide != "None")
        {
            _side = _preAmbientSide;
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
        ExitAmbientIfSideVisible();
        ApplySide();
    }

    private void OnMoreOpening(object? sender, object args)
    {
        Actions.PlayingMenu(MoreMenu);
        UiText.Apply(MoreMenu);
    }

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
