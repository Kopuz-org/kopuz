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

    private static readonly string[] Steps = ["Welcome", "Your music", "Look", "Playback", "Services", "Privacy", "Ready"];

    private readonly StackPanel _rail = new() { Spacing = 4, Padding = new Thickness(20, 28, 20, 28) };
    private readonly ContentControl _body = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
    private readonly Button _back = new() { Content = "Back" };
    private readonly Button _next = new() { Content = "Continue", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
    private readonly HyperlinkButton _skip = new() { Content = "Skip setup" };
    private readonly Action _closed;
    private int _step;

    /// <summary>Shows setup when kopuzd has no record of it being done for this app.</summary>
    public static async Task<bool> NeededAsync()
    {
        try
        {
            var prefs = await Session.Daemon.Api.GetFrontendPrefsAsync(new GetFrontendPrefsRequest { Frontend = Frontend }, cancellationToken: Session.Lifetime);
            return prefs.Prefs.FirstOrDefault(pref => pref.Key == Key)?.Value.Trim() != "true";
        }
        catch (RpcException)
        {
            // An older daemon without preferences: never trap someone in setup.
            return false;
        }
    }

    public static Task StoreAsync(bool complete) => Session.Try(token => Session.Daemon.Api.SetFrontendPrefsAsync(
        new SetFrontendPrefsRequest { Frontend = Frontend, Entries = { new PrefEntry { Key = Key, Value = complete ? "true" : "false" } } },
        cancellationToken: token).ResponseAsync);

    public FirstRun(Action closed)
    {
        _closed = closed;
        Background = global::Kopuz.Theme.Brush("SolidBackgroundFillColorBaseBrush");
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(240) });
        ColumnDefinitions.Add(new ColumnDefinition());
        AutomationProperties.SetName(this, "Set up Kopuz");

        var railBack = new Border { Background = global::Kopuz.Theme.Brush("LayerFillColorDefaultBrush"), Child = _rail };
        Children.Add(railBack);

        var page = new Grid { Padding = new Thickness(56, 48, 56, 28), RowSpacing = 20, MaxWidth = 760, HorizontalAlignment = HorizontalAlignment.Left };
        page.RowDefinitions.Add(new RowDefinition());
        page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        page.Children.Add(new ScrollViewer { Content = _body, HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled });
        var buttons = new Grid();
        buttons.ColumnDefinitions.Add(new ColumnDefinition());
        buttons.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        buttons.Children.Add(_skip);
        var right = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { _back, _next } };
        SetColumn(right, 1);
        buttons.Children.Add(right);
        SetRow(buttons, 1);
        page.Children.Add(buttons);
        SetColumn(page, 1);
        Children.Add(page);

        _back.Click += (_, _) => Go(_step - 1);
        _next.Click += (_, _) => { if (_step == Steps.Length - 1) _ = FinishAsync(); else Go(_step + 1); };
        _skip.Click += (_, _) => _ = FinishAsync();
        Loaded += (_, _) => Go(0);
    }

    private void Go(int step)
    {
        _step = Math.Clamp(step, 0, Steps.Length - 1);
        _rail.Children.Clear();
        _rail.Children.Add(new TextBlock { Text = "Set up Kopuz", Style = Res("SubtitleTextBlockStyle"), Margin = new Thickness(0, 0, 0, 16) });
        for (var i = 0; i < Steps.Length; i++)
        {
            var current = i == _step;
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Padding = new Thickness(10, 7, 10, 7) };
            row.Children.Add(new FontIcon
            {
                Glyph = i < _step ? "" : current ? "" : "", FontSize = 12,
                Foreground = global::Kopuz.Theme.Brush(i <= _step ? "AccentTextFillColorPrimaryBrush" : "TextFillColorTertiaryBrush"),
            });
            row.Children.Add(new TextBlock
            {
                Text = Steps[i], FontWeight = current ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
                Foreground = global::Kopuz.Theme.Brush(current ? "TextFillColorPrimaryBrush" : "TextFillColorSecondaryBrush"),
            });
            var item = new Border { Child = row, CornerRadius = new CornerRadius(4) };
            if (current) item.Background = global::Kopuz.Theme.Brush("SubtleFillColorSecondaryBrush");
            AutomationProperties.SetName(item, $"Step {i + 1} of {Steps.Length}: {Steps[i]}{(current ? ", current" : i < _step ? ", done" : "")}");
            _rail.Children.Add(item);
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
        if (_body.Content is UIElement content && FrameworkElementAutomationPeer.FromElement(content) is { } peer)
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        _next.Focus(FocusState.Programmatic);
    }

    private async Task FinishAsync()
    {
        await StoreAsync(true);
        _closed();
    }

    // ---- Steps ----

    private static UIElement Welcome()
    {
        var config = Session.Config;
        var language = new ComboBox { Header = "Language", MinWidth = 280 };
        foreach (var (code, label) in WireText.AvailableLocales)
            language.Items.Add(new ComboBoxItem { Content = label, Tag = code });
        var current = string.IsNullOrEmpty(config?.Language) ? "auto" : config!.Language;
        language.SelectedItem = language.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == current);
        language.SelectionChanged += (_, _) =>
        {
            if (language.SelectedItem is ComboBoxItem { Tag: string code }) _ = Pages.SettingsPage.ApplyAsync(new ConfigEdit { Language = code });
        };
        return Page("Welcome to Kopuz", "A few choices and you're listening. Everything here can be changed later in Settings.",
            new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Kopuz.png")), Width = 72, Height = 72, HorizontalAlignment = HorizontalAlignment.Left },
            language);
    }

    private UIElement Music()
    {
        var sources = new StackPanel { Spacing = 4 };
        void Show()
        {
            sources.Children.Clear();
            foreach (var source in Session.Sources)
                sources.Children.Add(Row("", source.Name, Format.Join(source.Authenticated || source.Anonymous ? "Connected" : "Not signed in", source.Active ? "in use" : null)));
            if (sources.Children.Count == 0)
                sources.Children.Add(new TextBlock { Text = "No music yet.", Style = Res("Secondary") });
        }
        Show();
        var folder = Action("", "Add a music folder", "Songs on this PC or a drive.", async () => { await Actions.AddMusicFolderAsync(); await Session.RefreshAsync(); Show(); });
        var service = Action("", "Connect a service", "YouTube Music, Jellyfin, Navidrome, Plex and more.", async () => { await Pages.SourcesPage.AddSourceAsync(); Show(); });
        return Page("Your music", "Add a folder, connect a service, or both. Kopuz reads your library in the background while you continue.",
            folder, service, new TextBlock { Text = "Added so far", Style = Res("BodyStrongTextBlockStyle"), Margin = new Thickness(0, 12, 0, 0) }, sources);
    }

    private static UIElement Look()
    {
        var window = Session.Window;
        var looks = new RadioButtons { Header = "Style" };
        looks.Items.Add("Windows: native Windows 11 navigation, Mica and your accent color");
        looks.Items.Add("Kopuz: the Kopuz app's own layout and themes");
        looks.SelectedIndex = window.Look == global::Kopuz.Look.Kopuz ? 1 : 0;
        looks.SelectionChanged += (_, _) => window.Look = looks.SelectedIndex == 1 ? global::Kopuz.Look.Kopuz : global::Kopuz.Look.Windows;
        var animations = Switch("Reduce animations", Session.Config?.ReduceAnimations == true, on => new ConfigEdit { ReduceAnimations = on });
        return Page("Look", "Pick how Kopuz looks. Colour themes are in Settings › Appearance.", looks, animations);
    }

    private static UIElement Playback()
    {
        var config = Session.Config;
        return Page("Playback", "How songs play from one to the next.",
            Switch("Keep playing similar songs when the queue ends", config?.AutoplayRadio == true, on => new ConfigEdit { AutoplayRadio = on }),
            Switch("Smart crossfade between songs", config?.SmartCrossfade == true, on => new ConfigEdit { SmartCrossfade = on }),
            Switch("Prefer word-by-word lyrics", config?.PreferWordSyncedLyrics == true, on => new ConfigEdit { PreferWordSyncedLyrics = on }),
            Switch("Skip explicit tracks", config?.SkipExplicit == true, on => new ConfigEdit { SkipExplicit = on }));
    }

    private static UIElement Services()
    {
        var config = Session.Config;
        var notify = new ToggleSwitch { Header = "Notify me when the song changes while Kopuz is in the background", IsOn = SongToasts.Enabled };
        notify.Toggled += (_, _) => SongToasts.Enabled = notify.IsOn;
        return Page("Services", "What Kopuz shares with other apps. Last.fm, ListenBrainz and other accounts connect in Settings › Integrations.",
            Switch("Show what you're playing on Discord", config?.DiscordPresence == true,
                on => new ConfigEdit { DiscordPresence = new OptionalBool { Value = on } }),
            Switch("Keep running in the notification area when the window closes", config?.MinimizeToTray == true, on => new ConfigEdit { MinimizeToTray = on }),
            notify);
    }

    private static UIElement Privacy()
    {
        var config = Session.Config;
        return Page("Privacy", "Kopuz keeps your library and history on this PC.",
            Switch("Pause listening history", config?.PauseWatchHistory == true, on => new ConfigEdit { PauseWatchHistory = on }),
            Switch("Check for updates automatically", config?.AutoCheckUpdates != false, on => new ConfigEdit { AutoCheckUpdates = on }));
    }

    private static UIElement Ready() =>
        Page("You're all set", "Your music shows up on Home and in Library as Kopuz reads it. Press Ctrl+K any time to search or run a command.",
            Row("", "Home", "Picks, recent plays and your sources' feeds."),
            Row("", "Library", "Songs, albums, artists and playlists."),
            Row("", "Settings", "Run this setup again from Settings › General."));

    // ---- Pieces ----

    private static UIElement Page(string title, string description, params UIElement[] content)
    {
        var panel = new StackPanel { Spacing = 14 };
        var heading = new TextBlock { Text = title, Style = Res("TitleTextBlockStyle") };
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level1);
        panel.Children.Add(heading);
        panel.Children.Add(new TextBlock { Text = description, TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"), Margin = new Thickness(0, 0, 0, 12) });
        foreach (var element in content) panel.Children.Add(element);
        AutomationProperties.SetLiveSetting(panel, AutomationLiveSetting.Polite);
        return panel;
    }

    private static UIElement Switch(string label, bool on, Func<bool, ConfigEdit> edit)
    {
        var toggle = new ToggleSwitch { Header = label, IsOn = on, OnContent = "On", OffContent = "Off" };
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
        return toggle;
    }

    private static Button Action(string glyph, string title, string detail, Func<Task> run)
    {
        var button = new Button { HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left, Padding = new Thickness(16, 12, 16, 12) };
        button.Content = Row(glyph, title, detail);
        AutomationProperties.SetName(button, title);
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            try { await run(); }
            finally { button.IsEnabled = true; }
        };
        return button;
    }

    private static UIElement Row(string glyph, string title, string? detail)
    {
        var grid = new Grid { ColumnSpacing = 16, Padding = new Thickness(0, 4, 0, 4) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var text = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(new TextBlock { Text = title });
        if (!string.IsNullOrEmpty(detail))
            text.Children.Add(new TextBlock { Text = detail, Style = Res("CaptionTextBlockStyle"), TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        SetColumn(text, 1);
        grid.Children.Add(text);
        return grid;
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];
}
