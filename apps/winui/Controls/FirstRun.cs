using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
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
        ("Welcome", ""), ("Your music", ""), ("Look", ""), ("Playback", ""),
        ("Services", ""), ("Privacy", ""), ("Ready", ""),
    ];

    private readonly StackPanel _steps = new() { Spacing = 2 };
    private readonly ContentControl _body = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Top };
    private readonly ScrollViewer _scroller;
    private readonly TextBlock _progress = new();
    private readonly Button _back = new() { Content = "Back", MinWidth = 96 };
    private readonly Button _next = new() { Content = "Continue", MinWidth = 120, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
    private readonly HyperlinkButton _skip = new() { Content = "Skip setup" };
    private readonly Border _railBorder;
    private readonly Grid _footer;
    private readonly Action _closed;
    private int _step;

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
            // An older daemon without preferences: never trap someone in setup.
            return false;
        }
        catch (RpcException)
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
            // Older daemon without frontend prefs: allow dismissing setup.
            return true;
        }
        catch (RpcException error)
        {
            Session.Error(error);
            return false;
        }
    }

    public FirstRun(Action closed)
    {
        _closed = closed;
        Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush");
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(288) });
        ColumnDefinitions.Add(new ColumnDefinition());
        AutomationProperties.SetName(this, UiText.Localize(this, "Name", "Set up Kopuz"));

        // The rail: who is asking, where you are, and the way out.
        var rail = new Grid { Padding = new Thickness(24, 32, 24, 24), RowSpacing = 24 };
        rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        rail.RowDefinitions.Add(new RowDefinition());
        rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var brand = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        brand.Children.Add(new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Kopuz.png")), Width = 36, Height = 36 });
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
        rail.Children.Add(_skip);
        _railBorder = new Border
        {
            BorderThickness = new Thickness(0, 0, 1, 0),
            Child = rail,
        };
        Children.Add(_railBorder);

        // The page: the step filling the width, and a footer that stays put.
        var page = new Grid();
        page.RowDefinitions.Add(new RowDefinition());
        page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _scroller = new ScrollViewer
        {
            Content = new Border { Padding = new Thickness(64, 48, 64, 40), Child = _body },
            HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        };
        page.Children.Add(_scroller);
        _footer = new Grid
        {
            Padding = new Thickness(64, 16, 64, 16), ColumnSpacing = 8,
            BorderThickness = new Thickness(0, 1, 0, 0),
        };
        _footer.ColumnDefinitions.Add(new ColumnDefinition());
        _footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        SetColumn(_back, 1);
        SetColumn(_next, 2);
        _footer.Children.Add(_back);
        _footer.Children.Add(_next);
        SetRow(_footer, 1);
        page.Children.Add(_footer);
        SetColumn(page, 1);
        Children.Add(page);

        ApplyThemeBrushes();
        _back.Click += (_, _) => Go(_step - 1);
        _next.Click += (_, _) => { if (_step == Steps.Length - 1) _ = FinishAsync(); else Go(_step + 1); };
        _skip.Click += (_, _) => _ = FinishAsync();
        Loaded += (_, _) =>
        {
            global::Kopuz.Theme.Changed += OnThemeChanged;
            ApplyThemeBrushes();
            Go(0);
        };
        Unloaded += (_, _) => global::Kopuz.Theme.Changed -= OnThemeChanged;
    }

    private void ApplyThemeBrushes()
    {
        Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush");
        _progress.Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush");
        _railBorder.Background = global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush");
        _railBorder.BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush");
        _footer.Background = global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush");
        _footer.BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush");
    }

    private void OnThemeChanged()
    {
        ApplyThemeBrushes();
        Go(_step);
    }

    internal void RefreshLanguage() => Go(_step);

    private void Go(int step)
    {
        _step = Math.Clamp(step, 0, Steps.Length - 1);
        _progress.Text = $"Step {_step + 1} of {Steps.Length}";
        _steps.Children.Clear();
        for (var i = 0; i < Steps.Length; i++)
        {
            var current = i == _step;
            var done = i < _step;
            var marker = new Border
            {
                Width = 28, Height = 28, CornerRadius = new CornerRadius(14), BorderThickness = new Thickness(done || current ? 0 : 1),
                BorderBrush = global::Kopuz.Theme.Brush("ControlStrongStrokeColorDefaultBrush"),
                Background = done || current ? global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush") : null,
                Child = done
                    ? new FontIcon { Glyph = "", FontSize = 12, Foreground = global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush") }
                    : new TextBlock
                    {
                        Text = (i + 1).ToString(), FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
                        Foreground = global::Kopuz.Theme.Brush(current ? "TextOnAccentFillColorPrimaryBrush" : "TextFillColorSecondaryBrush"),
                    },
            };
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14, Padding = new Thickness(10, 8, 10, 8) };
            row.Children.Add(marker);
            row.Children.Add(new TextBlock
            {
                Text = Steps[i].Title, VerticalAlignment = VerticalAlignment.Center,
                FontWeight = current ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
                Foreground = global::Kopuz.Theme.Brush(current || done ? "TextFillColorPrimaryBrush" : "TextFillColorSecondaryBrush"),
            });
            var item = new Border { Child = row, CornerRadius = new CornerRadius(6) };
            if (current) item.Background = global::Kopuz.Theme.Brush("SubtleFillColorSecondaryBrush");
            AutomationProperties.SetName(item, $"Step {i + 1} of {Steps.Length}: {Steps[i].Title}{(current ? ", current" : done ? ", done" : "")}");
            _steps.Children.Add(item);
        }
        _back.Visibility = _step == 0 ? Visibility.Collapsed : Visibility.Visible;
        _next.Content = _step == 0 ? "Get started" : _step == Steps.Length - 1 ? "Start listening" : "Continue";
        _skip.Visibility = _step == Steps.Length - 1 ? Visibility.Collapsed : Visibility.Visible;
        _body.Content = _step switch
        {
            0 => Welcome(),
            1 => Music(),
            2 => Look(),
            3 => Playback(),
            4 => Services(),
            5 => Privacy(),
            _ => Ready(),
        };
        UiText.Apply(this);
        _scroller.ChangeView(null, 0, null, disableAnimation: true);
        if (_body.Content is UIElement content && FrameworkElementAutomationPeer.FromElement(content) is { } peer)
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        _next.Focus(FocusState.Programmatic);
    }

    private async Task FinishAsync()
    {
        _next.IsEnabled = _skip.IsEnabled = false;
        try
        {
            if (await StoreAsync(true)) _closed();
        }
        finally
        {
            _next.IsEnabled = _skip.IsEnabled = true;
        }
    }

    // ---- Steps ----

    private static UIElement Welcome()
    {
        var config = Session.Config;
        var language = new ComboBox { Header = "Language", MinWidth = 320 };
        foreach (var (code, label) in WireText.AvailableLocales)
            language.Items.Add(new ComboBoxItem { Content = code == "auto" ? WireText.T(label) : label, Tag = code });
        var current = string.IsNullOrEmpty(config?.Language) ? "auto" : config!.Language;
        language.SelectedItem = language.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == current);
        language.SelectionChanged += (_, _) =>
        {
            if (language.SelectedItem is ComboBoxItem { Tag: string code }) _ = Pages.SettingsPage.ApplyAsync(new ConfigEdit { Language = code });
        };
        var hero = new Grid { ColumnSpacing = 32 };
        hero.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        hero.ColumnDefinitions.Add(new ColumnDefinition());
        hero.Children.Add(new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Kopuz.png")), Width = 112, Height = 112, VerticalAlignment = VerticalAlignment.Top });
        var words = Heading("Welcome to Kopuz", "Your music from this PC and your services, in one player. A few choices and you're listening; everything here can be changed later in Settings.");
        words.Children.Add(language);
        SetColumn(words, 1);
        hero.Children.Add(words);
        return Stack(
            hero,
            Section("What you get"),
            Columns(3,
                Feature("", "One library", "Folders on this PC, YouTube Music, Jellyfin, Navidrome, Plex and more, side by side."),
                Feature("", "Lyrics and radio", "Word-by-word lyrics, mixes made from what you like, and radio from any song."),
                Feature("", "Made for Windows", "Mica, your accent color, taskbar controls and notifications.")));
    }

    private UIElement Music()
    {
        var sources = new Grid();
        void Show()
        {
            var cards = Session.Sources.Select(source => (UIElement)Card(Row("", source.Name,
                Format.Join(source.Authenticated || source.Anonymous ? "Connected" : "Not signed in", source.Active ? "in use" : null)))).ToArray();
            sources.Children.Clear();
            sources.Children.Add(cards.Length == 0
                ? new TextBlock { Text = "Nothing added yet.", Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") }
                : Columns(3, cards));
        }
        Show();
        var folder = Choice("", "Add a music folder", "Songs on this PC, an external drive or a network share. Kopuz watches it for new music.", "Choose folder",
            async () => { await Actions.AddMusicFolderAsync(); await Session.RefreshAsync(); Show(); });
        var service = Choice("", "Connect a service", "YouTube Music, Jellyfin, Navidrome, Plex, Subsonic and more. Sign in once and its library shows up here.", "Connect",
            async () => { await Pages.SourcesPage.AddSourceAsync(); Show(); });
        return Stack(
            Heading("Your music", "Add a folder, connect a service, or both. Kopuz reads your library in the background while you continue."),
            Columns(2, folder, service),
            Section("Added so far"),
            sources);
    }

    private static UIElement Look()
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
            Columns(2, windows, kopuz),
            Section("Motion"),
            Setting("", "Reduce animations", "Turn off page transitions.", Session.Config?.ReduceAnimations == true, on => new ConfigEdit { ReduceAnimations = on }));
    }

    private static UIElement Playback()
    {
        var config = Session.Config;
        return Stack(
            Heading("Playback", "How songs play from one to the next."),
            Setting("", "Keep the music going", "Play similar songs when the queue ends.", config?.AutoplayRadio == true, on => new ConfigEdit { AutoplayRadio = on }),
            Setting("", "Smart crossfade", "Blend songs into each other where it sounds right.", config?.SmartCrossfade == true, on => new ConfigEdit { SmartCrossfade = on }),
            Setting("", "Prefer word-by-word lyrics", "Show lyrics that follow each word when a source has them.", config?.PreferWordSyncedLyrics == true, on => new ConfigEdit { PreferWordSyncedLyrics = on }),
            Setting("", "Skip explicit tracks", "Leave out songs marked explicit.", config?.SkipExplicit == true, on => new ConfigEdit { SkipExplicit = on }));
    }

    private static UIElement Services()
    {
        var config = Session.Config;
        var notify = new ToggleSwitch { IsOn = SongToasts.Enabled, OnContent = "On", OffContent = "Off", MinWidth = 0 };
        notify.Toggled += (_, _) => SongToasts.Enabled = notify.IsOn;
        return Stack(
            Heading("Services", "What Kopuz shares with other apps. Last.fm, ListenBrainz and other accounts connect in Settings › Integrations."),
            Setting("", "Show what you're playing on Discord", "Your status shows the song and artist.", config?.DiscordPresence == true,
                on => new ConfigEdit { DiscordPresence = new OptionalBool { Value = on } }),
            Setting("", "Keep running in the notification area", "Closing the window keeps Kopuz running in the tray.", config?.MinimizeToTray == true,
                on => new ConfigEdit { MinimizeToTray = on }),
            SettingRow("", "Notify me when the song changes", "A Windows notification with the cover while Kopuz is in the background.", notify));
    }

    private static UIElement Privacy()
    {
        var config = Session.Config;
        return Stack(
            Heading("Privacy", "Kopuz keeps your library and history on this PC."),
            Setting("", "Pause listening history", "Songs you play aren't added to your history or used for recommendations.", config?.PauseWatchHistory == true,
                on => new ConfigEdit { PauseWatchHistory = on }),
            Setting("", "Check for updates automatically", "Kopuz asks GitHub for a newer version now and then.", config?.AutoCheckUpdates != false,
                on => new ConfigEdit { AutoCheckUpdates = on }),
            Setting("", WireText.Key("log_collection"), WireText.Key("log_collection_description"),
                config?.HasLogCollectionEnabled == true && config.LogCollectionEnabled,
                on => new ConfigEdit { LogCollectionEnabled = new OptionalBool { Value = on } }));
    }

    private static UIElement Ready()
    {
        var done = new Border
        {
            Width = 72, Height = 72, CornerRadius = new CornerRadius(36), HorizontalAlignment = HorizontalAlignment.Left,
            Background = global::Kopuz.Theme.Brush("AccentFillColorDefaultBrush"),
            Child = new FontIcon { Glyph = "", FontSize = 32, Foreground = global::Kopuz.Theme.Brush("TextOnAccentFillColorPrimaryBrush") },
        };
        return Stack(
            done,
            Heading("You're all set", "Your music shows up on Home and in Library as Kopuz reads it."),
            Columns(3,
                Feature("", "Home", "Picks, recent plays and your sources' feeds."),
                Feature("", "Ctrl+K", "Search or run any command from anywhere."),
                Feature("", "Settings", "Run this setup again from Settings › General.")));
    }

    // ---- Pieces ----

    private static StackPanel Heading(string title, string description)
    {
        var panel = new StackPanel { Spacing = 10 };
        var heading = new TextBlock { Text = title, Style = Res("TitleLargeTextBlockStyle"), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level1);
        panel.Children.Add(heading);
        panel.Children.Add(new TextBlock
        {
            Text = description, TextWrapping = TextWrapping.Wrap, Style = Res("BodyTextBlockStyle"), FontSize = 18, MaxWidth = 760, HorizontalAlignment = HorizontalAlignment.Left,
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
        });
        return panel;
    }

    private static TextBlock Section(string text)
    {
        var heading = new TextBlock { Text = text, Style = Res("SubtitleTextBlockStyle"), Margin = new Thickness(0, 16, 0, 0) };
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

    /// <summary>Equal columns across the width, wrapping to new rows.</summary>
    private static Grid Columns(int count, params UIElement[] items)
    {
        var grid = new Grid { ColumnSpacing = 16, RowSpacing = 16 };
        for (var i = 0; i < count; i++) grid.ColumnDefinitions.Add(new ColumnDefinition());
        for (var i = 0; i < (items.Length + count - 1) / count; i++) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        for (var i = 0; i < items.Length; i++)
        {
            SetColumn((FrameworkElement)items[i], i % count);
            SetRow((FrameworkElement)items[i], i / count);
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

    /// <summary>A large choice: icon, title, a line about it, and the button that does it.</summary>
    private static Border Choice(string glyph, string title, string text, string action, Func<Task> run)
    {
        var button = new Button { Content = action, HorizontalAlignment = HorizontalAlignment.Left, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        AutomationProperties.SetName(button, title);
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            try { await run(); }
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

    /// <summary>A selectable look with a small drawing of its layout.</summary>
    private static Button LookCard(global::Kopuz.Look look, string title, string text)
    {
        var preview = new Grid { Height = 150, CornerRadius = new CornerRadius(6), Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorTertiaryBrush") };
        Brush Fill(string key) => global::Kopuz.Theme.Brush(key);
        if (look == global::Kopuz.Look.Windows)
        {
            // Left navigation, content, player bar along the bottom.
            preview.Children.Add(new Border { Width = 56, HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(0, 0, 0, 28), Background = Fill("LayerFillColorDefaultBrush") });
            for (var i = 0; i < 4; i++)
                preview.Children.Add(new Border { Width = 36, Height = 6, CornerRadius = new CornerRadius(3), HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(10, 14 + i * 16, 0, 0), Background = Fill(i == 0 ? "AccentFillColorDefaultBrush" : "ControlStrongFillColorDefaultBrush") });
            for (var i = 0; i < 3; i++)
                preview.Children.Add(new Border { Width = 52, Height = 52, CornerRadius = new CornerRadius(4), HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(72 + i * 62, 30, 0, 0), Background = Fill("ControlFillColorDefaultBrush") });
        }
        else
        {
            // Top tabs, a playlists panel and content, player bar along the bottom.
            for (var i = 0; i < 4; i++)
                preview.Children.Add(new Border { Width = 34, Height = 12, CornerRadius = new CornerRadius(6), HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(10 + i * 40, 10, 0, 0), Background = Fill(i == 0 ? "AccentFillColorDefaultBrush" : "ControlStrongFillColorDefaultBrush") });
            preview.Children.Add(new Border { Width = 64, HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(0, 32, 0, 28), Background = Fill("LayerFillColorDefaultBrush") });
            for (var i = 0; i < 3; i++)
                preview.Children.Add(new Border { Width = 52, Height = 52, CornerRadius = new CornerRadius(4), HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(80 + i * 62, 42, 0, 0), Background = Fill("ControlFillColorDefaultBrush") });
        }
        preview.Children.Add(new Border { Height = 28, VerticalAlignment = VerticalAlignment.Bottom, Background = Fill("LayerFillColorAltBrush") });
        preview.Children.Add(new Border { Width = 14, Height = 14, CornerRadius = new CornerRadius(7), VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, 0, 7), Background = Fill("AccentFillColorDefaultBrush") });
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(preview);
        panel.Children.Add(new TextBlock { Text = title, Style = Res("SubtitleTextBlockStyle") });
        panel.Children.Add(new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        var card = new Button
        {
            Content = panel, Padding = new Thickness(16), CornerRadius = new CornerRadius(8),
            HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalAlignment = VerticalAlignment.Stretch,
            Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorDefaultBrush"),
        };
        AutomationProperties.SetName(card, $"{title} look: {text}");
        return card;
    }

    /// <summary>A Windows Settings style row: icon, title and line, and a switch saved to kopuzd.</summary>
    private static Border Setting(string glyph, string title, string text, bool on, Func<bool, ConfigEdit> edit)
    {
        var toggle = new ToggleSwitch { IsOn = on, OnContent = "On", OffContent = "Off", MinWidth = 0 };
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
                toggle.IsEnabled = true;
            }
            reverting = true;
            toggle.IsOn = !wanted;
            reverting = false;
        };
        return SettingRow(glyph, title, text, toggle);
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
        AutomationProperties.SetName(control, title);
        SetColumn(control, 2);
        grid.Children.Add(control);
        var card = Card(grid);
        card.Padding = new Thickness(16, 12, 16, 12);
        card.CornerRadius = new CornerRadius(4);
        return card;
    }

    private static UIElement Row(string glyph, string title, string? detail)
    {
        var grid = new Grid { ColumnSpacing = 14 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var text = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(new TextBlock { Text = title, TextTrimming = TextTrimming.CharacterEllipsis });
        if (!string.IsNullOrEmpty(detail))
            text.Children.Add(new TextBlock { Text = detail, Style = Res("CaptionTextBlockStyle"), Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        SetColumn(text, 1);
        grid.Children.Add(text);
        return grid;
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];
}
