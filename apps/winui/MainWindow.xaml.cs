using System.ComponentModel;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Navigation;
using Windows.Graphics;
using Windows.UI.ViewManagement;
using Color = Windows.UI.Color;

namespace Kopuz;

/// <summary>
/// The shell: a Mica window with search in the title bar, the navigation pane with the library and
/// playlists, the page frame, the Up next and Lyrics pane, the player bar, and the full and mini players.
/// </summary>
public sealed partial class MainWindow : Window
{
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hWnd);

    private static readonly string SettingsDirectory = App.SettingsPath;

    private readonly CancellationTokenSource _lifetime = new();
    private readonly DispatcherQueueTimer _noticeTimer;
    private readonly DispatcherQueueTimer _jobsTimer;
    private readonly UISettings _colors = new();
    private CancellationTokenSource? _suggestions;
    private int _jobsGeneration;
    private NowPlayingView? _nowPlaying;
    private DebugOverlay? _debugOverlay;
    private CancellationTokenSource? _dynamicTheme;
    private SidePane _pane = SidePane.None;
    private ElementTheme _theme;

    public MainWindow()
    {
        Lifetime = _lifetime.Token;
        Daemon = new Daemon(DispatcherQueue);
        Session.Start(this, Daemon);
        InitializeComponent();
        // Keep the initial English layout out of the first frame while the daemon supplies the locale.
        Root.Opacity = 0;
        Root.IsHitTestVisible = false;
        Root.Loaded += (_, _) => { UiText.Apply(Nav); UiText.Apply(Root); };

        _noticeTimer = DispatcherQueue.CreateTimer();
        _noticeTimer.IsRepeating = false;
        _noticeTimer.Tick += (_, _) => Notice.IsOpen = false;
        _jobsTimer = DispatcherQueue.CreateTimer();
        _jobsTimer.Interval = TimeSpan.FromMilliseconds(600);
        _jobsTimer.IsRepeating = false;
        _jobsTimer.Tick += (_, _) => _ = RefreshJobsAsync();

        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Kopuz.ico"));
        var hwnd = Win32Interop.GetWindowFromWindowId(AppWindow.Id);
        var dpi = GetDpiForWindow(hwnd);
        var scale = dpi > 0 ? dpi / 96.0 : 1.0;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var width = Math.Min((int)Math.Round(1320 * scale), work.Width);
        var height = Math.Min((int)Math.Round(860 * scale), work.Height);
        AppWindow.Resize(new SizeInt32(width, height));
        SetUpTitleBar();
        _theme = ReadTheme();
        ApplyTheme();
        _colors.ColorValuesChanged += OnColorsChanged;
        Session.ConfigChanged += () =>
        {
            ApplyTheme();
            ApplyLayout();
            _ = RefreshDynamicThemeAsync();
        };

        Daemon.PropertyChanged += OnDaemonChanged;
        Daemon.TrackChanged += UpdateMiniPlayer;
        Daemon.TrackChanged += () => _ = SponsorBlock.LoadAsync(Daemon.Track);
        Daemon.TrackChanged += () => _ = RefreshDynamicThemeAsync();
        Daemon.Noticed += OnDaemonNotice;
        Daemon.JobsChanged += () =>
        {
            _jobsTimer.Stop();
            _jobsTimer.Start();
        };
        Session.SourceChanged += UpdateSource;
        Session.PlaylistsChanged += UpdatePlaylists;
        Session.NetworkChanged += UpdateSource;
        AppWindow.Changed += OnAppWindowChanged;
        AppWindow.Closing += OnAppWindowClosing;
        Root.PointerPressed += (_, args) =>
        {
            if (!args.GetCurrentPoint(Root).Properties.IsXButton1Pressed) return;
            GoBack();
            args.Handled = true;
        };
        Banners.CollapseWhenClosed(ConnectionBar);
        TopBars.Children.Add(new Banners());
        _taskbar = new Taskbar(WinRT.Interop.WindowNative.GetWindowHandle(this),
            () => { if (Daemon.CanTransport) Daemon.Previous(); },
            () => { if (Daemon.CanTransport) Daemon.Toggle(); },
            () => { if (Daemon.CanTransport) Daemon.Next(); });
        _taskbarClock = DispatcherQueue.CreateTimer();
        _taskbarClock.Interval = TimeSpan.FromMilliseconds(500);
        var lastHeartbeat = Environment.TickCount64;
        _taskbarClock.Tick += (_, _) =>
        {
            if (Environment.TickCount64 - lastHeartbeat >= 30_000)
            {
                lastHeartbeat = Environment.TickCount64;
                WindowLog.Write($"heartbeat active={_active} connected={Daemon.Connected} playing={Daemon.Playing}");
            }
            UpdateTaskbar();
            SponsorBlock.Tick(Daemon);
        };
        _taskbarClock.Start();
        Daemon.StateChanged += UpdateTaskbar;
        if (SongToasts.Enabled) SongToasts.Register();
        Activated += (_, args) =>
        {
            _active = args.WindowActivationState != WindowActivationState.Deactivated;
            WindowLog.Write($"activation {args.WindowActivationState}");
        };
        Daemon.TrackChanged += () => { if (Daemon.Track is { } track) _ = SongToasts.ShowAsync(track, _active); };
        Root.KeyDown += OnRootKeyDown;
        InstallShortcuts();
        Closed += OnClosed;

        UpdateConnection();
        UpdatePlaylists();
        Navigate(typeof(HomePage));
        Daemon.Start();
        _ = RevealIfOfflineAsync();
    }

    public Daemon Daemon { get; }
    internal CancellationToken Lifetime { get; }

    private bool _closed;
    private Taskbar? _taskbar;
    private bool _active = true;
    private DispatcherQueueTimer? _taskbarClock;

    private void UpdateTaskbar()
    {
        if (_closed || _taskbar is null) return;
        _taskbar.Update(Daemon.Playing, Daemon.CanTransport);
        var track = Daemon.Connected ? Daemon.Track : null;
        _taskbar.Progress(Daemon.PositionMs, track is { HasDurationMs: true } ? track.DurationMs : 0, Daemon.Playing);
    }
    private Tray? _tray;
    private bool _quitting;

    /// <summary>With the tray setting on, closing hides the window and the music keeps playing.</summary>
    private void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        WindowLog.Write($"closing quit={_quitting} tray={Session.Config?.MinimizeToTray}");
        if (_quitting || Session.Config?.MinimizeToTray != true) return;
        args.Cancel = true;
        _tray ??= new Tray(ShowFromTray, () => { if (Daemon.CanTransport) Daemon.Toggle(); }, () => { if (Daemon.CanTransport) Daemon.Next(); }, QuitFromTray);
        AppWindow.Hide();
    }

    private void ShowFromTray()
    {
        AppWindow.Show();
        Activate();
    }

    private void QuitFromTray()
    {
        _quitting = true;
        _tray?.Dispose();
        _tray = null;
        Close();
    }

    internal void QuitForUpdate()
    {
        if (_closed) return;
        _quitting = true;
        _tray?.Dispose();
        _tray = null;
        Close();
    }

    private void OnColorsChanged(UISettings sender, object args) => DispatcherQueue.TryEnqueue(() => ApplyTheme());

    private void OnClosed(object sender, WindowEventArgs args)
    {
        WindowLog.Write("closed: disposing");
        _closed = true;
        _colors.ColorValuesChanged -= OnColorsChanged;
        _taskbarClock?.Stop();
        _taskbar?.Dispose();
        SongToasts.Unregister();
        _tray?.Dispose();
        AppWindow.Closing -= OnAppWindowClosing;
        _noticeTimer.Stop();
        _jobsTimer.Stop();
        AppWindow.Changed -= OnAppWindowChanged;
        _dynamicTheme?.Cancel();
        _dynamicTheme?.Dispose();
        _lifetime.Cancel();
        _lifetime.Dispose();
        Daemon.Dispose();
        WindowLog.Write("closed: disposed");
    }

    // ---- Title bar ----

    private void SetUpTitleBar()
    {
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;
        AppTitleBar.SizeChanged += (_, _) => UpdateDragRegions();
        AppTitleBar.Loaded += (_, _) => UpdateDragRegions();
        Nav.DisplayModeChanged += (_, _) => UpdateDragRegions();
        SourceButton.SizeChanged += (_, _) => UpdateDragRegions();
        SearchBox.SizeChanged += (_, _) => UpdateDragRegions();
    }

    private void OnTitleBarMirrored(object? sender, object args)
    {
        AppTitleBar.LayoutUpdated -= OnTitleBarMirrored;
        UpdateDragRegions();
    }

    private (int Count, double Scale)? _lastRegions;

    private void UpdateDragRegions()
    {
        if (_closed) return;
        if (AppTitleBar.XamlRoot is null) return;
        if (AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized }) return;
        var scale = AppTitleBar.XamlRoot.RasterizationScale;
        // Windows reports physical insets. XAML reverses the grid columns in RTL.
        var left = Math.Max(4, AppWindow.TitleBar.LeftInset / scale);
        var right = AppWindow.TitleBar.RightInset / scale;
        var rtl = AppTitleBar.FlowDirection == FlowDirection.RightToLeft;
        LeadingInset.Width = new GridLength(rtl ? right : left);
        TrailingInset.Width = new GridLength(rtl ? left : right);
        var rects = new List<RectInt32>();
        if (MiniPlayer.Visibility != Visibility.Visible)
        foreach (FrameworkElement element in new FrameworkElement[] { BackButton, SearchBox, SourceButton })
        {
            if (element.Visibility != Visibility.Visible || element.ActualWidth <= 0) continue;
            var bounds = element.TransformToVisual(null).TransformBounds(new Windows.Foundation.Rect(0, 0, element.ActualWidth, element.ActualHeight));
            rects.Add(new RectInt32((int)Math.Round(bounds.X * scale), (int)Math.Round(bounds.Y * scale),
                (int)Math.Round(bounds.Width * scale), (int)Math.Round(bounds.Height * scale)));
        }
        var changed = _lastRegions != (rects.Count, scale);
        if (changed) WindowLog.Write($"setting drag regions count={rects.Count} scale={scale}");
        InputNonClientPointerSource.GetForWindowId(AppWindow.Id).SetRegionRects(NonClientRegionKind.Passthrough, rects.ToArray());
        _lastRegions = (rects.Count, scale);
        if (changed) WindowLog.Write("drag regions set");
    }

    private void UpdateCaptionColors()
    {
        if (_closed) return;
        var bar = AppWindow.TitleBar;
        var immersive = NowPlayingHost.Visibility == Visibility.Visible || MiniPlayer.Visibility == Visibility.Visible;
        bar.ButtonBackgroundColor = bar.ButtonInactiveBackgroundColor = Colors.Transparent;
        // The default glyphs follow the OS theme, so keep them only while the app does too.
        if (!immersive && _look == Look.Windows && _theme == ElementTheme.Default)
        {
            bar.ButtonForegroundColor = bar.ButtonInactiveForegroundColor = null;
            bar.ButtonHoverBackgroundColor = bar.ButtonHoverForegroundColor = null;
            bar.ButtonPressedBackgroundColor = bar.ButtonPressedForegroundColor = null;
            return;
        }
        var dark = immersive || Root.ActualTheme == ElementTheme.Dark;
        var foreground = dark ? Colors.White : Colors.Black;
        bar.ButtonForegroundColor = foreground;
        bar.ButtonInactiveForegroundColor = dark ? Color.FromArgb(255, 150, 150, 150) : Color.FromArgb(255, 110, 110, 110);
        bar.ButtonHoverBackgroundColor = dark ? Color.FromArgb(24, 255, 255, 255) : Color.FromArgb(18, 0, 0, 0);
        bar.ButtonHoverForegroundColor = foreground;
        bar.ButtonPressedBackgroundColor = dark ? Color.FromArgb(16, 255, 255, 255) : Color.FromArgb(12, 0, 0, 0);
        bar.ButtonPressedForegroundColor = foreground;
    }

    // ---- Theme ----

    private static string ThemePath => Path.Combine(SettingsDirectory, "windows-theme");

    private static ElementTheme ReadTheme()
    {
        try
        {
            return File.ReadAllText(ThemePath).Trim() switch
            {
                "light" => ElementTheme.Light,
                "dark" => ElementTheme.Dark,
                _ => ElementTheme.Default,
            };
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return ElementTheme.Default;
        }
    }

    internal ElementTheme Theme
    {
        get => _theme;
        set
        {
            _theme = value;
            ApplyTheme();
            try
            {
                Directory.CreateDirectory(SettingsDirectory);
                File.WriteAllText(ThemePath, value.ToString().ToLowerInvariant());
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
                ShowNotice("Kopuz couldn't save the theme choice.", InfoBarSeverity.Error);
            }
        }
    }

    private Look _look = global::Kopuz.Theme.ReadLook();
    private bool _applyingTheme;
    private string? _appliedKey;

    /// <summary>Windows (Mica and the system accent) or Kopuz (the GPUI app's palettes, shared with it through the theme setting).</summary>
    internal Look Look
    {
        get => _look;
        set
        {
            _look = value;
            global::Kopuz.Theme.Current = value;
            global::Kopuz.Theme.SaveLook(value);
            ApplyTheme();
            _ = RefreshDynamicThemeAsync();
            UiText.Apply(Root);
        }
    }

    /// <summary>The layout settings the Kopuz app shares: player bar position, the source switcher, animations.</summary>
    private void ApplyLayout()
    {
        if (Session.Config is not { } config || _closed) return;
        var top = config.PlayerBarPosition == PlayerBarPosition.Top;
        Grid.SetRow(Player, top ? 1 : 2);
        Grid.SetRow(Nav, top ? 2 : 1);
        Root.RowDefinitions[1].Height = top ? GridLength.Auto : new GridLength(1, GridUnitType.Star);
        Root.RowDefinitions[2].Height = top ? new GridLength(1, GridUnitType.Star) : GridLength.Auto;
        Player.BorderOnTop = !top;
        SourceButton.Visibility = config.ShowSourceToggle && NowPlayingHost.Visibility != Visibility.Visible ? Visibility.Visible : Visibility.Collapsed;
        ContentFrame.ContentTransitions = config.ReduceAnimations ? null : new Microsoft.UI.Xaml.Media.Animation.TransitionCollection { new Microsoft.UI.Xaml.Media.Animation.NavigationThemeTransition() };
        var language = WireText.ActiveLocale;
        WireText.ApplyLanguage(config.Language);
        var direction = WireText.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
        if (Root.FlowDirection != direction)
        {
            Root.FlowDirection = direction;
            // Mirroring moves the interactive regions without necessarily resizing the controls.
            AppTitleBar.LayoutUpdated -= OnTitleBarMirrored;
            AppTitleBar.LayoutUpdated += OnTitleBarMirrored;
        }
        if (language != WireText.ActiveLocale)
        {
            if (_palette is not null)
            {
                _palette.Close(restoreFocus: false);
                Root.Children.Remove(_palette);
                _palette = null;
            }
            UiText.Apply(Nav);
            UiText.Apply(Root);
            UpdateSource();
            UpdateMiniPlayer();
            Player.RefreshLanguage();
            if (ContentFrame.Content is KopuzPage page) page.RefreshLanguage();
            _firstRun?.RefreshLanguage();
        }
        if (!_languageRead) RevealRoot();
        _languageRead = true;
        UpdateDragRegions();
    }

    private async Task RefreshDynamicThemeAsync()
    {
        if (_closed) return;
        var mode = Session.Config?.Theme;
        if (_look != Look.Kopuz || mode is not ("album-art" or "live")) return;
        _dynamicTheme?.Cancel();
        _dynamicTheme?.Dispose();
        var cts = CancellationTokenSource.CreateLinkedTokenSource(Lifetime);
        _dynamicTheme = cts;
        try
        {
            var palette = await global::Kopuz.Theme.ExtractTrackPaletteAsync(Daemon.Track, mode, cts.Token);
            if (!cts.IsCancellationRequested)
            {
                Palette.Live = palette;
                ApplyTheme(force: true);
            }
        }
        finally
        {
            if (ReferenceEquals(_dynamicTheme, cts)) _dynamicTheme = null;
            cts.Dispose();
        }
    }

    internal void ToggleDebugOverlay()
    {
        if (_debugOverlay is null)
        {
            _debugOverlay = new DebugOverlay();
            Grid.SetRowSpan(_debugOverlay, 3);
            Root.Children.Add(_debugOverlay);
        }
        _debugOverlay.Toggle();
    }

    internal Palette CurrentPalette => Palette.Resolve(Session.Config?.Theme, Session.Config);

    internal void ApplyTheme(bool force = false)
    {
        if (_applyingTheme || _closed) return;
        _applyingTheme = true;
        try
        {
            var palette = _look == Look.Kopuz ? CurrentPalette : null;
            var requested = palette is null ? _theme : palette.Dark ? ElementTheme.Dark : ElementTheme.Light;
            var dark = requested switch
            {
                ElementTheme.Dark => true,
                ElementTheme.Light => false,
                _ => Palette.Luminance(_colors.GetColorValue(UIColorType.Background)) < 0.5,
            };
            var highContrast = global::Kopuz.Theme.HighContrast;
            var key = $"{palette?.Name}|{palette?.GetHashCode()}|{dark}|{requested}|{highContrast}";
            if (!force && key == _appliedKey) return;
            _appliedKey = key;
            global::Kopuz.Theme.Fill(Root.Resources, palette, dark);
            if (palette is null && !highContrast)
            {
                if (SystemBackdrop is not Microsoft.UI.Xaml.Media.MicaBackdrop)
                    SystemBackdrop = new Microsoft.UI.Xaml.Media.MicaBackdrop { Kind = Microsoft.UI.Composition.SystemBackdrops.MicaKind.Base };
            }
            else
            {
                SystemBackdrop = null;
            }
            // High Contrast drops the palette's foregrounds, so its background must go too or system text lands on it.
            Root.Background = highContrast
                ? global::Kopuz.Theme.Brush("ApplicationPageBackgroundThemeBrush")
                : palette is null ? null : new Microsoft.UI.Xaml.Media.SolidColorBrush(Palette.Parse(palette.Bg));
            // Theme resources re-resolve only on a theme change, so flip through the other theme.
            Root.RequestedTheme = dark ? ElementTheme.Light : ElementTheme.Dark;
            Root.RequestedTheme = requested;
            UpdateCaptionColors();
            ApplyShell();
        }
        finally
        {
            _applyingTheme = false;
        }
    }

    // ---- Navigation ----

    internal void Navigate(Type page, object? parameter = null)
    {
        if (_nowPlaying is not null && NowPlayingHost.Visibility == Visibility.Visible) ShowNowPlaying(false);
        if (ContentFrame.CurrentSourcePageType == page && Equals(CurrentParameter, parameter)) return;
        CurrentParameter = parameter;
        ContentFrame.Navigate(page, parameter, new SuppressNavigationTransitionInfo());
    }

    private object? CurrentParameter { get; set; }

    private void OnNavInvoked(NavigationView sender, NavigationViewItemInvokedEventArgs args) =>
        NavigateTo(args.IsSettingsInvoked ? "Settings" : args.InvokedItemContainer?.Tag as string);

    /// <summary>Selection changes that are not clicks (keyboard, Narrator, UI Automation) navigate too.</summary>
    private void OnNavSelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (_selecting) return;
        var tag = args.IsSettingsSelected ? "Settings" : args.SelectedItemContainer?.Tag as string;
        if (tag is not null && tag != "NewPlaylist") NavigateTo(tag);
    }

    private bool _selecting;

    private void NavigateTo(string? tag)
    {
        if (tag == "Settings")
        {
            Navigate(typeof(SettingsPage));
            return;
        }
        if (tag is null) return;
        if (tag.StartsWith("playlist:", StringComparison.Ordinal))
        {
            Navigate(typeof(DetailPage), new Detail.Playlist(tag["playlist:".Length..]));
            return;
        }
        switch (tag)
        {
            case "NewPlaylist":
                _ = NewPlaylistAsync();
                return;
            case "Home": Navigate(typeof(HomePage)); break;
            case "Discover": Navigate(typeof(DiscoverPage)); break;
            case "Radio": Navigate(typeof(RadioPage)); break;
            case "Songs": Navigate(typeof(SongsPage)); break;
            case "Favorites": Navigate(typeof(SongsPage), "Favorites"); break;
            case "Albums": Navigate(typeof(AlbumsPage)); break;
            case "Artists": Navigate(typeof(ArtistsPage)); break;
            case "Genres": Navigate(typeof(GenresPage)); break;
            case "Playlists": Navigate(typeof(PlaylistsPage)); break;
            case "Activity": Navigate(typeof(ActivityPage)); break;
            case "Downloader": Navigate(typeof(DownloaderPage)); break;
            case "Sources": Navigate(typeof(SourcesPage)); break;
            case "Hub": Navigate(typeof(HubPage)); break;
        }
    }

    private async Task NewPlaylistAsync()
    {
        if (await Actions.CreatePlaylistAsync() is { } id) Navigate(typeof(DetailPage), new Detail.Playlist(id));
        else SelectSection((ContentFrame.Content as KopuzPage)?.Section);
    }

    private void OnNavigated(object sender, NavigationEventArgs args)
    {
        CurrentParameter = args.Parameter;
        BackButton.IsEnabled = ContentFrame.CanGoBack;
        SelectSection((args.Content as KopuzPage)?.Section);
        UpdateKopuzChrome((args.Content as KopuzPage)?.Section);
    }

    private void SelectSection(string? section)
    {
        _selecting = true;
        try
        {
            Nav.SelectedItem = section == "Settings" ? Nav.SettingsItem : section is null ? null : Nav.MenuItems.Concat(Nav.FooterMenuItems).Concat(PlaylistsItem.MenuItems)
                .OfType<NavigationViewItem>().FirstOrDefault(item => item.Tag as string == section);
        }
        finally
        {
            _selecting = false;
        }
    }

    private void OnNavigationFailed(object sender, NavigationFailedEventArgs args)
    {
        ShowNotice($"Couldn't open that page: {args.Exception.Message}", InfoBarSeverity.Error);
        args.Handled = true;
    }

    private void OnBack(object sender, RoutedEventArgs args) => GoBack();

    private void GoBack()
    {
        if (NowPlayingHost.Visibility == Visibility.Visible)
        {
            ShowNowPlaying(false);
            return;
        }
        if (ContentFrame.CanGoBack) ContentFrame.GoBack();
    }

    private void OnBackKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        GoBack();
        args.Handled = true;
    }

    // ---- Playlists in the pane ----

    private void UpdatePlaylists()
    {
        // Under an expandable Playlists item, as Media Player keeps them.
        PlaylistsItem.MenuItems.Clear();
        var playlists = Session.Playlists.Playlists;
        foreach (var playlist in playlists)
        {
            var item = new NavigationViewItem
            {
                Content = playlist.Name, Tag = $"playlist:{playlist.Id}",
                Icon = new FontIcon { Glyph = "" },
            };
            ToolTipService.SetToolTip(item, playlist.Name);
            item.ContextRequested += (_, args) =>
            {
                var menu = new MenuFlyout();
                Actions.PlaylistMenu(menu, playlist);
                Actions.Show(menu, item, args.TryGetPosition(item, out var point) ? point : null);
                args.Handled = true;
            };
            PlaylistsItem.MenuItems.Add(item);
        }
        if (Session.CanEditPlaylists)
            PlaylistsItem.MenuItems.Add(new NavigationViewItem
            {
                Content = WireText.T("New playlist"), Tag = "NewPlaylist", SelectsOnInvoked = false,
                Icon = new FontIcon { Glyph = "" },
            });
        PlaylistSeparator.Visibility = Visibility.Collapsed;
        SelectSection((ContentFrame.Content as KopuzPage)?.Section);
    }

    // ---- Connection and source ----

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName is nameof(Daemon.Playing) or nameof(Daemon.Connected))
            WindowLog.Write($"daemon connected={Daemon.Connected} playing={Daemon.Playing}");
        if (args.PropertyName is nameof(Daemon.Connected))
        {
            UpdateConnection();
            // The track can arrive before the connection is up, when its load was refused; retry it now.
            if (Daemon.Connected) _ = SponsorBlock.LoadAsync(Daemon.Track);
        }
        if (args.PropertyName is nameof(Daemon.CommandError) && Daemon.CommandError.Length > 0)
            ShowNotice(Daemon.CommandError, InfoBarSeverity.Error);
    }

    private void UpdateConnection()
    {
        ConnectionBar.IsOpen = !Daemon.Connected;
        if (Daemon.Connected)
        {
            _ = Session.RefreshAsync();
            _ = CheckFirstRunAsync();
            _ = RefreshJobsAsync();
            _ = Extras.RefreshJamAsync();
            _ = Extras.DrainListenLinksAsync();
        }
        else
        {
            _jobsGeneration++;
            ActivityBadge.Visibility = KopuzActivityBadge.Visibility = Visibility.Collapsed;
            UpdatePlaylists();
        }
        UpdateSource();
        UpdateMiniPlayer();
    }

    private void UpdateSource()
    {
        var source = Session.Source;
        var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
        SourceText.Text = !Daemon.Connected ? WireText.T("Connecting…") : source?.Name ?? WireText.T("No source");
        StatusDot.Fill = global::Kopuz.Theme.Brush(
            !Daemon.Connected ? "SystemFillColorCautionBrush" : offline ? "SystemFillColorCautionBrush" : "SystemFillColorSuccessBrush");
        OfflineBadge.Visibility = offline ? Visibility.Visible : Visibility.Collapsed;
        DiscoverItem.Visibility = Session.Capabilities.Discover ? Visibility.Visible : Visibility.Collapsed;
        GenresItem.Visibility = Session.HasGenres ? Visibility.Visible : Visibility.Collapsed;
        if (!Session.Capabilities.Discover && ContentFrame.Content is DiscoverPage) Navigate(typeof(HomePage));
        UpdatePlaylists();
    }

    private void OnSourceMenuOpening(object? sender, object args)
    {
        SourceMenu.Items.Clear();
        if (!Daemon.Connected)
        {
            SourceMenu.Items.Add(new MenuFlyoutItem { Text = "Waiting for Kopuz…", IsEnabled = false });
            return;
        }
        foreach (var source in Session.Sources)
        {
            var item = new RadioMenuFlyoutItem
            {
                Text = source.Name, GroupName = "sources", IsChecked = source.Active,
            };
            item.Click += (_, _) =>
            {
                if (!source.Active) _ = SelectSourceAsync(source.Id);
            };
            SourceMenu.Items.Add(item);
        }
        SourceMenu.Items.Add(new MenuFlyoutSeparator());
        var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
        var offlineItem = new ToggleMenuFlyoutItem { Text = "Offline mode", IsChecked = offline, Icon = new FontIcon { Glyph = "" } };
        offlineItem.Click += (_, _) => _ = SetOfflineAsync(offlineItem.IsChecked);
        SourceMenu.Items.Add(offlineItem);
        Actions.Add(SourceMenu, "Manage sources…", "", () => Navigate(typeof(SourcesPage)));
    }

    private async Task RefreshJobsAsync()
    {
        var generation = ++_jobsGeneration;
        if (!Daemon.Connected)
        {
            ActivityBadge.Visibility = KopuzActivityBadge.Visibility = Visibility.Collapsed;
            return;
        }
        try
        {
            var jobs = await Daemon.Api.GetJobsAsync(new GetJobsRequest(), cancellationToken: Lifetime);
            if (generation != _jobsGeneration || !Daemon.Connected) return;
            var running = jobs.Jobs.Count(job => job.State == JobState.Running);
            // The Kopuz look shows its own badge, so both follow the count.
            ActivityBadge.Visibility = KopuzActivityBadge.Visibility = running > 0 ? Visibility.Visible : Visibility.Collapsed;
            ActivityBadge.Value = KopuzActivityBadge.Value = running;
        }
        catch (RpcException)
        {
        }
    }

    // ---- Notices ----

    private bool _languageRead;

    private void RevealRoot()
    {
        Root.Opacity = 1;
        Root.IsHitTestVisible = true;
    }

    private async Task RevealIfOfflineAsync()
    {
        // The connection error and retry controls must remain available without a daemon.
        await Task.Delay(1000);
        if (!_closed && !_languageRead) RevealRoot();
    }

    internal void ShowNotice(string message, InfoBarSeverity severity = InfoBarSeverity.Informational, string? actionLabel = null, Action? action = null)
    {
        if (actionLabel is not null && action is not null)
        {
            var button = new Button { Content = WireText.T(actionLabel) };
            button.Click += (_, _) =>
            {
                Notice.IsOpen = false;
                action();
            };
            Notice.ActionButton = button;
        }
        else
        {
            Notice.ActionButton = null;
        }
        Notice.Severity = severity;
        Notice.Title = "";
        Notice.Message = WireText.T(message);
        Notice.IsOpen = true;
        _noticeTimer.Stop();
        _noticeTimer.Interval = TimeSpan.FromSeconds(severity == InfoBarSeverity.Error ? 9 : 5);
        _noticeTimer.Start();
    }

    private void OnNoticeClosed(InfoBar sender, InfoBarClosedEventArgs args) => _noticeTimer.Stop();

    private void OnDaemonNotice(Notice notice)
    {
        var text = notice.HasMessage && notice.Message.Length > 0
            ? notice.Message
            : WireText.Render(new Text { Kind = TextKind.Key, Value = notice.Code }, notice.Code);
        ShowNotice(text, notice.Level switch
        {
            NoticeLevel.Error => InfoBarSeverity.Error,
            NoticeLevel.Warning => InfoBarSeverity.Warning,
            _ => InfoBarSeverity.Informational,
        });
    }

    // ---- Side pane ----

    internal void SetPane(SidePane pane)
    {
        _pane = pane;
        Player.SetPane(pane);
        var open = pane != SidePane.None;
        PaneHost.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        PaneColumn.Width = open ? new GridLength(360) : new GridLength(0);
        Side.Show(pane);
    }

    // ---- Now playing ----

    internal void ShowNowPlaying(bool show)
    {
        if (show)
        {
            if (_nowPlaying is null)
            {
                _nowPlaying = new NowPlayingView();
                NowPlayingHost.Children.Add(_nowPlaying);
            }
            Grid.SetRow(NowPlayingHost, 0);
            Grid.SetRowSpan(NowPlayingHost, 3);
            NowPlayingHost.Visibility = Visibility.Visible;
            Canvas.SetZIndex(AppTitleBar, 3);
            BackButton.Visibility = SearchBox.Visibility = SourceButton.Visibility = Identity.Visibility = Visibility.Collapsed;
            _nowPlaying.Activate();
        }
        else
        {
            NowPlayingHost.Visibility = Visibility.Collapsed;
            BackButton.Visibility = _look == Look.Kopuz ? Visibility.Collapsed : Visibility.Visible;
            SearchBox.Visibility = SourceButton.Visibility = Identity.Visibility = Visibility.Visible;
            BackButton.IsEnabled = ContentFrame.CanGoBack;
            _nowPlaying?.Deactivate();
        }
        ApplyLayout();
        UpdateCaptionColors();
        UpdateDragRegions();
    }

    // ---- Mini player ----

    internal void EnterMiniPlayer()
    {
        try
        {
            var presenter = CompactOverlayPresenter.Create();
            presenter.InitialSize = CompactOverlaySize.Medium;
            AppWindow.SetPresenter(presenter);
        }
        catch (System.Runtime.InteropServices.COMException)
        {
            ShowNotice("Windows couldn't open the mini player.", InfoBarSeverity.Error);
        }
    }

    private void OnLeaveMiniPlayer(object sender, RoutedEventArgs args) => AppWindow.SetPresenter(AppWindowPresenterKind.Default);

    private bool _mini;

    private void OnAppWindowChanged(AppWindow sender, AppWindowChangedEventArgs args)
    {
        if (_closed) return;
        if (args.DidVisibilityChange) WindowLog.Write($"visibility {sender.IsVisible}");
        // Re-entering SetTitleBar / AppWindow.TitleBar / InputNonClientPointerSource synchronously from inside
        // AppWindow.Changed can FailFast Microsoft.UI.Windowing.dll (0xe0464645) on maximize/restore or presenter transitions.
        if (args.DidSizeChange) DispatcherQueue.TryEnqueue(UpdateDragRegions);
        if (!args.DidPresenterChange) return;
        var kind = sender.Presenter.Kind;
        WindowLog.Write($"presenter {kind}");
        var mini = kind == AppWindowPresenterKind.CompactOverlay;
        var miniChanged = mini != _mini;
        _mini = mini;
        DispatcherQueue.TryEnqueue(() =>
        {
            if (_closed) return;
            if (miniChanged)
            {
                // The palette sits above everything and would cover the mini player's controls.
                if (mini) _palette?.Close();
                MiniPlayer.Visibility = mini ? Visibility.Visible : Visibility.Collapsed;
                Nav.Visibility = Player.Visibility = AppTitleBar.Visibility = mini ? Visibility.Collapsed : Visibility.Visible;
                if (mini) SetTitleBar(MiniDrag);
                else SetTitleBar(AppTitleBar);
                UpdateMiniPlayer();
            }
            UpdateCaptionColors();
            UpdateDragRegions();
        });
    }

    private void UpdateMiniPlayer()
    {
        var track = Daemon.Connected ? Daemon.Track : null;
        MiniTitle.Text = track?.Title ?? WireText.T("Nothing playing");
        MiniArtist.Text = track?.Artist ?? "";
        Art.SetKey(MiniBackdrop, MiniPlayer.Visibility == Visibility.Visible ? Art.For(track) : null);
    }

    // ---- Search ----

    private async void OnSearchTextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        _suggestions?.Cancel();
        var query = sender.Text.Trim();
        if (!Daemon.Connected || query.Length == 0)
        {
            sender.ItemsSource = null;
            return;
        }
        using var request = CancellationTokenSource.CreateLinkedTokenSource(Lifetime);
        _suggestions = request;
        try
        {
            await Task.Delay(150, request.Token);
            var suggestions = Daemon.Api.GetSearchSuggestionsAsync(new SearchSuggestionsRequest { Query = query }, cancellationToken: request.Token).ResponseAsync;
            var search = Daemon.Api.SearchAsync(new SearchRequest { Query = query }, cancellationToken: request.Token).ResponseAsync;
            var hits = new List<SearchHit>();
            try
            {
                hits.AddRange((await suggestions).Suggestions.Select(item => item.Text).Where(text => text.Length > 0)
                    .Distinct(StringComparer.CurrentCultureIgnoreCase).Take(4).Select(text => new SearchHit(text)));
            }
            catch (RpcException) when (!request.IsCancellationRequested)
            {
            }
            try
            {
                var results = await search;
                var tracks = results.Tracks.Concat(results.Shelves.SelectMany(shelf => shelf.Items).Where(item => item.Track is not null).Select(item => item.Track));
                hits.AddRange(tracks.DistinctBy(track => track.Key).Take(6).Select(track => new SearchHit(track.Title, track)));
            }
            catch (RpcException) when (!request.IsCancellationRequested)
            {
            }
            if (!request.IsCancellationRequested) sender.ItemsSource = hits.Count > 0 ? hits : null;
        }
        catch (OperationCanceledException)
        {
        }
        // gRPC reports a cancelled call as an RpcException, which must not escape this async void handler.
        catch (RpcException) when (request.IsCancellationRequested)
        {
        }
        finally
        {
            if (ReferenceEquals(_suggestions, request)) _suggestions = null;
        }
    }

    private void OnSuggestionChosen(AutoSuggestBox sender, AutoSuggestBoxSuggestionChosenEventArgs args)
    {
        if (args.SelectedItem is SearchHit { Track: null } hit) sender.Text = hit.Text;
    }

    /// <summary>A picked song plays (as a radio where the source searches that way); a query opens the results page.</summary>
    private void OnSearchSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        _suggestions?.Cancel();
        if (args.ChosenSuggestion is SearchHit { Track: { } track })
        {
            sender.ItemsSource = null;
            Daemon.Play(Session.Capabilities.SearchRadio
                ? new QueueContext { TrackRadio = new QueueContext.Types.Key { Key_ = track.Key } }
                : new QueueContext { Tracks = new QueueContext.Types.TrackKeys { Keys = { track.Key } } });
            return;
        }
        var query = ((args.ChosenSuggestion as SearchHit)?.Text ?? args.QueryText).Trim();
        if (query.Length == 0) return;
        sender.ItemsSource = null;
        Navigate(typeof(SearchPage), query);
    }

    private void OnSearchKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        _palette?.Close(restoreFocus: false);
        FocusSearch();
        args.Handled = true;
    }

    private void FocusSearch()
    {
        if (NowPlayingHost.Visibility == Visibility.Visible) ShowNowPlaying(false);
        SearchBox.Focus(FocusState.Keyboard);
    }

    // ---- Keys ----

    /// <summary>Space plays and pauses when the focused control has no use for it, as in the GPUI app.</summary>
    private void OnRootKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Handled) return;
        switch (args.Key)
        {
            case Windows.System.VirtualKey.Space when !(FocusManager.GetFocusedElement(Root.XamlRoot) is TextBox or PasswordBox or AutoSuggestBox or RichEditBox or ComboBox):
                if (Daemon.CanTransport) Daemon.Toggle();
                args.Handled = true;
                break;
            case Windows.System.VirtualKey.Escape when MiniPlayer.Visibility == Visibility.Visible:
                AppWindow.SetPresenter(AppWindowPresenterKind.Default);
                args.Handled = true;
                break;
        }
    }

    private void OnMiniKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (MiniPlayer.Visibility == Visibility.Visible) AppWindow.SetPresenter(AppWindowPresenterKind.Default);
        else EnterMiniPlayer();
        args.Handled = true;
    }

    private void OnDebugOverlayKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        ToggleDebugOverlay();
        args.Handled = true;
    }

    private void OnTogglePlayKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (Daemon.CanTransport) Daemon.Toggle();
        args.Handled = true;
    }

    private void OnNextKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (Daemon.CanTransport) Daemon.Next();
        args.Handled = true;
    }

    private void OnPreviousKey(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        if (Daemon.CanTransport) Daemon.Previous();
        args.Handled = true;
    }
}
