using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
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
    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    private static readonly string SettingsDirectory = App.SettingsPath;
    private static readonly string WindowBoundsPath = Path.Combine(SettingsDirectory, "window.json");

    private sealed record WindowStateRecord(int X, int Y, int Width, int Height, bool Maximized);

    private readonly CancellationTokenSource _lifetime = new();
    private readonly DispatcherQueueTimer _noticeTimer;
    private readonly DispatcherQueueTimer _jobsTimer;
    private readonly DispatcherQueueTimer _boundsTimer;
    private readonly UISettings _colors = new();
    private readonly AccessibilitySettings _accessibility = new();
    private bool _lastHighContrast = global::Kopuz.Theme.HighContrast;
    private CancellationTokenSource? _suggestions;
    private int _jobsGeneration;
    private NowPlayingView? _nowPlaying;
    private DebugOverlay? _debugOverlay;
    private CancellationTokenSource? _dynamicTheme;
    private SidePane _pane = SidePane.None;
    private SidePane _paneBeforeNowPlaying = SidePane.None;
    private DependencyObject? _focusBeforeNowPlaying;
    private ElementTheme _theme;
    private Banners? _banners;
    private RectInt32? _normalBounds;
    private bool _wasMaximizedBeforeMini;
    private bool? _reduceAnimations;
    private string? _playlistsMenuKey;
    private InfoBarSeverity _currentNoticeSeverity = InfoBarSeverity.Informational;

    public MainWindow()
    {
        Lifetime = _lifetime.Token;
        Title = App.AppTitleName;
        Daemon = new Daemon(DispatcherQueue);
        Session.Start(this, Daemon);
        InitializeComponent();
        AppTitle.Text = App.AppTitleName;
        // Keep the initial English layout out of the first frame briefly while the daemon supplies the locale.
        Root.Opacity = 0;
        Root.IsHitTestVisible = false;
        Root.Loaded += (_, _) => { UiText.Apply(Nav); UiText.Apply(Root); };
        Root.ActualThemeChanged += (_, _) => UpdateCaptionColors();
        Root.SizeChanged += OnRootSizeChanged;

        _noticeTimer = DispatcherQueue.CreateTimer();
        _noticeTimer.IsRepeating = false;
        _noticeTimer.Tick += (_, _) => Notice.IsOpen = false;
        _jobsTimer = DispatcherQueue.CreateTimer();
        _jobsTimer.Interval = TimeSpan.FromMilliseconds(600);
        _jobsTimer.IsRepeating = false;
        _jobsTimer.Tick += (_, _) => _ = RefreshJobsAsync();
        _boundsTimer = DispatcherQueue.CreateTimer();
        _boundsTimer.Interval = TimeSpan.FromMilliseconds(400);
        _boundsTimer.IsRepeating = false;
        _boundsTimer.Tick += (_, _) => SaveWindowBounds();

        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Kopuz.ico"));
        RestoreWindowBounds();
        ConfigureMinWindowSize();
        SetUpTitleBar();
        _theme = ReadTheme();
        ApplyTheme();
        _colors.ColorValuesChanged += OnColorsChanged;
        Session.ConfigChanged += OnSessionConfigChanged;

        Daemon.PropertyChanged += OnDaemonChanged;
        Daemon.TrackChanged += OnDaemonTrackChanged;
        Daemon.StateChanged += OnDaemonStateChanged;
        Daemon.Noticed += OnDaemonNotice;
        Daemon.JobsChanged += OnDaemonJobsChanged;
        Daemon.Resynced += OnDaemonResynced;
        Session.SourceChanged += UpdateSource;
        Session.PlaylistsChanged += UpdatePlaylists;
        Session.NetworkChanged += UpdateSource;
        Session.FavoritesChanged += UpdateMiniFavorite;
        AppWindow.Changed += OnAppWindowChanged;
        AppWindow.Closing += OnAppWindowClosing;
        Root.PointerPressed += OnRootPointerPressed;

        Banners.CollapseWhenClosed(ConnectionBar);
        _banners = new Banners();
        TopBars.Children.Add(_banners);
        _taskbar = new Taskbar(WinRT.Interop.WindowNative.GetWindowHandle(this),
            () => { if (Daemon.CanTransport) Daemon.Previous(); },
            () => { if (Daemon.CanTransport) Daemon.Toggle(); },
            () => { if (Daemon.CanTransport) Daemon.Next(); });
        _taskbarClock = DispatcherQueue.CreateTimer();
        _taskbarClock.Interval = TimeSpan.FromMilliseconds(500);
        _taskbarClock.Tick += (_, _) =>
        {
            var needSponsor = SponsorBlock.Enabled && SponsorBlock.Segments.Count > 0;
            if (!Daemon.Playing || (!AppWindow.IsVisible && !needSponsor))
            {
                _taskbarClock.Stop();
                return;
            }
            if (AppWindow.IsVisible) UpdateTaskbar();
            if (needSponsor) SponsorBlock.Tick(Daemon);
        };
        SponsorBlock.SegmentsChanged += SyncTaskbarClock;
        if (WindowLog.IsEnabled)
        {
            _heartbeatClock = DispatcherQueue.CreateTimer();
            _heartbeatClock.Interval = TimeSpan.FromSeconds(30);
            _heartbeatClock.Tick += (_, _) =>
                WindowLog.Write($"heartbeat active={_active} connected={Daemon.Connected} playing={Daemon.Playing}");
            _heartbeatClock.Start();
        }
        MiniTransport.Active = false;
        if (SongToasts.Enabled) SongToasts.Register();
        Activated += (_, args) =>
        {
            _active = args.WindowActivationState != WindowActivationState.Deactivated;
            UpdateTitleBarActivation();
            if (_active) SongToasts.ClearDelivered();
            WindowLog.Write($"activation {args.WindowActivationState}");
        };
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
    internal bool IsClosed => _closed;
    internal ElementTheme RootTheme => Root.ActualTheme;
    internal bool IsFirstRunOpen => _firstRun is not null;
    internal bool IsMiniPlayerOpen => _mini || MiniPlayer.Visibility == Visibility.Visible;

    private bool _closed;
    private Taskbar? _taskbar;
    private bool _active = true;
    private DispatcherQueueTimer? _taskbarClock;
    private DispatcherQueueTimer? _heartbeatClock;
    private Tray? _tray;
    private bool _quitting;

    private void OnSessionConfigChanged()
    {
        if (_closed) return;
        ApplyTheme();
        ApplyLayout();
        SyncTrayState();
        if (_snowPending && _firstRun is null) LetItSnow();
        _ = RefreshDynamicThemeAsync();
    }

    private void OnDaemonTrackChanged()
    {
        if (_closed) return;
        UpdateMiniPlayer();
        _ = SponsorBlock.LoadAsync(Daemon.Track);
        _ = RefreshDynamicThemeAsync();
        if (Daemon.Track is { } track && Daemon.Playing)
            _ = SongToasts.ShowAsync(track, _active);
        else if (Daemon.Track is null)
            SongToasts.ResetLastKey();
        RefreshTray();
    }

    private void SyncTaskbarClock()
    {
        if (_closed || _taskbarClock is null) return;
        var shouldRun = Daemon.Playing && (AppWindow.IsVisible || (SponsorBlock.Enabled && SponsorBlock.Segments.Count > 0));
        if (shouldRun && !_taskbarClock.IsRunning) _taskbarClock.Start();
        else if (!shouldRun && _taskbarClock.IsRunning) _taskbarClock.Stop();
    }

    private void OnDaemonStateChanged()
    {
        if (_closed) return;
        UpdateTaskbar();
        UpdateMiniPlayer();
        RefreshTray();
        SyncTaskbarClock();
    }

    private void OnDaemonJobsChanged()
    {
        if (_closed) return;
        _jobsTimer.Stop();
        _jobsTimer.Start();
    }

    private void OnDaemonResynced()
    {
        if (_closed) return;
        _ = RefreshJobsAsync();
        _ = Extras.RefreshJamAsync();
        _banners?.Resync();
    }

    private void OnRootPointerPressed(object sender, PointerRoutedEventArgs args)
    {
        if (_firstRun is not null || IsMiniPlayerOpen) return;
        var props = args.GetCurrentPoint(Root).Properties;
        if (props.IsXButton1Pressed)
        {
            GoBack();
            args.Handled = true;
        }
        else if (props.IsXButton2Pressed)
        {
            GoForward();
            args.Handled = true;
        }
    }

    private void OnRootSizeChanged(object sender, SizeChangedEventArgs args)
    {
        if (_closed) return;
        UpdateKopuzTopBarDensity(args.NewSize.Width);
        UpdateResponsivePanes(args.NewSize.Width);
    }

    private void ConfigureMinWindowSize()
    {
        if (_mini || AppWindow.Presenter is not OverlappedPresenter { State: OverlappedPresenterState.Restored }) return;
        var scale = GetWindowScale();
        var minW = (int)Math.Round(560 * scale);
        var minH = (int)Math.Round(480 * scale);
        var size = AppWindow.Size;
        if (size.Width < minW || size.Height < minH)
            AppWindow.Resize(new SizeInt32(Math.Max(size.Width, minW), Math.Max(size.Height, minH)));
    }

    private double GetWindowScale()
    {
        var hwnd = Win32Interop.GetWindowFromWindowId(AppWindow.Id);
        var dpi = GetDpiForWindow(hwnd);
        return dpi > 0 ? dpi / 96.0 : 1.0;
    }

    private void RestoreWindowBounds()
    {
        var scale = GetWindowScale();
        try
        {
            if (File.Exists(WindowBoundsPath))
            {
                var saved = JsonSerializer.Deserialize<WindowStateRecord>(File.ReadAllText(WindowBoundsPath));
                if (saved is { Width: >= 480, Height: >= 400 })
                {
                    var rect = new RectInt32(saved.X, saved.Y, saved.Width, saved.Height);
                    var area = DisplayArea.GetFromRect(rect, DisplayAreaFallback.Nearest).WorkArea;
                    var w = Math.Clamp(saved.Width, Math.Min((int)Math.Round(560 * scale), area.Width), area.Width);
                    var h = Math.Clamp(saved.Height, Math.Min((int)Math.Round(480 * scale), area.Height), area.Height);
                    var x = Math.Clamp(saved.X, area.X, area.X + Math.Max(0, area.Width - w));
                    var y = Math.Clamp(saved.Y, area.Y, area.Y + Math.Max(0, area.Height - h));
                    _normalBounds = new RectInt32(x, y, w, h);
                    AppWindow.MoveAndResize(_normalBounds.Value);
                    if (saved.Maximized && AppWindow.Presenter is OverlappedPresenter maxPresenter)
                        maxPresenter.Maximize();
                    return;
                }
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
        }

        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var width = Math.Min((int)Math.Round(1320 * scale), work.Width);
        var height = Math.Min((int)Math.Round(860 * scale), work.Height);
        var cx = work.X + Math.Max(0, (work.Width - width) / 2);
        var cy = work.Y + Math.Max(0, (work.Height - height) / 2);
        _normalBounds = new RectInt32(cx, cy, width, height);
        AppWindow.MoveAndResize(_normalBounds.Value);
    }

    private void SaveWindowBounds()
    {
        if (_closed || _normalBounds is not { } bounds) return;
        var maximized = AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Maximized };
        try
        {
            Directory.CreateDirectory(SettingsDirectory);
            var tmp = WindowBoundsPath + ".tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(new WindowStateRecord(bounds.X, bounds.Y, bounds.Width, bounds.Height, maximized)));
            File.Move(tmp, WindowBoundsPath, overwrite: true);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
        }
    }

    private void UpdateTaskbar()
    {
        if (_closed || _taskbar is null) return;
        _taskbar.Update(Daemon.Playing, Daemon.CanTransport);
        var track = Daemon.Connected ? Daemon.Track : null;
        var hasError = Daemon.State?.Error is not null;
        var loading = Daemon.State?.Intent?.Loading is not null;
        var duration = track is { HasDurationMs: true } && track.Kind != TrackKind.Radio ? track.DurationMs : 0;
        _taskbar.Progress(Daemon.PositionMs, duration, Daemon.Playing, hasError, loading);
    }

    private void SyncTrayState()
    {
        if (Session.Config?.MinimizeToTray != true && AppWindow.IsVisible && _tray is not null)
        {
            _tray.Dispose();
            _tray = null;
        }
        else
        {
            RefreshTray();
        }
    }

    private void RefreshTray()
    {
        if (_tray is null || _closed) return;
        var track = Daemon.Connected ? Daemon.Track : null;
        var summary = track is not null ? Format.Join(track.Title, track.Artist) : null;
        _tray.Refresh(Daemon.Playing, Daemon.CanTransport, summary, Root.ActualTheme);
    }

    /// <summary>With the tray setting on, closing hides the window and the music keeps playing.</summary>
    private void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        SaveWindowBounds();
        WindowLog.Write($"closing quit={_quitting} tray={Session.Config?.MinimizeToTray}");
        if (_quitting || Session.Config?.MinimizeToTray != true) return;
        args.Cancel = true;
        _tray ??= new Tray(
            ToggleFromTray,
            () => { if (Daemon.CanTransport) Daemon.Previous(); },
            () => { if (Daemon.CanTransport) Daemon.Toggle(); },
            () => { if (Daemon.CanTransport) Daemon.Next(); },
            QuitFromTray);
        RefreshTray();
        _nowPlaying?.SetWindowVisible(false);
        Art.Trim(8 * 1024 * 1024);
        AppWindow.Hide();
        SyncTaskbarClock();
    }

    private void ToggleFromTray()
    {
        if (AppWindow.IsVisible && AppWindow.Presenter is not OverlappedPresenter { State: OverlappedPresenterState.Minimized })
            AppWindow.Hide();
        else
            ShowFromTray();
    }

    private void ShowFromTray()
    {
        BringToFront();
        _nowPlaying?.SetWindowVisible(true);
        UpdateTaskbar();
        SyncTaskbarClock();
    }

    private void QuitFromTray()
    {
        _quitting = true;
        // Defer Close() out of the tray menu callback so H.NotifyIcon's message window unwinds cleanly.
        DispatcherQueue.TryEnqueue(() =>
        {
            if (!_closed) Close();
        });
    }

    internal void QuitForUpdate()
    {
        if (_closed) return;
        _quitting = true;
        Close();
    }

    internal void ExitMiniPlayerIfOpen()
    {
        if (!IsMiniPlayerOpen) return;
        try { AppWindow.SetPresenter(AppWindowPresenterKind.Default); }
        catch (COMException) { }
    }

    private void OnColorsChanged(UISettings sender, object args) => DispatcherQueue.TryEnqueue(() =>
    {
        var hc = global::Kopuz.Theme.HighContrast;
        var force = hc != _lastHighContrast;
        _lastHighContrast = hc;
        ApplyTheme(force: force);
    });

    private void OnClosed(object sender, WindowEventArgs args)
    {
        WindowLog.Write("closed: disposing");
        SaveWindowBounds();
        _closed = true;
        _colors.ColorValuesChanged -= OnColorsChanged;
        Session.ConfigChanged -= OnSessionConfigChanged;
        Session.SourceChanged -= UpdateSource;
        Session.PlaylistsChanged -= UpdatePlaylists;
        Session.NetworkChanged -= UpdateSource;
        Session.FavoritesChanged -= UpdateMiniFavorite;
        if (_shellBuilt)
        {
            Session.PlaylistsChanged -= UpdatePlaylistsPanel;
            Session.SourceChanged -= OnKopuzSourceChanged;
        }
        Daemon.PropertyChanged -= OnDaemonChanged;
        Daemon.TrackChanged -= OnDaemonTrackChanged;
        Daemon.StateChanged -= OnDaemonStateChanged;
        Daemon.Noticed -= OnDaemonNotice;
        Daemon.JobsChanged -= OnDaemonJobsChanged;
        Daemon.Resynced -= OnDaemonResynced;
        SponsorBlock.SegmentsChanged -= SyncTaskbarClock;
        _taskbarClock?.Stop();
        _heartbeatClock?.Stop();
        _taskbar?.Dispose();
        Art.Clear();
        SongToasts.Unregister();
        _tray?.Dispose();
        _tray = null;
        AppWindow.Closing -= OnAppWindowClosing;
        _noticeTimer.Stop();
        _jobsTimer.Stop();
        _boundsTimer.Stop();
        AppWindow.Changed -= OnAppWindowChanged;
        _dynamicTheme?.Cancel();
        _suggestions?.Cancel();
        Daemon.PauseOnQuit();
        Session.Stop();
        _lifetime.Cancel();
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
        Identity.SizeChanged += (_, _) => UpdateDragRegions();
        SourceButton.SizeChanged += (_, _) => UpdateDragRegions();
        SearchBox.SizeChanged += (_, _) => UpdateDragRegions();
    }

    private void UpdateTitleBarActivation()
    {
        var opacity = _active ? 1.0 : 0.6;
        AppTitle.Opacity = opacity;
        Identity.Opacity = opacity;
        BackButton.Opacity = opacity;
        SourceButton.Opacity = opacity;
    }

    private void OnTitleBarMirrored(object? sender, object args)
    {
        AppTitleBar.LayoutUpdated -= OnTitleBarMirrored;
        UpdateDragRegions();
    }

    private (int Count, double Scale)? _lastRegions;

    internal void UpdateDragRegions()
    {
        if (_closed) return;
        if (AppTitleBar.XamlRoot is null) return;
        if (AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized }) return;
        var scale = AppTitleBar.XamlRoot.RasterizationScale;
        var left = Math.Max(4, AppWindow.TitleBar.LeftInset / scale);
        var right = AppWindow.TitleBar.RightInset / scale;
        var rtl = AppTitleBar.FlowDirection == FlowDirection.RightToLeft;
        LeadingInset.Width = new GridLength(rtl ? right : left);
        TrailingInset.Width = new GridLength(rtl ? left : right);
        var rects = new List<RectInt32>();
        if (_palette is { IsOpen: true } && AppTitleBar.ActualWidth > 0 && AppTitleBar.ActualHeight > 0)
        {
            // When CommandPalette is open, let clicks on the top 48px scrim dismiss it instead of dragging the window.
            rects.Add(new RectInt32(0, 0, (int)Math.Round(AppTitleBar.ActualWidth * scale), (int)Math.Round(AppTitleBar.ActualHeight * scale)));
        }
        else if (MiniPlayer.Visibility != Visibility.Visible)
        {
            foreach (FrameworkElement element in new FrameworkElement[] { BackButton, SearchBox, SourceButton })
            {
                if (element.Visibility != Visibility.Visible || element.ActualWidth <= 0) continue;
                var bounds = element.TransformToVisual(null).TransformBounds(new Windows.Foundation.Rect(0, 0, element.ActualWidth, element.ActualHeight));
                rects.Add(new RectInt32((int)Math.Round(bounds.X * scale), (int)Math.Round(bounds.Y * scale),
                    (int)Math.Round(bounds.Width * scale), (int)Math.Round(bounds.Height * scale)));
            }
        }
        var changed = _lastRegions != (rects.Count, scale);
        if (changed) WindowLog.Write($"setting drag regions count={rects.Count} scale={scale}");
        try
        {
            InputNonClientPointerSource.GetForWindowId(AppWindow.Id).SetRegionRects(NonClientRegionKind.Passthrough, rects.ToArray());
        }
        catch (COMException)
        {
        }
        _lastRegions = (rects.Count, scale);
    }

    private void UpdateCaptionColors()
    {
        if (_closed) return;
        var bar = AppWindow.TitleBar;
        if (global::Kopuz.Theme.HighContrast)
        {
            bar.ButtonBackgroundColor = bar.ButtonInactiveBackgroundColor = null;
            bar.ButtonForegroundColor = bar.ButtonInactiveForegroundColor = null;
            bar.ButtonHoverBackgroundColor = bar.ButtonHoverForegroundColor = null;
            bar.ButtonPressedBackgroundColor = bar.ButtonPressedForegroundColor = null;
            return;
        }
        var immersive = NowPlayingHost.Visibility == Visibility.Visible || MiniPlayer.Visibility == Visibility.Visible;
        bar.ButtonBackgroundColor = bar.ButtonInactiveBackgroundColor = Colors.Transparent;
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
            ApplyTheme(force: true);
            _ = RefreshDynamicThemeAsync();
            UiText.Apply(Root);
        }
    }

    private void ApplyShellBorders()
    {
        var kopuz = _look == Look.Kopuz;
        var rtl = Root.FlowDirection == FlowDirection.RightToLeft;
        var topBar = Session.Config?.PlayerBarPosition == PlayerBarPosition.Top;
        var topEdge = topBar ? 0 : 1;
        FrameHost.CornerRadius = kopuz || topBar ? new CornerRadius(0)
            : rtl ? new CornerRadius(0, 8, 0, 0) : new CornerRadius(8, 0, 0, 0);
        FrameHost.BorderThickness = kopuz ? new Thickness(0)
            : rtl ? new Thickness(0, topEdge, 1, 0) : new Thickness(1, topEdge, 0, 0);
        PaneHost.BorderThickness = kopuz
            ? (rtl ? new Thickness(0, 0, 1, 0) : new Thickness(1, 0, 0, 0))
            : (rtl ? new Thickness(0, topEdge, 1, 0) : new Thickness(1, topEdge, 0, 0));
        PlaylistsPanel.BorderThickness = rtl ? new Thickness(1, 0, 0, 0) : new Thickness(0, 0, 1, 0);
    }

    /// <summary>The layout settings the Kopuz app shares: player bar position, the source switcher, animations.</summary>
    private void ApplyLayout()
    {
        if (Session.Config is not { } config || _closed) return;
        var top = config.PlayerBarPosition == PlayerBarPosition.Top;
        Grid.SetRow(Player, top ? 1 : 2);
        Grid.SetRow(Nav, top ? 2 : 1);
        Grid.SetRow(Notice, top ? 2 : 1);
        Root.RowDefinitions[1].Height = top ? GridLength.Auto : new GridLength(1, GridUnitType.Star);
        Root.RowDefinitions[2].Height = top ? new GridLength(1, GridUnitType.Star) : GridLength.Auto;
        Player.BorderOnTop = !top;
        if (_firstRun is null)
            SourceButton.Visibility = config.ShowSourceToggle && NowPlayingHost.Visibility != Visibility.Visible ? Visibility.Visible : Visibility.Collapsed;
        if (_reduceAnimations != config.ReduceAnimations)
        {
            _reduceAnimations = config.ReduceAnimations;
            ContentFrame.ContentTransitions = config.ReduceAnimations ? null : new TransitionCollection { new NavigationThemeTransition() };
        }
        var language = WireText.ActiveLocale;
        WireText.ApplyLanguage(config.Language);
        var direction = WireText.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
        if (Root.FlowDirection != direction)
        {
            Root.FlowDirection = direction;
            AppTitleBar.LayoutUpdated -= OnTitleBarMirrored;
            AppTitleBar.LayoutUpdated += OnTitleBarMirrored;
        }
        ApplyShellBorders();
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
            if (_nowPlaying is not null) UiText.Apply(_nowPlaying);
            UpdateSource();
            UpdateMiniPlayer();
            Player.RefreshLanguage();
            Side.RefreshLanguage();
            _banners?.RefreshLanguage();
            _taskbar?.RefreshLanguage();
            RefreshTray();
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
        _dynamicTheme?.Cancel();
        if (_look != Look.Kopuz || mode is not ("album-art" or "live")) return;
        CancellationTokenSource cts;
        try { cts = CancellationTokenSource.CreateLinkedTokenSource(Lifetime); }
        catch (ObjectDisposedException) { return; }
        _dynamicTheme = cts;
        try
        {
            var palette = mode == "live"
                ? global::Kopuz.Theme.LoadLiveFilePalette(Session.Config?.LiveThemePath)
                    ?? await global::Kopuz.Theme.ExtractTrackPaletteAsync(Daemon.Track, mode, cts.Token)
                : await global::Kopuz.Theme.ExtractTrackPaletteAsync(Daemon.Track, mode, cts.Token);
            if (!cts.IsCancellationRequested && _look == Look.Kopuz && Session.Config?.Theme == mode)
            {
                if (palette is not null) Palette.Live = palette;
                ApplyTheme(force: true);
            }
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
        }
        finally
        {
            if (ReferenceEquals(_dynamicTheme, cts)) _dynamicTheme = null;
            cts.Dispose();
        }
    }

    internal void ToggleDebugOverlay()
    {
        if (IsMiniPlayerOpen) return;
        if (_debugOverlay is null)
        {
            _debugOverlay = new DebugOverlay();
            Grid.SetRowSpan(_debugOverlay, 3);
            Root.Children.Add(_debugOverlay);
        }
        _debugOverlay.SetTopOffset(_look == Look.Kopuz ? 96 : 56);
        _debugOverlay.Toggle();
    }

    internal Palette CurrentPalette => Palette.Resolve(Session.Config?.Theme, Session.Config);

    internal void ApplyTheme(bool force = false)
    {
        if (_applyingTheme || _closed) return;
        _applyingTheme = true;
        try
        {
            var highContrast = global::Kopuz.Theme.HighContrast;
            var palette = !highContrast && _look == Look.Kopuz ? CurrentPalette : null;
            var requested = highContrast
                ? ElementTheme.Default
                : palette is null ? _theme : palette.Dark ? ElementTheme.Dark : ElementTheme.Light;
            var dark = requested switch
            {
                ElementTheme.Dark => true,
                ElementTheme.Light => false,
                _ => Palette.Luminance(_colors.GetColorValue(UIColorType.Background)) < 0.5,
            };
            var accentColor = _colors.GetColorValue(UIColorType.Accent);
            var hcScheme = highContrast ? _accessibility.HighContrastScheme : "";
            var key = $"{palette?.Name}|{palette?.GetHashCode()}|{dark}|{requested}|{highContrast}|{accentColor}|{hcScheme}";
            if (!force && key == _appliedKey) return;
            _appliedKey = key;

            global::Kopuz.Theme.Fill(Root.Resources, palette, dark, notify: false);
            if (palette is null && !highContrast)
            {
                if (MicaController.IsSupported())
                {
                    if (SystemBackdrop is not MicaBackdrop)
                        SystemBackdrop = new MicaBackdrop { Kind = MicaKind.Base };
                    Root.Background = null;
                }
                else if (DesktopAcrylicController.IsSupported())
                {
                    if (SystemBackdrop is not DesktopAcrylicBackdrop)
                        SystemBackdrop = new DesktopAcrylicBackdrop();
                    Root.Background = null;
                }
                else
                {
                    SystemBackdrop = null;
                    Root.Background = global::Kopuz.Theme.Brush("ApplicationPageBackgroundThemeBrush");
                }
            }
            else
            {
                SystemBackdrop = null;
                if (highContrast) Root.ClearValue(Panel.BackgroundProperty);
                else Root.Background = new SolidColorBrush(Palette.Parse(palette!.Bg));
            }

            if (Root.RequestedTheme != requested || palette is not null)
            {
                var previous = Root.RequestedTheme;
                if (previous == requested && palette is not null)
                    Root.RequestedTheme = dark ? ElementTheme.Light : ElementTheme.Dark;
                Root.RequestedTheme = requested;
            }

            UpdateCaptionColors();
            ApplyShell();
            ApplyShellBorders();
            UpdateSource();
            global::Kopuz.Theme.NotifyChanged();
        }
        finally
        {
            _applyingTheme = false;
        }
    }

    // ---- Navigation ----

    internal void Navigate(Type page, object? parameter = null, bool forceReload = false)
    {
        if (_nowPlaying is not null && NowPlayingHost.Visibility == Visibility.Visible) ShowNowPlaying(false);
        if (!forceReload && ContentFrame.CurrentSourcePageType == page && SameNavigationParameter(CurrentParameter, parameter))
            return;
        CurrentParameter = parameter;
        var reduce = Session.Config?.ReduceAnimations == true;
        NavigationTransitionInfo transition = reduce
            ? new SuppressNavigationTransitionInfo()
            : page == typeof(DetailPage) || page == typeof(Pages.ArtistPage) || page == typeof(SearchPage)
                ? new DrillInNavigationTransitionInfo()
                : new EntranceNavigationTransitionInfo();
        ContentFrame.Navigate(page, parameter, transition);
    }

    private static bool SameNavigationParameter(object? a, object? b)
    {
        if (Equals(a, b)) return true;
        if (a is ArtistInfo aa && b is ArtistInfo ba && aa.Key.Length > 0 && ba.Key.Length > 0)
            return aa.Key == ba.Key;
        return false;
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
        if (args.SourcePageType == typeof(SearchPage) && args.Parameter is string query && SearchBox.Text != query)
            SearchBox.Text = query;
        SelectSection((args.Content as KopuzPage)?.Section);
        UpdateKopuzChrome((args.Content as KopuzPage)?.Section);
        if (_look == Look.Kopuz && PlaylistsPanel.Visibility == Visibility.Visible) UpdatePlaylistsPanel();
    }

    private void SelectSection(string? section)
    {
        _selecting = true;
        try
        {
            if (section is not null && section.StartsWith("playlist:", StringComparison.Ordinal) && Nav.IsPaneOpen)
                PlaylistsItem.IsExpanded = true;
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
        ShowNotice(WireText.T("Couldn't open that page."), InfoBarSeverity.Error);
        args.Handled = true;
    }

    private void OnBack(object sender, RoutedEventArgs args) => GoBack();

    internal void GoBack()
    {
        if (_firstRun is not null || IsMiniPlayerOpen) return;
        if (NowPlayingHost.Visibility == Visibility.Visible)
        {
            ShowNowPlaying(false);
            return;
        }
        if (ContentFrame.CanGoBack) ContentFrame.GoBack();
    }

    internal void GoForward()
    {
        if (_firstRun is not null || IsMiniPlayerOpen) return;
        if (NowPlayingHost.Visibility == Visibility.Visible) ShowNowPlaying(false);
        if (ContentFrame.CanGoForward) ContentFrame.GoForward();
    }

    // ---- Playlists in the pane ----

    private void UpdatePlaylists()
    {
        var playlists = Session.Playlists.Playlists;
        var canEdit = Session.CanEditPlaylists;
        var key = $"{canEdit}|{WireText.ActiveLocale}|{string.Join('\u001f', playlists.Select(p => $"{p.Id}\u001e{p.Name}"))}";
        if (key == _playlistsMenuKey) return;
        _playlistsMenuKey = key;
        PlaylistsItem.MenuItems.Clear();
        foreach (var playlist in playlists)
        {
            var item = new NavigationViewItem
            {
                Content = playlist.Name, Tag = $"playlist:{playlist.Id}",
                Icon = new FontIcon { Glyph = "\uE8FD" },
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
        if (canEdit)
            PlaylistsItem.MenuItems.Add(new NavigationViewItem
            {
                Content = WireText.T("New playlist…"), Tag = "NewPlaylist", SelectsOnInvoked = false,
                Icon = new FontIcon { Glyph = "\uE710" },
            });
        SelectSection((ContentFrame.Content as KopuzPage)?.Section);
    }

    // ---- Connection and source ----

    private void OnDaemonChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName is nameof(Daemon.Playing) or nameof(Daemon.Connected))
            WindowLog.Write($"daemon connected={Daemon.Connected} playing={Daemon.Playing}");
        if (args.PropertyName is nameof(Daemon.Connected) or nameof(Daemon.Status) or nameof(Daemon.Phase))
        {
            UpdateConnection();
            if (args.PropertyName == nameof(Daemon.Connected) && Daemon.Connected)
                _ = SponsorBlock.LoadAsync(Daemon.Track);
        }
        if (args.PropertyName is nameof(Daemon.CommandError) && Daemon.CommandError.Length > 0)
            ShowNotice(Daemon.CommandError, InfoBarSeverity.Error);
    }

    private void OnConnectionRetry(object sender, RoutedEventArgs args) => Daemon.RetryNow();

    private void UpdateConnection()
    {
        var connected = Daemon.Connected;
        ConnectionBar.IsOpen = !connected;
        if (!connected)
        {
            var terminal = Daemon.Phase is DaemonConnectionPhase.DaemonMissing or DaemonConnectionPhase.PipeOwnershipError or DaemonConnectionPhase.ProtoMismatch;
            ConnectionBar.Severity = terminal ? InfoBarSeverity.Error : InfoBarSeverity.Warning;
            ConnectionBar.Title = WireText.T(terminal ? "Couldn't connect to Kopuz" : "Connecting to Kopuz");
            ConnectionBar.Message = WireText.T(Daemon.Status.Length > 0 ? Daemon.Status : "Starting the Kopuz service…");
            ConnectionProgress.IsIndeterminate = !terminal;
            ConnectionProgress.Visibility = terminal ? Visibility.Collapsed : Visibility.Visible;
            ConnectionRetryButton.Content = WireText.T("Retry");
            ConnectionRetryButton.Visibility = Visibility.Visible;
            _jobsGeneration++;
            ActivityBadge.Visibility = KopuzActivityBadge.Visibility = Visibility.Collapsed;
            UpdatePlaylists();
        }
        else
        {
            ConnectionProgress.IsIndeterminate = false;
            _ = CheckFirstRunAsync();
            _ = RefreshJobsAsync();
            _ = Extras.RefreshJamAsync();
            _ = Extras.DrainListenLinksAsync();
        }
        UpdateSource();
        UpdateMiniPlayer();
        RefreshTray();
    }

    private void UpdateSource()
    {
        var source = Session.Source;
        var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
        var label = !Daemon.Connected ? WireText.T("Connecting…") : source?.Name ?? WireText.T("No source");
        var labelChanged = SourceText.Text != label;
        if (labelChanged) SourceText.Text = label;
        var spoken = offline ? $"{WireText.T("Source")}: {label} ({WireText.T("Offline")})" : $"{WireText.T("Source")}: {label}";
        AutomationProperties.SetName(SourceButton, spoken);
        StatusDot.Fill = global::Kopuz.Theme.Brush(
            !Daemon.Connected ? "SystemFillColorCautionBrush"
            : source?.State == SourceState.AuthExpired ? "SystemFillColorCriticalBrush"
            : offline ? "SystemFillColorCautionBrush"
            : "SystemFillColorSuccessBrush");
        var offlineVis = offline ? Visibility.Visible : Visibility.Collapsed;
        var offlineChanged = OfflineBadge.Visibility != offlineVis;
        if (offlineChanged) OfflineBadge.Visibility = offlineVis;
        var showDiscover = Session.Capabilities.Discover || Session.Capabilities.CompletePlayHistory;
        DiscoverItem.Visibility = showDiscover ? Visibility.Visible : Visibility.Collapsed;
        GenresItem.Visibility = Session.HasGenres ? Visibility.Visible : Visibility.Collapsed;
        if (!showDiscover && ContentFrame.Content is DiscoverPage) Navigate(typeof(HomePage));
        UpdatePlaylists();
        if (labelChanged || offlineChanged) UpdateDragRegions();
    }

    private void OnSourceMenuOpening(object? sender, object args)
    {
        SourceMenu.Items.Clear();
        if (!Daemon.Connected)
        {
            SourceMenu.Items.Add(new MenuFlyoutItem { Text = "Waiting for Kopuz…", IsEnabled = false });
            UiText.Apply(SourceMenu);
            return;
        }
        foreach (var source in Session.Sources)
        {
            var suffix = source.State == SourceState.AuthExpired ? $" ({WireText.T("Sign in again")})"
                : source.State == SourceState.Offline ? $" ({WireText.T("Offline")})"
                : "";
            var item = new RadioMenuFlyoutItem
            {
                Text = source.Name + suffix, GroupName = "sources", IsChecked = source.Active, Tag = "data",
            };
            item.Click += (_, _) =>
            {
                if (!source.Active) _ = SelectSourceAsync(source.Id);
            };
            SourceMenu.Items.Add(item);
        }
        SourceMenu.Items.Add(new MenuFlyoutSeparator());
        var offline = Session.Network is { } network && network.OfflineMode != OfflineMode.Off;
        var offlineItem = new ToggleMenuFlyoutItem { Text = "Offline mode", IsChecked = offline, Icon = new FontIcon { Glyph = "\uE871" } };
        offlineItem.Click += (_, _) => _ = SetOfflineAsync(offlineItem.IsChecked);
        SourceMenu.Items.Add(offlineItem);
        Actions.Add(SourceMenu, "Manage sources", "\uE8F1", () => Navigate(typeof(SourcesPage)));
        UiText.Apply(SourceMenu);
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
            ActivityBadge.Visibility = KopuzActivityBadge.Visibility = running > 0 ? Visibility.Visible : Visibility.Collapsed;
            ActivityBadge.Value = KopuzActivityBadge.Value = running;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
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
        await Task.Delay(180);
        if (!_closed && !_languageRead) RevealRoot();
    }

    internal void ShowNotice(string message, InfoBarSeverity severity = InfoBarSeverity.Informational, string? actionLabel = null, Action? action = null, bool persistent = false)
    {
        if (_closed || string.IsNullOrWhiteSpace(message)) return;
        // Don't let low-priority informational toasts clobber an active error notice.
        if (Notice.IsOpen && _currentNoticeSeverity == InfoBarSeverity.Error && severity == InfoBarSeverity.Informational)
            return;
        _currentNoticeSeverity = severity;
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
        if (!persistent)
        {
            _noticeTimer.Interval = TimeSpan.FromSeconds(severity == InfoBarSeverity.Error ? 12 : 5);
            _noticeTimer.Start();
        }
    }

    private void OnNoticeClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        _noticeTimer.Stop();
        _currentNoticeSeverity = InfoBarSeverity.Informational;
    }

    private void OnDaemonNotice(Notice notice)
    {
        if (notice.Code == "spotify_pairing_done")
        {
            Notice.IsOpen = false;
            return;
        }
        var text = notice.HasMessage && notice.Message.Length > 0
            ? notice.Message
            : notice.Code switch
            {
                "play_queue_adopted" => WireText.T("Play queue restored."),
                "favorite_push_rejected" => WireText.T("Couldn't sync favorite change to the server."),
                _ => WireText.Render(new Text { Kind = TextKind.Key, Value = notice.Code }, notice.Code),
            };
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
        if (NowPlayingHost.Visibility == Visibility.Visible && _nowPlaying is not null)
        {
            _nowPlaying.SelectSide(pane);
            return;
        }
        _pane = pane;
        Player.SetPane(pane);
        var open = pane != SidePane.None;
        PaneHost.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        PaneColumn.Width = open ? new GridLength(Math.Min(360, Math.Max(280, Root.ActualWidth * 0.36))) : new GridLength(0);
        if (open && _look == Look.Kopuz && Root.ActualWidth > 0 && Root.ActualWidth < 960 && PlaylistsPanel.Visibility == Visibility.Visible)
        {
            PlaylistsPanel.Visibility = Visibility.Collapsed;
            LibraryColumn.Width = new GridLength(0);
            KopuzPlaylistsToggle.IsChecked = false;
        }
        Side.Show(pane);
    }

    private void UpdateResponsivePanes(double width)
    {
        if (width <= 0) return;
        if (_pane != SidePane.None)
            PaneColumn.Width = new GridLength(Math.Min(360, Math.Max(280, width * 0.36)));
        if (_look == Look.Kopuz && width < 960 && _pane != SidePane.None && PlaylistsPanel.Visibility == Visibility.Visible)
        {
            PlaylistsPanel.Visibility = Visibility.Collapsed;
            LibraryColumn.Width = new GridLength(0);
            KopuzPlaylistsToggle.IsChecked = false;
        }
    }

    // ---- Now playing ----

    internal void ShowNowPlaying(bool show)
    {
        if (_firstRun is not null || IsMiniPlayerOpen) return;
        if (show)
        {
            if (_nowPlaying is null)
            {
                _nowPlaying = new NowPlayingView();
                NowPlayingHost.Children.Add(_nowPlaying);
                UiText.Apply(_nowPlaying);
            }
            _focusBeforeNowPlaying = Root.XamlRoot is not null ? FocusManager.GetFocusedElement(Root.XamlRoot) as DependencyObject : null;
            _paneBeforeNowPlaying = _pane;
            if (_pane != SidePane.None) Side.Show(SidePane.None);
            Grid.SetRow(NowPlayingHost, 0);
            Grid.SetRowSpan(NowPlayingHost, 3);
            NowPlayingHost.Visibility = Visibility.Visible;
            Nav.IsEnabled = false;
            Player.IsEnabled = false;
            Canvas.SetZIndex(AppTitleBar, 3);
            AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;
            BackButton.Visibility = SearchBox.Visibility = SourceButton.Visibility = Identity.Visibility = Visibility.Collapsed;
            _nowPlaying.Activate();
        }
        else
        {
            NowPlayingHost.Visibility = Visibility.Collapsed;
            Nav.IsEnabled = true;
            Player.IsEnabled = true;
            Canvas.SetZIndex(AppTitleBar, 2);
            AppWindow.TitleBar.PreferredHeightOption = _look == Look.Kopuz ? TitleBarHeightOption.Standard : TitleBarHeightOption.Tall;
            BackButton.Visibility = _look == Look.Kopuz ? Visibility.Collapsed : Visibility.Visible;
            SearchBox.Visibility = SourceButton.Visibility = Identity.Visibility = Visibility.Visible;
            BackButton.IsEnabled = ContentFrame.CanGoBack;
            _nowPlaying?.Deactivate();
            if (_paneBeforeNowPlaying != SidePane.None) Side.Show(_paneBeforeNowPlaying);
            if (_focusBeforeNowPlaying is Control prev && prev.IsEnabled && prev.Visibility == Visibility.Visible)
                prev.Focus(FocusState.Programmatic);
            _focusBeforeNowPlaying = null;
        }
        ApplyLayout();
        UpdateCaptionColors();
        UpdateDragRegions();
    }

    // ---- Mini player ----

    internal void EnterMiniPlayer()
    {
        if (_firstRun is not null) return;
        try
        {
            _wasMaximizedBeforeMini = AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Maximized };
            if (NowPlayingHost.Visibility == Visibility.Visible) ShowNowPlaying(false);
            var presenter = CompactOverlayPresenter.Create();
            presenter.InitialSize = CompactOverlaySize.Medium;
            AppWindow.SetPresenter(presenter);
        }
        catch (COMException)
        {
            ShowNotice("Windows couldn't open the mini player.", InfoBarSeverity.Error);
        }
    }

    private void OnLeaveMiniPlayer(object sender, RoutedEventArgs args)
    {
        try
        {
            AppWindow.SetPresenter(AppWindowPresenterKind.Default);
            if (_wasMaximizedBeforeMini && AppWindow.Presenter is OverlappedPresenter presenter)
                presenter.Maximize();
        }
        catch (COMException)
        {
        }
    }

    private void OnMiniFavorite(object sender, RoutedEventArgs args)
    {
        if (Daemon.Track is { } track) Session.SetFavorite(track.Key, !Session.IsFavorite(track.Key));
    }

    private bool _mini;

    private void OnAppWindowChanged(AppWindow sender, AppWindowChangedEventArgs args)
    {
        if (_closed) return;
        if (args.DidVisibilityChange)
        {
            WindowLog.Write($"visibility {sender.IsVisible}");
            _nowPlaying?.SetWindowVisible(sender.IsVisible);
            if (sender.IsVisible) UpdateTaskbar();
            SyncTaskbarClock();
        }
        if ((args.DidSizeChange || args.DidPositionChange) && !_mini
            && sender.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Restored })
        {
            if (args.DidSizeChange) ConfigureMinWindowSize();
            _normalBounds = new RectInt32(sender.Position.X, sender.Position.Y, sender.Size.Width, sender.Size.Height);
            _boundsTimer.Stop();
            _boundsTimer.Start();
        }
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
                if (mini) _palette?.Close(restoreFocus: false);
                MiniPlayer.Visibility = mini ? Visibility.Visible : Visibility.Collapsed;
                MiniTransport.Active = mini;
                Nav.Visibility = Player.Visibility = AppTitleBar.Visibility = mini ? Visibility.Collapsed : Visibility.Visible;
                if (mini) SetTitleBar(MiniDrag);
                else SetTitleBar(AppTitleBar);
                if (mini) MiniTransport.ApplyLook(_look == Look.Kopuz);
                UpdateMiniPlayer();
            }
            UpdateCaptionColors();
            UpdateDragRegions();
        });
    }

    private void UpdateMiniPlayer()
    {
        if (MiniPlayer.Visibility != Visibility.Visible)
        {
            if (Art.GetKey(MiniBackdrop) is not null) Art.SetKey(MiniBackdrop, null);
            return;
        }
        var track = Daemon.Connected ? Daemon.Track : null;
        MiniTitle.Text = track?.Title ?? WireText.T("Nothing playing");
        MiniArtist.Text = track?.Artist ?? (Daemon.Connected ? "" : WireText.T("Not connected"));
        ToolTipService.SetToolTip(MiniTitle, track?.Title);
        ToolTipService.SetToolTip(MiniArtist, track?.Artist);
        Art.SetKey(MiniBackdrop, Art.For(track));
        UpdateMiniFavorite();
    }

    private void UpdateMiniFavorite()
    {
        var track = Daemon.Connected ? Daemon.Track : null;
        var fav = track is not null && Session.IsFavorite(track.Key);
        MiniFavoriteButton.Visibility = track is not null && Session.FavoritesKnown ? Visibility.Visible : Visibility.Collapsed;
        MiniFavoriteButton.IsChecked = fav;
        MiniFavoriteGlyph.Glyph = fav ? "\uEB52" : "\uEB51";
        var label = WireText.T(fav ? "Remove from favorites" : "Add to favorites");
        AutomationProperties.SetName(MiniFavoriteButton, label);
        ToolTipService.SetToolTip(MiniFavoriteButton, label);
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
        CancellationTokenSource request;
        try { request = CancellationTokenSource.CreateLinkedTokenSource(Lifetime); }
        catch (ObjectDisposedException) { return; }
        _suggestions = request;
        try
        {
            await Task.Delay(150, request.Token);
            var suggestions = Daemon.Api.GetSearchSuggestionsAsync(new SearchSuggestionsRequest { Query = query }, cancellationToken: request.Token).ResponseAsync;
            var search = Daemon.Api.SearchAsync(new SearchRequest { Query = query }, cancellationToken: request.Token).ResponseAsync;
            var hits = new List<SearchHit>();
            try
            {
                hits.AddRange((await suggestions).Suggestions.Where(item => item.Text.Length > 0)
                    .DistinctBy(item => item.Text, StringComparer.CurrentCultureIgnoreCase).Take(4)
                    .Select(item => new SearchHit(item.Text, fromHistory: item.FromHistory)));
                if (!request.IsCancellationRequested && hits.Count > 0) sender.ItemsSource = hits.ToList();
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
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException || (error is RpcException && request.IsCancellationRequested))
        {
        }
        finally
        {
            if (ReferenceEquals(_suggestions, request)) _suggestions = null;
            request.Dispose();
        }
    }

    private void OnSuggestionChosen(AutoSuggestBox sender, AutoSuggestBoxSuggestionChosenEventArgs args)
    {
        // Keep UpdateTextOnSelect="False" intact so arrowing through suggestions does not overwrite typed input.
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
        sender.Text = query;
        RememberSearch(query);
        Navigate(typeof(SearchPage), query, forceReload: true);
    }

    private void FocusSearch()
    {
        if (_firstRun is not null || IsMiniPlayerOpen) return;
        if (NowPlayingHost.Visibility == Visibility.Visible) ShowNowPlaying(false);
        SearchBox.Focus(FocusState.Keyboard);
    }

    // ---- Keys ----

    private static bool IsAnyModifierPressed()
    {
        bool Down(Windows.System.VirtualKey k) =>
            InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        return Down(Windows.System.VirtualKey.Control) || Down(Windows.System.VirtualKey.Menu)
            || Down(Windows.System.VirtualKey.LeftWindows) || Down(Windows.System.VirtualKey.RightWindows);
    }

    private static bool IsTextInputFocused(XamlRoot? root) =>
        root is not null && FocusManager.GetFocusedElement(root) is TextBox or PasswordBox or AutoSuggestBox or RichEditBox or NumberBox or ComboBox;

    /// <summary>Space plays and pauses when no modifier or interactive control claims it, plus hardware media keys.</summary>
    private void OnRootKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Handled) return;
        switch (args.Key)
        {
            case Windows.System.VirtualKey.Space when _firstRun is null && _palette is not { IsOpen: true } && !Dialogs.IsOpen && !IsAnyModifierPressed():
            {
                var focused = Root.XamlRoot is not null ? FocusManager.GetFocusedElement(Root.XamlRoot) : null;
                if (focused is TextBox or PasswordBox or AutoSuggestBox or RichEditBox or NumberBox or ComboBox
                    or Microsoft.UI.Xaml.Controls.Primitives.ButtonBase or ToggleSwitch or Slider or Microsoft.UI.Xaml.Controls.Primitives.SelectorItem)
                    break;
                if (Daemon.CanTransport) Daemon.Toggle();
                args.Handled = true;
                break;
            }
            case Windows.System.VirtualKey.Escape when MiniPlayer.Visibility == Visibility.Visible:
                ExitMiniPlayerIfOpen();
                args.Handled = true;
                break;
            case Windows.System.VirtualKey.Escape when NowPlayingHost.Visibility == Visibility.Visible:
                ShowNowPlaying(false);
                args.Handled = true;
                break;
            case Windows.System.VirtualKey.F11 when NowPlayingHost.Visibility == Visibility.Visible:
                _nowPlaying?.ToggleFullscreen();
                args.Handled = true;
                break;
            case (Windows.System.VirtualKey)0xB3: // VK_MEDIA_PLAY_PAUSE
                if (Daemon.CanTransport) Daemon.Toggle();
                args.Handled = true;
                break;
            case (Windows.System.VirtualKey)0xB0: // VK_MEDIA_NEXT_TRACK
                if (Daemon.CanTransport) Daemon.Next();
                args.Handled = true;
                break;
            case (Windows.System.VirtualKey)0xB1: // VK_MEDIA_PREV_TRACK
                if (Daemon.CanTransport) Daemon.Previous();
                args.Handled = true;
                break;
            case (Windows.System.VirtualKey)0xB2: // VK_MEDIA_STOP
                if (Daemon.CanTransport) Daemon.Pause();
                args.Handled = true;
                break;
        }
    }
}
