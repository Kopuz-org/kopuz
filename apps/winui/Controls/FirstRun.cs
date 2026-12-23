using System.Runtime.InteropServices;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Kopuz.Controls;

/// <summary>
/// First-run setup over the whole window, as GPUI's guide: the language, your music, the look, playback, services and
/// privacy, then the way in. kopuzd remembers it is done under this frontend's own preferences, and skipping counts as done.
/// </summary>
public sealed class FirstRun : Grid
{
    private const string Frontend = "winui";
    private const string Key = "setup_complete";

    private static readonly (string Title, string Glyph)[] Steps =
    [
        ("Welcome", "\uE80F"), ("Your music", "\uE8D6"), ("Look", "\uE790"), ("Playback", "\uE768"),
        ("Services", "\uE71B"), ("Privacy", "\uE72E"), ("Ready", "\uE73E"),
    ];

    private readonly StackPanel _steps = new() { Spacing = 2 };
    private readonly ContentControl _body = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Top };
    private readonly ScrollViewer _scroller;
    private readonly Border _scrollerPadding;
    private readonly TextBlock _progress = new();
    private readonly Button _back = new() { Content = "Back", MinWidth = 96 };
    private readonly Button _next = new() { Content = "Continue", MinWidth = 120, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
    private readonly HyperlinkButton _skip = new() { Content = "Skip setup" };
    private readonly HyperlinkButton _footerSkip = new()
    {
        Content = "Skip setup",
        HorizontalAlignment = HorizontalAlignment.Left,
        VerticalAlignment = VerticalAlignment.Center,
        Visibility = Visibility.Collapsed,
    };
    private readonly Border _railBorder;
    private readonly Grid _footer;
    private readonly ColumnDefinition _railColumn;
    private readonly Action _closed;
    private readonly bool _revisit;
    private int _step;
    private int _maxStepReached;
    private bool _narrow;
    private bool _rebuilding;

    /// <summary>Shows setup when kopuzd has no record of it being done for this app; null when the check failed transiently.</summary>
    public static async Task<bool?> NeededAsync()
    {
        try
        {
            var prefs = await Session.Daemon.Api.GetFrontendPrefsAsync(new GetFrontendPrefsRequest { Frontend = Frontend }, cancellationToken: Session.Lifetime);
            return prefs.Prefs.FirstOrDefault(pref => pref.Key == Key)?.Value.Trim() != "true";
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return null;
        }
    }

    public static async Task<bool> StoreAsync(bool complete)
    {
        try
        {
            await Session.Daemon.Api.SetFrontendPrefsAsync(
                new SetFrontendPrefsRequest { Frontend = Frontend, Entries = { new PrefEntry { Key = Key, Value = complete ? "true" : "false" } } },
                cancellationToken: Session.Lifetime).ResponseAsync;
            return true;
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
            return true;
        }
        catch (RpcException error)
        {
            Session.Error(error);
            return false;
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    public FirstRun(Action closed, bool revisit = false)
    {
        _closed = closed;
        _revisit = revisit;
        TabFocusNavigation = KeyboardNavigationMode.Cycle;
        Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush");
        _railColumn = new ColumnDefinition { Width = new GridLength(288) };
        ColumnDefinitions.Add(_railColumn);
        ColumnDefinitions.Add(new ColumnDefinition());
        AutomationProperties.SetName(this, WireText.T("Set up Kopuz"));

        var rail = new Grid { Padding = new Thickness(24, 32, 24, 24), RowSpacing = 24 };
        rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        rail.RowDefinitions.Add(new RowDefinition());
        rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var brand = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        var logo = new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Kopuz.png")), Width = 36, Height = 36 };
        AutomationProperties.SetAccessibilityView(logo, AccessibilityView.Raw);
        brand.Children.Add(logo);
        brand.Children.Add(new StackPanel
        {
            VerticalAlignment = VerticalAlignment.Center,
            Children =
            {
                new TextBlock { Text = "Set up Kopuz", Style = Res("BodyStrongTextBlockStyle") },
                _progress,
            },
        });
        _progress.Style = Res("CaptionTextBlockStyle");
        _progress.Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush");
        rail.Children.Add(brand);
        SetRow(_steps, 1);
        rail.Children.Add(_steps);
        SetRow(_skip, 2);
        if (_revisit) _skip.Content = _footerSkip.Content = "Close";
        rail.Children.Add(_skip);
        _railBorder = new Border
        {
            BorderThickness = new Thickness(0, 0, 1, 0),
            Child = rail,
        };
        Children.Add(_railBorder);

        var page = new Grid();
        page.RowDefinitions.Add(new RowDefinition());
        page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _scrollerPadding = new Border { Padding = new Thickness(48, 40, 48, 32), Child = _body };
        _scroller = new ScrollViewer
        {
            Content = _scrollerPadding,
            HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        };
        page.Children.Add(_scroller);
        _footer = new Grid
        {
            Padding = new Thickness(48, 16, 48, 16), ColumnSpacing = 8,
            BorderThickness = new Thickness(0, 1, 0, 0),
        };
        _footer.ColumnDefinitions.Add(new ColumnDefinition());
        _footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        SetColumn(_footerSkip, 0);
        SetColumn(_back, 1);
        SetColumn(_next, 2);
        _footer.Children.Add(_footerSkip);
        _footer.Children.Add(_back);
        _footer.Children.Add(_next);
        SetRow(_footer, 1);
        page.Children.Add(_footer);
        SetColumn(page, 1);
        Children.Add(page);

        ApplyThemeBrushes();
        _back.Click += (_, _) => Go(_step - 1, moveFocus: true);
        _next.Click += (_, _) => { if (_step == Steps.Length - 1) _ = FinishAsync(); else Go(_step + 1, moveFocus: true); };
        _skip.Click += (_, _) => _ = FinishAsync();
        _footerSkip.Click += (_, _) => _ = FinishAsync();
        KeyDown += (_, args) =>
        {
            if (args.Key == Windows.System.VirtualKey.Escape && _revisit)
            {
                _closed();
                args.Handled = true;
            }
        };
        SizeChanged += (_, args) => ApplyWidth(args.NewSize.Width);
        Loaded += (_, _) =>
        {
            global::Kopuz.Theme.Changed += OnThemeChanged;
            ApplyThemeBrushes();
            ApplyWidth(ActualWidth);
            Go(0, moveFocus: false);
        };
        Unloaded += (_, _) => global::Kopuz.Theme.Changed -= OnThemeChanged;
    }

    private void ApplyWidth(double width)
    {
        if (width <= 0) return;
        _narrow = width < 840;
        _railBorder.Visibility = _narrow ? Visibility.Collapsed : Visibility.Visible;
        _railColumn.Width = _narrow ? new GridLength(0) : new GridLength(260);
        var pad = _narrow ? 24 : 48;
        _scrollerPadding.Padding = new Thickness(pad, _narrow ? 24 : 40, pad, 32);
        _footer.Padding = new Thickness(pad, 16, pad, 16);
        SyncSkipVisibility();
    }

    private void SyncSkipVisibility()
    {
        var show = _step < Steps.Length - 1;
        _skip.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        _footerSkip.Visibility = show && _narrow ? Visibility.Visible : Visibility.Collapsed;
    }

    private void ApplyThemeBrushes()
    {
        Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush");
        _progress.Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush");
        _railBorder.Background = global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush");
        _railBorder.BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush");
        _railBorder.BorderThickness = WireText.IsRtl ? new Thickness(1, 0, 0, 0) : new Thickness(0, 0, 1, 0);
        _footer.Background = global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush");
        _footer.BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush");
    }

    private void OnThemeChanged()
    {
        ApplyThemeBrushes();
        // Avoid rebuilding the active step when the user is picking a Look card so focus and scroll stay intact.
        if (_rebuilding) return;
        RebuildRail();
    }

    internal void RefreshLanguage()
    {
        AutomationProperties.SetName(this, WireText.T("Set up Kopuz"));
        _progress.Text = WireText.Format("Step { $step } of { $total }", new Dictionary<string, object?> { ["step"] = _step + 1, ["total"] = Steps.Length });
        RebuildRail();
        UiText.Apply(this);
    }

    private void RebuildRail()
    {
        _steps.Children.Clear();
        for (var i = 0; i < Steps.Length; i++)
        {
            var index = i;
            var current = i == _step;
            var done = i < _step;
            var reachable = i <= _maxStepReached && !current;
            var marker = new Border
            {
                Width = 28, Height = 28, CornerRadius = new CornerRadius(14), BorderThickness = new Thickness(done || current ? 0 : 1),
                BorderBrush = global::Kopuz.Theme.Brush("ControlStrongStrokeColorDefaultBrush"),
                Background = done || current ? global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush") : null,
                Child = done
                    ? new FontIcon { Glyph = "\uE73E", FontSize = 12, Foreground = global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush") }
                    : new TextBlock
                    {
                        Text = (i + 1).ToString(), Style = Res("CaptionTextBlockStyle"), HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
                        Foreground = global::Kopuz.Theme.Brush(current ? "TextOnAccentFillColorPrimaryBrush" : "TextFillColorSecondaryBrush"),
                    },
            };
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
            row.Children.Add(marker);
            row.Children.Add(new TextBlock
            {
                Text = WireText.T(Steps[i].Title), VerticalAlignment = VerticalAlignment.Center,
                FontWeight = current ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
                Foreground = global::Kopuz.Theme.Brush(current || done ? "TextFillColorPrimaryBrush" : "TextFillColorSecondaryBrush"),
            });
            var item = new Button
            {
                Content = row,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(10, 8, 10, 8),
                CornerRadius = new CornerRadius(6),
                Style = Res("SubtleButton"),
                IsEnabled = reachable || current,
                IsHitTestVisible = reachable,
                Background = current ? global::Kopuz.Theme.Brush("SubtleFillColorSecondaryBrush") : new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            };
            if (reachable) item.Click += (_, _) => Go(index, moveFocus: true);
            AutomationProperties.SetName(item, $"{WireText.T(Steps[i].Title)} ({i + 1}/{Steps.Length})");
            _steps.Children.Add(item);
        }
    }

    private void Go(int step, bool moveFocus)
    {
        _rebuilding = true;
        try
        {
            _step = Math.Clamp(step, 0, Steps.Length - 1);
            if (_step > _maxStepReached) _maxStepReached = _step;
            _progress.Text = WireText.Format("Step { $step } of { $total }", new Dictionary<string, object?> { ["step"] = _step + 1, ["total"] = Steps.Length });
            RebuildRail();
            _back.Visibility = _step == 0 ? Visibility.Collapsed : Visibility.Visible;
            _next.Content = _step == 0 ? "Get started" : _step == Steps.Length - 1 ? "Start listening" : "Continue";
            SyncSkipVisibility();
            _body.Content = _step switch
            {
                0 => Welcome(),
                1 => Music(),
                2 => LookStep(),
                3 => Playback(),
                4 => Services(),
                5 => Privacy(),
                _ => Ready(),
            };
            UiText.Apply(this);
            _scroller.ChangeView(null, 0, null, disableAnimation: true);
            if (moveFocus)
            {
                DispatcherQueue.TryEnqueue(() =>
                {
                    if (_body.Content is UIElement content && FrameworkElementAutomationPeer.FromElement(content) is { } peer)
                        peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
                });
            }
        }
        finally
        {
            _rebuilding = false;
        }
    }

    private async Task FinishAsync()
    {
        _next.IsEnabled = _skip.IsEnabled = _footerSkip.IsEnabled = false;
        try
        {
            if (_revisit || await StoreAsync(true)) _closed();
        }
        finally
        {
            _next.IsEnabled = _skip.IsEnabled = _footerSkip.IsEnabled = true;
        }
    }

    // ---- Steps ----

    private UIElement Welcome()
    {
        var config = Session.Config;
        var language = new ComboBox { Header = "Language", MinWidth = 240, MaxWidth = 360, HorizontalAlignment = HorizontalAlignment.Left };
        foreach (var (code, label) in WireText.AvailableLocales)
            language.Items.Add(new ComboBoxItem { Content = code == "auto" ? WireText.T(label) : label, Tag = code });
        var current = string.IsNullOrEmpty(config?.Language) ? "auto" : config!.Language;
        language.SelectedItem = language.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == current);
        language.SelectionChanged += (_, _) =>
        {
            if (language.SelectedItem is ComboBoxItem { Tag: string code }) _ = Pages.SettingsPage.ApplyAsync(new ConfigEdit { Language = code });
        };
        var logo = new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Kopuz.png")), Width = 96, Height = 96, VerticalAlignment = VerticalAlignment.Top };
        AutomationProperties.SetAccessibilityView(logo, AccessibilityView.Raw);
        var hero = new Grid { ColumnSpacing = 24 };
        hero.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        hero.ColumnDefinitions.Add(new ColumnDefinition());
        hero.Children.Add(logo);
        var words = Heading("Welcome to Kopuz", "Your music from this PC and your services, in one player. Everything here can be changed later in Settings.");
        words.Children.Add(language);
        SetColumn(words, 1);
        hero.Children.Add(words);
        var narrow = ActualWidth > 0 && ActualWidth < 960;
        return Stack(
            hero,
            Section("What you get"),
            Columns(narrow ? 1 : 3,
                Feature("\uE8F1", "One library", "Folders on this PC, YouTube Music, Jellyfin, Navidrome, Subsonic and more, side by side."),
                Feature("\uE8BD", "Lyrics and radio", "Word-by-word lyrics, mixes made from what you like, and radio from any song."),
                Feature("\uE7F4", "Made for Windows", "Mica, your accent color, taskbar controls and notifications.")));
    }

    private UIElement Music()
    {
        var sources = new Grid();
        void Show()
        {
            var cards = Session.Sources.Select(source =>
            {
                var status = source.Authenticated || source.Anonymous ? WireText.T("Connected") : WireText.T("Not signed in");
                var active = source.Active ? WireText.T("Active") : null;
                return (UIElement)Card(Row("\uE8F1", source.Name, Format.Join(status, active)));
            }).ToArray();
            sources.Children.Clear();
            sources.Children.Add(cards.Length == 0
                ? new TextBlock { Text = WireText.T("Nothing added yet."), Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") }
                : Columns(ActualWidth > 0 && ActualWidth < 900 ? 1 : 2, cards));
        }
        Show();
        var folder = Choice("\uE8B7", "Add a music folder", "Songs on this PC, an external drive or a network share. Kopuz watches it for new music.", "Choose folder…",
            async () => { await Actions.AddMusicFolderAsync(); await Session.RefreshAsync(); Show(); });
        var service = Choice("\uE774", "Connect a service", "YouTube Music, Jellyfin, Navidrome, Subsonic, Spotify and more. Sign in once and its library shows up here.", "Connect…",
            async () => { await Pages.SourcesPage.AddSourceAsync(); Show(); });
        return Stack(
            Heading("Your music", "Add a folder, connect a service, or both. Kopuz reads your library in the background while you continue."),
            Columns(ActualWidth > 0 && ActualWidth < 860 ? 1 : 2, folder, service),
            Section("Added so far"),
            sources);
    }

    private UIElement LookStep()
    {
        var window = Session.Window;
        var windows = LookCard(global::Kopuz.Look.Windows, "Windows", "Native Windows 11 navigation, Mica and your accent color.");
        var kopuz = LookCard(global::Kopuz.Look.Kopuz, "Kopuz", "The Kopuz app's own layout, top tabs and color themes.");
        void Mark()
        {
            foreach (var (card, look) in new[] { (windows, global::Kopuz.Look.Windows), (kopuz, global::Kopuz.Look.Kopuz) })
            {
                var chosen = window.Look == look;
                card.BorderBrush = global::Kopuz.Theme.Brush(chosen ? "AccentFillColorDefaultBrush" : "CardStrokeColorDefaultBrush");
                card.BorderThickness = new Thickness(chosen ? 2 : 1);
                AutomationProperties.SetItemStatus(card, chosen ? "Selected" : "");
            }
        }
        foreach (var (card, look) in new[] { (windows, global::Kopuz.Look.Windows), (kopuz, global::Kopuz.Look.Kopuz) })
            card.Click += (_, _) => { window.Look = look; Mark(); };
        Mark();
        return Stack(
            Heading("Look", "Pick how Kopuz looks. Color themes are in Settings › Appearance."),
            Columns(ActualWidth > 0 && ActualWidth < 860 ? 1 : 2, windows, kopuz),
            Section("Motion"),
            Setting("\uE8B8", "Reduce animations", "Turn off page transitions.", Session.Config?.ReduceAnimations == true,
                on => new ConfigEdit { ReduceAnimations = on }, SettingKey.ReduceAnimations));
    }

    private static UIElement Playback()
    {
        var config = Session.Config;
        var items = new List<UIElement>
        {
            Heading("Playback", "How songs play from one to the next."),
            Setting("\uE93E", "Keep the music going", "Play similar songs when the queue ends.", config?.AutoplayRadio == true,
                on => new ConfigEdit { AutoplayRadio = on }, SettingKey.AutoplayRadio),
            Setting("\uE945", "Smart crossfade", "Blend songs into each other where it sounds right.", config?.HasSmartCrossfade != true || config.SmartCrossfade,
                on => new ConfigEdit { SmartCrossfade = on }, SettingKey.SmartCrossfade),
            Setting("\uE8BD", "Prefer word-by-word lyrics", "Show lyrics that follow each word when a source has them.", config?.PreferWordSyncedLyrics == true,
                on => new ConfigEdit { PreferWordSyncedLyrics = on }, SettingKey.PreferWordSyncedLyrics),
        };
        if (Session.Capabilities.ExplicitFlags || config?.SkipExplicit == true)
            items.Add(Setting("\uE7BA", "Skip explicit tracks", "Leave out songs marked explicit.", config?.SkipExplicit == true,
                on => new ConfigEdit { SkipExplicit = on }, SettingKey.SkipExplicit));
        return Stack(items.ToArray());
    }

    private static UIElement Services()
    {
        var config = Session.Config;
        var notify = new ToggleSwitch { IsOn = SongToasts.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        notify.Toggled += (_, _) => SongToasts.Enabled = notify.IsOn;
        return Stack(
            Heading("Services", "What Kopuz shares with other apps. Last.fm, ListenBrainz and other accounts connect in Settings › Integrations."),
            Setting("\uE8F2", "Show what you're playing on Discord", "Your status shows the song and artist.", config?.DiscordPresence == true,
                on => new ConfigEdit { DiscordPresence = new OptionalBool { Value = on } }, SettingKey.DiscordPresence),
            Setting("\uE944", "Keep running in the notification area", "Closing the window keeps Kopuz running in the tray.", config?.MinimizeToTray == true,
                on => new ConfigEdit { MinimizeToTray = on }, SettingKey.MinimizeToTray),
            SettingRow("\uE7E7", "Notify me when the song changes", "A Windows notification with the cover while Kopuz is in the background.", notify));
    }

    private static UIElement Privacy()
    {
        var config = Session.Config;
        return Stack(
            Heading("Privacy", "Kopuz keeps your library and history on this PC."),
            Setting("\uE81C", "Pause listening history", "Songs you play aren't added to your history or used for recommendations.", config?.PauseWatchHistory == true,
                on => new ConfigEdit { PauseWatchHistory = on }, SettingKey.PauseWatchHistory),
            Setting("\uE895", "Check for updates automatically", "Kopuz asks GitHub for a newer version now and then.", config?.AutoCheckUpdates != false,
                on => new ConfigEdit { AutoCheckUpdates = on }, SettingKey.AutoCheckUpdates),
            Setting("\uEBE8", WireText.Key("log_collection"), WireText.Key("log_collection_description"),
                config?.HasLogCollectionEnabled == true && config.LogCollectionEnabled,
                on => new ConfigEdit { LogCollectionEnabled = new OptionalBool { Value = on } }, SettingKey.LogCollectionEnabled));
    }

    private UIElement Ready()
    {
        var done = new Border
        {
            Width = 72, Height = 72, CornerRadius = new CornerRadius(36), HorizontalAlignment = HorizontalAlignment.Left,
            Background = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush"),
            Child = new FontIcon { Glyph = "\uE73E", FontSize = 32, Foreground = global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush") },
        };
        return Stack(
            done,
            Heading("You're all set", "Your music shows up on Home and in Library as Kopuz reads it."),
            Columns(ActualWidth > 0 && ActualWidth < 960 ? 1 : 3,
                Feature("\uE80F", "Home", "Picks, recent plays and your sources' feeds."),
                Feature("\uE721", "Ctrl+K", "Search or run any command from anywhere."),
                Feature("\uE713", "Settings", "Run this setup again from Settings › General.")));
    }

    // ---- Pieces ----

    private static StackPanel Heading(string title, string description)
    {
        var panel = new StackPanel { Spacing = 8 };
        var heading = new TextBlock { Text = title, Style = Res("TitleLargeTextBlockStyle"), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level1);
        panel.Children.Add(heading);
        panel.Children.Add(new TextBlock
        {
            Text = description, TextWrapping = TextWrapping.Wrap, Style = Res("BodyTextBlockStyle"), FontSize = 15, MaxWidth = 760, HorizontalAlignment = HorizontalAlignment.Left,
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
        });
        return panel;
    }

    private static TextBlock Section(string text)
    {
        var heading = new TextBlock { Text = text, Style = Res("SubtitleTextBlockStyle"), Margin = new Thickness(0, 12, 0, 0) };
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        return heading;
    }

    private static StackPanel Stack(params UIElement[] children)
    {
        var panel = new StackPanel { Spacing = 20 };
        foreach (var child in children) panel.Children.Add(child);
        AutomationProperties.SetLiveSetting(panel, AutomationLiveSetting.Polite);
        return panel;
    }

    private static Grid Columns(int count, params UIElement[] items)
    {
        var cols = Math.Max(1, count);
        var grid = new Grid { ColumnSpacing = 16, RowSpacing = 16 };
        for (var i = 0; i < cols; i++) grid.ColumnDefinitions.Add(new ColumnDefinition());
        for (var i = 0; i < (items.Length + cols - 1) / cols; i++) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        for (var i = 0; i < items.Length; i++)
        {
            SetColumn((FrameworkElement)items[i], i % cols);
            SetRow((FrameworkElement)items[i], i / cols);
            grid.Children.Add(items[i]);
        }
        return grid;
    }

    private static Border Card(UIElement child) => new()
    {
        Padding = new Thickness(20, 16, 20, 16), CornerRadius = new CornerRadius(8), BorderThickness = new Thickness(1),
        Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorDefaultBrush"),
        BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), Child = child,
    };

    private static Border Feature(string glyph, string title, string text)
    {
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new FontIcon { Glyph = glyph, FontSize = 24, HorizontalAlignment = HorizontalAlignment.Left, Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush") });
        panel.Children.Add(new TextBlock { Text = title, Style = Res("BodyStrongTextBlockStyle") });
        panel.Children.Add(new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        var card = Card(panel);
        card.Padding = new Thickness(20);
        card.VerticalAlignment = VerticalAlignment.Stretch;
        return card;
    }

    private static Border Choice(string glyph, string title, string text, string action, Func<Task> run)
    {
        var button = new Button { Content = action, HorizontalAlignment = HorizontalAlignment.Left, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        AutomationProperties.SetName(button, $"{WireText.T(action)} — {WireText.T(title)}");
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            try { await run(); }
            catch (Exception error) when (error is COMException or OperationCanceledException or ObjectDisposedException)
            {
            }
            finally { button.IsEnabled = true; }
        };
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(new FontIcon { Glyph = glyph, FontSize = 32, HorizontalAlignment = HorizontalAlignment.Left, Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush") });
        panel.Children.Add(new TextBlock { Text = title, Style = Res("SubtitleTextBlockStyle") });
        panel.Children.Add(new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), Margin = new Thickness(0, 0, 0, 8) });
        panel.Children.Add(button);
        var card = Card(panel);
        card.Padding = new Thickness(24);
        card.VerticalAlignment = VerticalAlignment.Stretch;
        return card;
    }

    /// <summary>A selectable look with a proportional miniature diagram that stays distinct regardless of active theme.</summary>
    private static Button LookCard(global::Kopuz.Look look, string title, string text)
    {
        var isWindows = look == global::Kopuz.Look.Windows;
        var bgBrush = isWindows
            ? new SolidColorBrush(Windows.UI.Color.FromArgb(255, 32, 34, 38))
            : new SolidColorBrush(Windows.UI.Color.FromArgb(255, 10, 10, 12));
        var chromeBrush = isWindows
            ? new SolidColorBrush(Windows.UI.Color.FromArgb(255, 44, 47, 54))
            : new SolidColorBrush(Windows.UI.Color.FromArgb(255, 24, 24, 28));
        var cardBrush = isWindows
            ? new SolidColorBrush(Windows.UI.Color.FromArgb(255, 58, 62, 70))
            : new SolidColorBrush(Windows.UI.Color.FromArgb(255, 36, 36, 42));
        var accentBrush = isWindows
            ? new SolidColorBrush(Windows.UI.Color.FromArgb(255, 96, 165, 250))
            : new SolidColorBrush(Windows.UI.Color.FromArgb(255, 217, 132, 47));
        var mutedBrush = new SolidColorBrush(Windows.UI.Color.FromArgb(140, 255, 255, 255));

        var preview = new Grid { Height = 140, CornerRadius = new CornerRadius(6), Background = bgBrush };
        preview.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        preview.RowDefinitions.Add(new RowDefinition());
        preview.RowDefinitions.Add(new RowDefinition { Height = new GridLength(24) });

        var contentGrid = new Grid { Padding = new Thickness(8), ColumnSpacing = 8 };
        contentGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(48) });
        contentGrid.ColumnDefinitions.Add(new ColumnDefinition());
        SetRow(contentGrid, 1);

        var cards = new Grid { ColumnSpacing = 8, VerticalAlignment = VerticalAlignment.Center };
        for (var i = 0; i < 3; i++)
        {
            cards.ColumnDefinitions.Add(new ColumnDefinition());
            var tile = new Border { Height = 44, CornerRadius = new CornerRadius(4), Background = cardBrush };
            SetColumn(tile, i);
            cards.Children.Add(tile);
        }
        SetColumn(cards, 1);
        contentGrid.Children.Add(cards);

        if (isWindows)
        {
            var nav = new StackPanel { Spacing = 8, Padding = new Thickness(6, 8, 6, 8), Background = chromeBrush, CornerRadius = new CornerRadius(4) };
            for (var i = 0; i < 4; i++)
                nav.Children.Add(new Border { Height = 5, CornerRadius = new CornerRadius(3), Background = i == 0 ? accentBrush : mutedBrush });
            contentGrid.Children.Add(nav);
        }
        else
        {
            var tabs = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Padding = new Thickness(8, 8, 8, 4), Background = chromeBrush };
            for (var i = 0; i < 4; i++)
                tabs.Children.Add(new Border { Width = 28, Height = 10, CornerRadius = new CornerRadius(5), Background = i == 0 ? accentBrush : mutedBrush });
            preview.Children.Add(tabs);
            contentGrid.Children.Add(new Border { Background = chromeBrush, CornerRadius = new CornerRadius(4) });
        }
        preview.Children.Add(contentGrid);

        var playerBar = new Border { Background = chromeBrush };
        playerBar.Child = new Border { Width = 12, Height = 12, CornerRadius = new CornerRadius(6), Background = accentBrush, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        SetRow(playerBar, 2);
        preview.Children.Add(playerBar);

        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(preview);
        panel.Children.Add(new TextBlock { Text = title, Style = Res("SubtitleTextBlockStyle") });
        panel.Children.Add(new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        var card = new Button
        {
            Content = panel, Padding = new Thickness(16), CornerRadius = new CornerRadius(8),
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalAlignment = VerticalAlignment.Stretch,
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorDefaultBrush"),
        };
        AutomationProperties.SetName(card, $"{WireText.T(title)}: {WireText.T(text)}");
        return card;
    }

    /// <summary>A Windows Settings style row: icon, title and line, and a switch saved to kopuzd.</summary>
    private static Border Setting(string glyph, string title, string text, bool on, Func<bool, ConfigEdit> edit, SettingKey? lockKey = null)
    {
        var lockEntry = lockKey is { } key ? Session.ConfigView?.Locks.FirstOrDefault(item => item.Key == key) : null;
        var toggle = new ToggleSwitch { IsOn = on, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0, IsEnabled = lockEntry is null };
        var reverting = false;
        toggle.Toggled += async (_, _) =>
        {
            if (reverting) return;
            var wanted = toggle.IsOn;
            toggle.IsEnabled = false;
            try
            {
                if (await Pages.SettingsPage.ApplyAsync(edit(wanted))) return;
            }
            finally
            {
                toggle.IsEnabled = lockEntry is null;
            }
            reverting = true;
            toggle.IsOn = !wanted;
            reverting = false;
        };
        var note = lockEntry is not null ? $"{WireText.T(text)}\n{Session.DescribeLock(lockEntry)}" : text;
        return SettingRow(glyph, title, note, toggle);
    }

    private static Border SettingRow(string glyph, string title, string text, Control control)
    {
        var grid = new Grid { ColumnSpacing = 16, MinHeight = 44 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var words = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(new TextBlock { Text = title, TextWrapping = TextWrapping.Wrap });
        words.Children.Add(new TextBlock { Text = text, Style = Res("CaptionTextBlockStyle"), TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        SetColumn(words, 1);
        grid.Children.Add(words);
        control.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetName(control, WireText.T(title));
        SetColumn(control, 2);
        grid.Children.Add(control);
        var card = Card(grid);
        card.Padding = new Thickness(16, 12, 16, 12);
        card.CornerRadius = new CornerRadius(8);
        return card;
    }

    private static UIElement Row(string glyph, string title, string? detail)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var text = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(UiText.Skip(new TextBlock { Text = title, TextTrimming = TextTrimming.CharacterEllipsis }));
        if (!string.IsNullOrEmpty(detail))
            text.Children.Add(new TextBlock { Text = detail, Style = Res("CaptionTextBlockStyle"), Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        SetColumn(text, 1);
        grid.Children.Add(text);
        return grid;
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];
}
