using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Settings the way Windows lays them out: grouped cards, each applying its change as it is made.</summary>
public sealed partial class SettingsPage : KopuzPage
{
    private readonly StackPanel _body = new() { Spacing = 4, Padding = new Thickness(36, 28, 36, 48), MaxWidth = 1000, HorizontalAlignment = HorizontalAlignment.Left };
    private ConfigView? _view;

    public SettingsPage()
    {
        Content = Column(_body);
    }

    public override string? Section => "Settings";

    protected override bool ReloadsOnLibrary => false;

    protected override bool ReloadsOnReconnect => true;

    protected override void ShowDisconnected()
    {
        _body.Children.Clear();
        _body.Children.Add(new TextBlock { Text = WireText.T("Settings"), Style = Res("PageTitle"), Margin = new Thickness(0, 0, 0, 16) });
        AddAppearance();
        _body.Children.Add(Disconnected());
    }

    private static string _category = "Appearance";
    private static readonly string[] Categories = ["Appearance", "Playback", "Lyrics", "Library", "Integrations", "Plugins", "General"];

    protected override async Task LoadAsync(CancellationToken token)
    {
        _view = await Session.Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        _body.Children.Clear();
        _body.Children.Add(new TextBlock { Text = WireText.T("Settings"), Style = Res("PageTitle"), Margin = new Thickness(0, 0, 0, 8) });
        var tabs = new SelectorBar { Margin = new Thickness(-12, 0, 0, 0) };
        foreach (var category in Categories) tabs.Items.Add(new SelectorBarItem { Text = WireText.T(category), Tag = category });
        tabs.SelectedItem = tabs.Items.First(item => (string)item.Tag == _category);
        tabs.SelectionChanged += (sender, _) =>
        {
            if (sender.SelectedItem?.Tag is not string chosen || chosen == _category) return;
            _category = chosen;
            Reload();
        };
        _body.Children.Add(tabs);
        if (_view.Config is not { } config) return;
        switch (_category)
        {
            case "Playback":
                var devices = await OutputDevicesAsync(token);
                token.ThrowIfCancellationRequested();
                AddPlayback(config, devices);
                AddEqualizer(config);
                break;
            case "Lyrics":
                AddLyrics(config);
                break;
            case "Library":
                AddLibrary();
                await AddLibraryMoreAsync(config, token);
                break;
            case "Integrations":
                await AddIntegrationsAsync(token);
                break;
            case "Plugins":
                await AddPluginsAsync(token);
                break;
            case "General":
                AddGeneral(config);
                AddAbout();
                break;
            default:
                AddAppearance();
                AddAppearanceMore(config);
                break;
        }
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];

    private void Header(string text)
    {
        text = WireText.T(text);
        var header = new TextBlock
        {
            Text = text, Style = Res("BodyStrongTextBlockStyle"), Margin = new Thickness(0, 28, 0, 8),
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetHeadingLevel(header, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        _body.Children.Add(header);
    }

    private Border Card(string glyph, string title, string? description, FrameworkElement? control, SettingKey? key = null)
    {
        var grid = new Grid { ColumnSpacing = 16, MinHeight = 44 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 1 };
        text.Children.Add(new TextBlock { Text = WireText.T(title), TextWrapping = TextWrapping.Wrap });
        var note = description is null ? null : WireText.T(description);
        if (key is { } setting && _view?.Locks.FirstOrDefault(entry => entry.Key == setting) is { } locked)
        {
            if (control is not null) Lock(control);
            var by = locked.ByCase switch
            {
                SettingLock.ByOneofCase.ManagedFile => locked.ManagedFile,
                SettingLock.ByOneofCase.DropIn => locked.DropIn,
                SettingLock.ByOneofCase.EnvVar => locked.EnvVar,
                _ => "",
            };
            note = $"Managed by {by}";
        }
        if (!string.IsNullOrEmpty(note))
            text.Children.Add(new TextBlock { Text = note, Style = Res("CaptionTextBlockStyle"), TextWrapping = TextWrapping.Wrap,
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        if (control is not null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(control, 2);
            grid.Children.Add(control);
            if (control is StackPanel panel && panel.Children.OfType<Slider>().FirstOrDefault() is { } innerSlider)
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(innerSlider, title);
            else
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(control, title);
        }
        var card = new Border { Style = Res("Card"), Padding = new Thickness(16, 12, 16, 12), Child = grid, CornerRadius = new CornerRadius(4) };
        _body.Children.Add(card);
        return card;
    }

    /// <summary>A managed setting's editors are all disabled, however deep a card nests them.</summary>
    private static void Lock(DependencyObject element)
    {
        switch (element)
        {
            case Control control:
                control.IsEnabled = false;
                break;
            case Panel panel:
                foreach (var child in panel.Children) Lock(child);
                break;
            case Border { Child: { } child }:
                Lock(child);
                break;
        }
    }

    private bool Locked(SettingKey key) => _view?.Locks.Any(entry => entry.Key == key) == true;

    /// <summary>Sends one edit; a null edit is one the control's own handler already sent.</summary>
    private void Apply(ConfigEdit? edit)
    {
        if (edit is not null) _ = ApplyAsync(edit);
    }

    /// <summary>True only when the daemon applied the edit; a refusal (a managed setting) is a successful RPC.</summary>
    private static Button Share(CustomTheme theme)
    {
        var share = new Button { Content = WireText.T("Share…") };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(share, $"Share {theme.Name} with the community");
        share.Click += (_, _) => _ = Extras.SubmitThemeAsync(theme);
        return share;
    }

    internal static async Task<bool> ApplyAsync(ConfigEdit edit)
    {
        try
        {
            var report = await Session.Daemon.Api.EditConfigAsync(new EditConfigRequest { Edits = { edit } }, cancellationToken: Session.Lifetime);
            var refused = report.Outcomes.FirstOrDefault(outcome => outcome.OutcomeCase != EditOutcome.OutcomeOneofCase.Applied);
            if (refused is null)
            {
                if (edit.HasLanguage) await Session.RefreshConfigAsync();
                return true;
            }
            Session.Notify(refused.Invalid?.Reason ?? "That setting is managed elsewhere and can't change here.", InfoBarSeverity.Warning);
            return false;
        }
        catch (RpcException error)
        {
            Session.Error(error);
            return false;
        }
    }

    // ReplayGain is one message behind four controls; each edit builds on the last one the daemon accepted, in turn,
    // so changing one control never reverts another.
    private ReplayGainSettings _gain = new();
    private readonly SemaphoreSlim _gainSaves = new(1, 1);
    private Action? _restoreGainControls;
    private bool _restoringGain;
    private int _gainPending;
    private bool _gainHadFailure;

    private ConfigEdit? Gain(Action<ReplayGainSettings> change)
    {
        if (_restoringGain) return null;
        _gainPending++;
        _ = SaveGainAsync();
        return null;
        async Task SaveGainAsync()
        {
            await _gainSaves.WaitAsync();
            try
            {
                var updated = _gain.Clone();
                change(updated);
                // Heard at once while the setting saves, as GPUI previews it.
                try { await Session.Daemon.Api.PreviewReplayGainAsync(updated, cancellationToken: Session.Lifetime); }
                catch (RpcException) { }
                if (await ApplyAsync(new ConfigEdit { ReplayGain = updated }))
                {
                    _gain = updated;
                }
                else
                {
                    _gainHadFailure = true;
                    try { await Session.Daemon.Api.PreviewReplayGainAsync(_gain, cancellationToken: Session.Lifetime); }
                    catch (RpcException) { }
                }
            }
            finally
            {
                _gainPending--;
                if (_gainPending == 0 && _gainHadFailure)
                {
                    _gainHadFailure = false;
                    _restoringGain = true;
                    try { _restoreGainControls?.Invoke(); }
                    finally { _restoringGain = false; }
                }
                _gainSaves.Release();
            }
        }
    }

    private ToggleSwitch Toggle(bool value, Func<bool, ConfigEdit?> edit)
    {
        var toggle = new ToggleSwitch { IsOn = value, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        toggle.Toggled += (_, _) => Apply(edit(toggle.IsOn));
        return toggle;
    }

    private ComboBox Picker<T>(T value, IEnumerable<Choice<T>> options, Func<T, ConfigEdit?> edit)
    {
        var choices = options.Select(option => typeof(T).IsEnum ? option with { Label = WireText.T(option.Label) } : option).ToArray();
        var box = new ComboBox { ItemsSource = choices, MinWidth = 220 };
        box.SelectedItem = choices.FirstOrDefault(choice => EqualityComparer<T>.Default.Equals(choice.Value, value)) ?? choices.FirstOrDefault();
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedItem is Choice<T> chosen) Apply(edit(chosen.Value));
        };
        return box;
    }

    // ---- Sections ----

    private void AddAppearance()
    {
        Header("Appearance");
        var looks = new[] { new Choice<Look>("Windows", Look.Windows), new("Kopuz", Look.Kopuz) };
        var look = new ComboBox { ItemsSource = looks, MinWidth = 220, SelectedItem = looks.First(choice => choice.Value == Session.Window.Look) };
        look.SelectionChanged += (_, _) =>
        {
            if (look.SelectedItem is not Choice<Look> chosen || chosen.Value == Session.Window.Look) return;
            Session.Window.Look = chosen.Value;
            Reload();
        };
        Card("", "Look", "Windows uses Mica and your accent colour. Kopuz uses the Kopuz app's themes.", look);
        if (Session.Config is { } cfg)
        {
            var langs = WireText.AvailableLocales.Select(entry => new Choice<string>(entry.Code == "auto" ? WireText.T(entry.Label) : entry.Label, entry.Code));
            Card("", "Language", "Choose the display language or follow Windows.",
                Picker(string.IsNullOrEmpty(cfg.Language) ? "auto" : cfg.Language, langs, value => new ConfigEdit { Language = value }), SettingKey.Language);
        }
        if (Session.Window.Look == Look.Windows)
        {
            var themes = new[] { new Choice<ElementTheme>(WireText.T("Use system setting"), ElementTheme.Default), new(WireText.T("Light"), ElementTheme.Light), new(WireText.T("Dark"), ElementTheme.Dark) };
            var theme = new ComboBox { ItemsSource = themes, MinWidth = 220, SelectedItem = themes.First(choice => choice.Value == Session.Window.Theme) };
            theme.SelectionChanged += (_, _) =>
            {
                if (theme.SelectedItem is Choice<ElementTheme> chosen) Session.Window.Theme = chosen.Value;
            };
            Card("", "App theme", null, theme);
            return;
        }
        var current = Session.Config?.Theme is { Length: > 0 } name ? name : "default";
        var options = Palette.BuiltIn.Select(palette => new Choice<string>(Palette.Label(palette.Name), palette.Name)).ToList();
        if (Session.Config?.CustomThemes is { } custom)
            options.AddRange(custom.OrderBy(entry => entry.Value.Name.Length > 0 ? entry.Value.Name : entry.Key, StringComparer.CurrentCultureIgnoreCase)
                .Select(entry => new Choice<string>(entry.Value.Name.Length > 0 ? entry.Value.Name : entry.Key, entry.Key)));
        if (options.All(option => option.Value != current)) options.Insert(0, new Choice<string>(Palette.Label(current), current));
        Card("\uE790", "Theme", "Shared with the Kopuz app on this PC.", Picker(current, options, value => new ConfigEdit { Theme = value }), SettingKey.Theme);
        AddSwatches();
        AddCustomThemes();
    }

    private void AddCustomThemes()
    {
        Header("Custom themes");
        var create = new Button { Content = WireText.T("New theme…") };
        create.Click += async (_, _) =>
        {
            if (await ThemeEditor.EditAsync(null, null, Session.Window.CurrentPalette) is not null) Reload();
        };
        Card("\uE710", "Make your own", "Start from the current theme and change any of its 13 colours.", create, SettingKey.CustomThemes);
        var community = new Button { Content = WireText.T("Browse") };
        community.Click += (_, _) => _ = Extras.BrowseCommunityThemesAsync(Reload);
        Card("\uE774", "Community themes", "Themes other Kopuz users made and shared.", community);
        if (Session.Config?.CustomThemes is not { Count: > 0 } custom) return;
        foreach (var (id, theme) in custom.OrderBy(entry => entry.Value.Name, StringComparer.CurrentCultureIgnoreCase))
        {
            var edit = new Button { Content = WireText.T("Edit…") };
            edit.Click += async (_, _) =>
            {
                if (await ThemeEditor.EditAsync(id, theme, null) is not null) Reload();
            };
            var delete = new Button { Content = WireText.T("Delete") };
            delete.Click += async (_, _) =>
            {
                await ThemeEditor.DeleteAsync(id, theme);
                Reload();
            };
            Card("\uE790", theme.Name.Length > 0 ? theme.Name : id, Session.Config?.Theme == id ? "In use" : null,
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { edit, Share(theme), delete } }, SettingKey.CustomThemes);
        }
    }

    /// <summary>The palette's tokens as chips, so a theme can be judged before living with it.</summary>
    private void AddSwatches()
    {
        var palette = Session.Window.CurrentPalette;
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        foreach (var (label, hex) in new[] { ("Background", palette.Bg), ("Raised", palette.Raised), ("Text", palette.Text), ("Muted", palette.TextMuted),
                     ("Accent", palette.Accent), ("Soft", palette.AccentSoft), ("Highlight", palette.Highlight), ("Progress", palette.Progress), ("Danger", palette.Danger) })
        {
            var chip = new Border
            {
                Width = 28, Height = 28, CornerRadius = new CornerRadius(14), Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Palette.Parse(hex)),
                BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), BorderThickness = new Thickness(1),
            };
            ToolTipService.SetToolTip(chip, $"{label} {hex}");
            row.Children.Add(chip);
        }
        Card("", "Colours", null, row);
    }

    private void AddPlayback(Config config, List<Choice<string>> devices)
    {
        Header("Playback");
        var preferred = config.HasOutputDevice ? config.OutputDevice : "";
        if (preferred.Length > 0 && devices.All(device => device.Value != preferred))
            devices.Add(new Choice<string>("Configured device (not connected)", preferred));
        Card("", "Audio output", "Where Kopuz plays sound.", Picker(preferred, devices, value =>
        {
            var device = new OptionalString();
            if (value.Length > 0) device.Value = value;
            return new ConfigEdit { OutputDevice = device };
        }), SettingKey.OutputDevice);
        Card("", "Exclusive mode", "Take sole control of the device for bit-perfect output.",
            Toggle(config.ExclusiveOutput, value => new ConfigEdit { ExclusiveOutput = value }), SettingKey.ExclusiveOutput);
        Card("", "On output device change", null, Picker(config.DeviceChangeBehavior,
            [new("Keep playing", DeviceChangeBehavior.Resume), new("Pause", DeviceChangeBehavior.Pause)],
            value => new ConfigEdit { DeviceChangeBehavior = value }), SettingKey.DeviceChangeBehavior);
        Card("", "Sample rate", null, Picker(config.SampleRateMode,
            [new("Use the device's rate", SampleRateMode.System), new("Match each song", SampleRateMode.Source)],
            value => new ConfigEdit { SampleRateMode = value }), SettingKey.SampleRateMode);
        Card("", "Channels", null, Picker(config.ChannelMode,
            [new("Stereo", ChannelMode.Stereo), new("Mono", ChannelMode.Mono), new("Left only", ChannelMode.LeftOnly),
             new("Right only", ChannelMode.RightOnly), new("Swap left and right", ChannelMode.SwapLeftRight)],
            value => new ConfigEdit { ChannelMode = value }), SettingKey.ChannelMode);

        _gain = config.ReplayGain?.Clone() ?? new ReplayGainSettings();
        var gainModePicker = Picker(_gain.Mode,
            [new("Off", ReplayGainMode.Off), new("By song", ReplayGainMode.Track), new("By album", ReplayGainMode.Album), new("Automatic", ReplayGainMode.Auto)],
            value => Gain(settings => settings.Mode = value));
        Card("", "Volume leveling (ReplayGain)", "Evens out loudness between songs.", gainModePicker, SettingKey.ReplayGain);

        var crossfade = new Slider { Minimum = 0, Maximum = 12, StepFrequency = 1, Value = config.CrossfadeSeconds, Width = 200, TickFrequency = 1 };
        var crossfadeLabel = new TextBlock { Text = $"{config.CrossfadeSeconds} s", VerticalAlignment = VerticalAlignment.Center, MinWidth = 32 };
        var crossfadeTimer = DispatcherQueue.CreateTimer();
        crossfadeTimer.Interval = TimeSpan.FromMilliseconds(400);
        crossfadeTimer.IsRepeating = false;
        crossfadeTimer.Tick += (_, _) => Apply(new ConfigEdit { CrossfadeSeconds = (uint)Math.Round(crossfade.Value) });
        crossfade.ValueChanged += (_, args) =>
        {
            crossfadeLabel.Text = $"{args.NewValue:0} s";
            crossfadeTimer.Stop();
            crossfadeTimer.Start();
        };
        Card("", "Crossfade", "Blend the end of one song into the next.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { crossfadeLabel, crossfade } }, SettingKey.CrossfadeSeconds);
        Card("", "Smart crossfade", "Skip the fade where an album plays gaplessly.",
            Toggle(!config.HasSmartCrossfade || config.SmartCrossfade, value => new ConfigEdit { SmartCrossfade = value }), SettingKey.SmartCrossfade);
        Card("", "Keep the music going", "Play similar songs when the queue runs out.",
            Toggle(config.AutoplayRadio, value => new ConfigEdit { AutoplayRadio = value }), SettingKey.AutoplayRadio);
        Card("", "Skip explicit tracks", null,
            Toggle(config.SkipExplicit, value => new ConfigEdit { SkipExplicit = value }), SettingKey.SkipExplicit);
        var sponsorBlock = new ToggleSwitch { IsOn = SponsorBlock.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        sponsorBlock.Toggled += (_, _) => SponsorBlock.Enabled = sponsorBlock.IsOn;
        Card("", "Skip non-music segments (SponsorBlock)", "Skip intros, outros, and sponsor segments on supported sources.", sponsorBlock);
        AddPlaybackMore(config, gainModePicker);
    }

    private void AddLibrary()
    {
        Header("Library");
        var sources = new Button { Content = WireText.T("Manage") };
        sources.Click += (_, _) => Session.Navigate(typeof(SourcesPage));
        Card("", "Music sources", Session.Source is { } source ? WireText.F("Listening from { $source }", source.Name) : "No source selected", sources);
        var capabilities = Session.Capabilities;
        if (capabilities.ScanFolders || capabilities.Sync)
        {
            var refresh = new Button { Content = WireText.T(capabilities.ScanFolders ? "Scan now" : "Sync now") };
            refresh.Click += (_, _) => _ = Actions.RefreshLibraryAsync();
            Card("", capabilities.ScanFolders ? "Scan music folders" : "Sync library", "Pick up songs added or changed since the last time.", refresh);
        }
        var offline = new ToggleSwitch { IsOn = Session.Network is { } network && network.OfflineMode != OfflineMode.Off, OnContent = WireText.T("On"), OffContent = WireText.T("Off") };
        offline.Toggled += async (_, _) =>
        {
            try
            {
                await Session.Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = offline.IsOn }, cancellationToken: Session.Lifetime);
                await Session.RefreshAsync();
            }
            catch (RpcException error)
            {
                Session.Error(error);
            }
        };
        Card("", "Offline mode", "Only play what's downloaded or cached, and stay off the network.", offline);
        var activity = new Button { Content = WireText.T("Open") };
        activity.Click += (_, _) => Session.Navigate(typeof(ActivityPage), "Listening");
        Card("", "Listening history", "Your last 30 days of plays.", activity);
    }

    private void AddAbout()
    {
        Header("About");
        var version = typeof(SettingsPage).Assembly.GetName().Version?.ToString(3) ?? "";
        Card("", "Kopuz for Windows", Format.Join(version.Length > 0 && version != "0.0.0" ? $"Version {version}" : "Development build",
            Session.Daemon.Connected ? "Connected to the Kopuz service" : null), null);
        var debugBtn = new Button { Content = WireText.T("Toggle overlay") };
        debugBtn.Click += (_, _) => Session.Window.ToggleDebugOverlay();
        Card("", "Debug overlay", "Show live daemon, output route, and playback diagnostics (Ctrl+Shift+D).", debugBtn);
        Card("", "Keyboard shortcuts",
            "Ctrl+P play or pause · Ctrl+F next · Ctrl+B previous · Ctrl+E search · Alt+Left back · Media keys work anywhere", null);
    }

    /// <summary>A slider that sends its value a moment after the last move.</summary>
    private StackPanel Slide(double min, double max, double step, double value, Func<double, string> label, Func<double, ConfigEdit?> edit, double width = 200)
    {
        var slider = new Slider { Minimum = min, Maximum = max, StepFrequency = step, Value = value, Width = width };
        var text = new TextBlock { Text = label(value), VerticalAlignment = VerticalAlignment.Center, MinWidth = 52, TextAlignment = TextAlignment.Right };
        var timer = DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(450);
        timer.IsRepeating = false;
        timer.Tick += (_, _) => Apply(edit(slider.Value));
        slider.ValueChanged += (_, args) =>
        {
            text.Text = label(args.NewValue);
            timer.Stop();
            timer.Start();
        };
        return new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { text, slider } };
    }

    private void AddAppearanceMore(Config config)
    {
        Header("Interface");
        Card("", "Covers in song lists", null, Toggle(config.ShowRowImages, value => new ConfigEdit { ShowRowImages = value }), SettingKey.ShowRowImages);
        Card("", "Show the source switcher", "The source menu in the title bar.",
            Toggle(config.ShowSourceToggle, value => new ConfigEdit { ShowSourceToggle = value }), SettingKey.ShowSourceToggle);
        Card("", "Player bar position", null, Picker(config.PlayerBarPosition == PlayerBarPosition.Top ? PlayerBarPosition.Top : PlayerBarPosition.Bottom,
            [new("Bottom", PlayerBarPosition.Bottom), new("Top", PlayerBarPosition.Top)], value => new ConfigEdit { PlayerBarPosition = value }), SettingKey.PlayerBarPosition);
        Card("", "Reduce animations", "Turn off page transitions.", Toggle(config.ReduceAnimations, value => new ConfigEdit { ReduceAnimations = value }), SettingKey.ReduceAnimations);

        Header("Now playing");
        Card("", "Cover art background", "Blur the song's cover behind the full-screen player.",
            Toggle(config.CoverArtBackground, value => new ConfigEdit { CoverArtBackground = value }), SettingKey.CoverArtBackground);
        Card("", "Darken the background", null,
            Slide(0, 95, 1, config.CoverArtDarkening, value => $"{value:0}%", value => new ConfigEdit { CoverArtDarkening = (uint)Math.Round(value) }), SettingKey.CoverArtDarkening);
        var path = new TextBlock { Text = config.CustomBackgroundPath.Length > 0 ? Path.GetFileName(config.CustomBackgroundPath) : "None",
            VerticalAlignment = VerticalAlignment.Center, MaxWidth = 220, TextTrimming = TextTrimming.CharacterEllipsis };
        var choose = new Button { Content = WireText.T("Choose…") };
        choose.Click += async (_, _) =>
        {
            // Reload once the daemon has the new path; a cancelled pick leaves the page alone.
            if (await Dialogs.PickImageAsync() is not { } file) return;
            if (await ApplyAsync(new ConfigEdit { CustomBackgroundPath = file.Path })) Reload();
        };
        var remove = new Button { Content = WireText.T("Remove"), IsEnabled = config.CustomBackgroundPath.Length > 0 };
        remove.Click += async (_, _) =>
        {
            if (await ApplyAsync(new ConfigEdit { CustomBackgroundPath = "" })) Reload();
        };
        Card("", "Custom background", "Shown behind the full-screen player instead of the cover.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { path, choose, remove } }, SettingKey.CustomBackgroundPath);
    }

    private void AddPlaybackMore(Config config, ComboBox gainModePicker)
    {
        Card("", "Previous button", null, Picker(config.BackBehavior == BackBehavior.AlwaysPrev ? BackBehavior.AlwaysPrev : BackBehavior.RewindThenPrev,
            [new("Restart the song first", BackBehavior.RewindThenPrev), new("Always go to the previous song", BackBehavior.AlwaysPrev)],
            value => new ConfigEdit { BackBehavior = value }), SettingKey.BackBehavior);
        var fraction = config.VolumeScrollStep is > 0 and <= 1;
        var step = fraction ? config.VolumeScrollStep * 100 : config.VolumeScrollStep > 1 ? config.VolumeScrollStep : 5;
        Card("", "Volume scroll step", "How far one turn of the mouse wheel moves the volume.",
            Slide(1, 50, 1, step, value => $"{value:0}%", value => new ConfigEdit { VolumeScrollStep = (float)(fraction ? value / 100 : value) }), SettingKey.VolumeScrollStep);
        var capabilities = Session.Capabilities;
        if (capabilities.StreamQuality)
            Card("", "Streaming quality", null, Picker(config.StreamQuality == StreamQuality.Unspecified ? StreamQuality.High : config.StreamQuality,
                [new("Low", StreamQuality.Low), new("Normal", StreamQuality.Normal), new("High", StreamQuality.High)],
                value => new ConfigEdit { StreamQuality = value }), SettingKey.StreamQuality);
        if (capabilities.WatchHistory)
            Card("", "Pause watch history", "Stop the source recording what you play.",
                Toggle(config.PauseWatchHistory, value => new ConfigEdit { PauseWatchHistory = value }), SettingKey.PauseWatchHistory);
        var gain = _gain;
        var preventClipping = Toggle(gain.PreventClipping, value => Gain(settings => settings.PreventClipping = value));
        var preampRow = Slide(-15, 15, 0.5, gain.PreampDb, value => $"{value:+0.0;-0.0;0} dB", value => Gain(settings => settings.PreampDb = (float)value));
        var normalize = Toggle(!gain.HasNormalizeLoudness || gain.NormalizeLoudness, value => Gain(settings => settings.NormalizeLoudness = value));
        _restoreGainControls = () =>
        {
            if (gainModePicker.ItemsSource is Choice<ReplayGainMode>[] modes)
                gainModePicker.SelectedItem = modes.FirstOrDefault(choice => choice.Value == _gain.Mode) ?? modes.FirstOrDefault();
            preventClipping.IsOn = _gain.PreventClipping;
            if (preampRow is StackPanel row)
            {
                if (row.Children.OfType<Slider>().FirstOrDefault() is { } slider) slider.Value = _gain.PreampDb;
                if (row.Children.OfType<TextBlock>().FirstOrDefault() is { } label) label.Text = $"{_gain.PreampDb:+0.0;-0.0;0} dB";
            }
            normalize.IsOn = !_gain.HasNormalizeLoudness || _gain.NormalizeLoudness;
        };
        Card("", "Prevent clipping", "Lower the gain where leveling would push a song past full scale.", preventClipping, SettingKey.ReplayGain);
        Card("", "Leveling pre-amp", null, preampRow, SettingKey.ReplayGain);
        Card("", "Normalize streaming loudness", "Even out songs from streaming services that carry no ReplayGain tags.", normalize, SettingKey.ReplayGain);
    }

    private static readonly string[] Bands = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

    private static readonly (string Label, EqPreset Preset, float[] Gains, float Preamp)[] Presets =
    [
        ("Flat", EqPreset.Flat, new float[10], 0),
        ("Bass boost", EqPreset.BassBoost, [7.0f, 6.5f, 5.0f, 3.5f, 1.0f, -0.5f, -1.0f, -1.5f, -1.5f, -1.5f], -4),
        ("Treble boost", EqPreset.TrebleBoost, [-1.5f, -1.5f, -1.0f, -0.5f, 0.0f, 0.5f, 2.0f, 4.0f, 6.0f, 6.5f], -2),
        ("Vocal boost", EqPreset.VocalBoost, [-2.5f, -2.0f, -1.5f, 0.0f, 2.5f, 3.5f, 3.0f, 2.5f, 0.5f, -0.5f], -1.5f),
        ("Loudness", EqPreset.Loudness, [5.0f, 4.5f, 3.0f, 1.5f, 0.5f, 0.0f, 1.0f, 2.5f, 4.0f, 4.5f], -5),
    ];

    /// <summary>The ten-band equalizer, heard live while sliders move and saved once they settle.</summary>
    private void AddEqualizer(Config config)
    {
        Header("Equalizer");
        var eq = config.Equalizer?.Clone() ?? new EqualizerSettings();
        while (eq.Bands.Count < 10) eq.Bands.Add(0);
        var accepted = eq.Clone();
        var eqSaves = new SemaphoreSlim(1, 1);
        var eqVersion = 0;
        var restoringEq = false;
        Action? restoreEqControls = null;
        var preview = DispatcherQueue.CreateTimer();
        preview.Interval = TimeSpan.FromMilliseconds(80);
        preview.IsRepeating = false;
        // A managed equalizer cannot be saved, so it must not be heard either: a preview changes the live player.
        var eqLocked = Locked(SettingKey.Equalizer);
        preview.Tick += async (_, _) =>
        {
            if (eqLocked) return;
            var snapshot = eq.Clone();
            var version = eqVersion;
            await eqSaves.WaitAsync();
            try
            {
                if (version != eqVersion) return;
                try { await Session.Daemon.Api.PreviewEqualizerAsync(snapshot, cancellationToken: Session.Lifetime); }
                catch (RpcException) { }
            }
            finally
            {
                eqSaves.Release();
            }
        };
        var commit = DispatcherQueue.CreateTimer();
        commit.Interval = TimeSpan.FromMilliseconds(600);
        commit.IsRepeating = false;
        commit.Tick += async (_, _) =>
        {
            var snapshot = eq.Clone();
            var version = eqVersion;
            await eqSaves.WaitAsync();
            try
            {
                if (await ApplyAsync(new ConfigEdit { Equalizer = snapshot }))
                {
                    accepted = snapshot;
                }
                else if (version == eqVersion && !eqLocked)
                {
                    try { await Session.Daemon.Api.PreviewEqualizerAsync(accepted, cancellationToken: Session.Lifetime); }
                    catch (RpcException) { }
                    if (version == eqVersion) restoreEqControls?.Invoke();
                }
            }
            finally
            {
                eqSaves.Release();
            }
        };
        void Changed()
        {
            eqVersion++;
            preview.Stop();
            preview.Start();
            commit.Stop();
            commit.Start();
        }

        var enabled = new ToggleSwitch { IsOn = eq.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off") };
        Card("", "Equalizer", "Shape the sound with ten bands.", enabled, SettingKey.Equalizer);
        var sliders = new List<Slider>();
        var preamp = new Slider { Minimum = -12, Maximum = 12, StepFrequency = 0.5, Value = eq.PreampDb, Width = 200 };
        var presetChoices = Presets.Select(entry => new Choice<EqPreset>(entry.Label, entry.Preset)).Append(new Choice<EqPreset>("Custom", EqPreset.Custom)).ToArray();
        var preset = new ComboBox { ItemsSource = presetChoices, MinWidth = 180,
            SelectedItem = presetChoices.FirstOrDefault(choice => choice.Value == eq.Preset) ?? presetChoices[^1] };
        var settingPreset = false;
        preset.SelectionChanged += (_, _) =>
        {
            if (settingPreset || preset.SelectedItem is not Choice<EqPreset> chosen || chosen.Value == EqPreset.Custom) return;
            var entry = Presets.First(item => item.Preset == chosen.Value);
            settingPreset = true;
            eq.Preset = chosen.Value;
            for (var band = 0; band < 10; band++) sliders[band].Value = entry.Gains[band];
            preamp.Value = entry.Preamp;
            settingPreset = false;
            Changed();
        };
        Card("", "Preset", null, preset, SettingKey.Equalizer);
        var preampLabel = new TextBlock { Text = $"{eq.PreampDb:+0.0;-0.0;0} dB", MinWidth = 52, TextAlignment = TextAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
        preamp.ValueChanged += (_, args) =>
        {
            if (restoringEq) return;
            eq.PreampDb = (float)args.NewValue;
            preampLabel.Text = $"{args.NewValue:+0.0;-0.0;0} dB";
            Changed();
        };
        Card("", "Pre-amp", "Lower it when boosted bands clip.", new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { preampLabel, preamp } },
            SettingKey.Equalizer);

        var bands = new Grid { ColumnSpacing = 6, Padding = new Thickness(0, 8, 0, 0) };
        for (var band = 0; band < 10; band++)
        {
            bands.ColumnDefinitions.Add(new ColumnDefinition());
            var at = band;
            var slider = new Slider
            {
                Orientation = Orientation.Vertical, Minimum = -12, Maximum = 12, StepFrequency = 0.5, Height = 160,
                Value = eq.Bands[band], HorizontalAlignment = HorizontalAlignment.Center, TickFrequency = 6,
                TickPlacement = Microsoft.UI.Xaml.Controls.Primitives.TickPlacement.Outside,
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(slider, $"{Bands[band]} Hz");
            slider.ValueChanged += (_, args) =>
            {
                if (restoringEq) return;
                eq.Bands[at] = (float)args.NewValue;
                if (settingPreset) return;
                eq.Preset = EqPreset.Custom;
                settingPreset = true;
                preset.SelectedItem = presetChoices[^1];
                settingPreset = false;
                Changed();
            };
            sliders.Add(slider);
            var column = new StackPanel
            {
                Spacing = 4,
                Children =
                {
                    slider,
                    new TextBlock { Text = Bands[band], HorizontalAlignment = HorizontalAlignment.Center, Style = Res("CaptionTextBlockStyle"),
                        Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") },
                },
            };
            Grid.SetColumn(column, band);
            bands.Children.Add(column);
        }
        _body.Children.Add(new Border { Style = Res("Card"), CornerRadius = new CornerRadius(4), Child = bands });
        if (eqLocked) Lock(bands);
        void Gate()
        {
            var open = !eqLocked && enabled.IsOn;
            preset.IsEnabled = open;
            preamp.IsEnabled = open;
            foreach (var bandSlider in sliders) bandSlider.IsEnabled = open;
        }
        enabled.Toggled += (_, _) =>
        {
            if (restoringEq) return;
            eq.Enabled = enabled.IsOn;
            Gate();
            Changed();
        };
        restoreEqControls = () =>
        {
            restoringEq = true;
            settingPreset = true;
            try
            {
                eq = accepted.Clone();
                while (eq.Bands.Count < 10) eq.Bands.Add(0);
                enabled.IsOn = eq.Enabled;
                preset.SelectedItem = presetChoices.FirstOrDefault(choice => choice.Value == eq.Preset) ?? presetChoices[^1];
                preamp.Value = eq.PreampDb;
                preampLabel.Text = $"{eq.PreampDb:+0.0;-0.0;0} dB";
                for (var band = 0; band < 10; band++) sliders[band].Value = eq.Bands[band];
                Gate();
            }
            finally
            {
                settingPreset = false;
                restoringEq = false;
            }
        };
        Gate();
    }

    private void AddLyrics(Config config)
    {
        Header("Lyrics");
        Card("", "Prefer lyrics from my files", "Use lyrics embedded in or next to your files before looking online.",
            Toggle(config.PreferLocalLyrics, value => new ConfigEdit { PreferLocalLyrics = value }), SettingKey.PreferLocalLyrics);
        Card("", "Romanize lyrics", "Show a Latin-letter reading under lyrics in other scripts.",
            Toggle(config.RomanizeLyrics, value => new ConfigEdit { RomanizeLyrics = value }), SettingKey.RomanizeLyrics);
        Card("", "Prefer word-by-word lyrics", null,
            Toggle(config.PreferWordSyncedLyrics, value => new ConfigEdit { PreferWordSyncedLyrics = value }), SettingKey.PreferWordSyncedLyrics);
        var latency = Session.Daemon.State is { HasOutputLatencyMs: true } state ? $" ({state.OutputLatencyMs} ms)" : "";
        var offset = Slide(-2000, 2000, 50, config.LyricsOffsetMs, value => $"{value:+0;-0;0} ms", value => new ConfigEdit { LyricsOffsetMs = (int)Math.Round(value) });
        var offsetSlider = offset.Children.OfType<Slider>().FirstOrDefault();
        var offsetLocked = Locked(SettingKey.LyricsOffsetMs);
        void Follow(bool auto)
        {
            if (offsetSlider is not null) offsetSlider.IsEnabled = !auto && !offsetLocked;
        }
        Follow(config.LyricsOffsetAuto);
        var auto = new ToggleSwitch { IsOn = config.LyricsOffsetAuto, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        var reverting = false;
        auto.Toggled += async (_, _) =>
        {
            if (reverting) return;
            var wanted = auto.IsOn;
            // The slider follows the saved setting: it frees up only once the daemon took the change.
            if (await ApplyAsync(new ConfigEdit { LyricsOffsetAuto = wanted }))
            {
                Follow(wanted);
                return;
            }
            reverting = true;
            auto.IsOn = !wanted;
            reverting = false;
        };
        Card("", "Match the audio device's delay", WireText.T("Shift lyrics by the output delay measured by Kopuz.") + latency, auto, SettingKey.LyricsOffsetAuto);
        Card("", "Lyrics offset", "Positive shows lines later.", offset, SettingKey.LyricsOffsetMs);
    }

    private async Task AddLibraryMoreAsync(Config config, CancellationToken token)
    {
        if (Session.Capabilities.Sync)
        {
            var interval = config.HasSyncIntervalMinutes ? config.SyncIntervalMinutes : 0u;
            List<Choice<uint>> intervals =
                [new("Only when I ask", 0u), new("15 minutes", 15u), new("30 minutes", 30u), new("Hour", 60u), new("6 hours", 360u), new("Day", 1440u)];
            // Any interval is valid; one set elsewhere shows as itself instead of as the first preset.
            if (intervals.All(choice => choice.Value != interval))
                intervals.Add(new(interval % 60 == 0 ? Format.Count(interval / 60, "hour") : Format.Count(interval, "minute"), interval));
            Card("", "Sync every", null, Picker(interval, intervals.OrderBy(choice => choice.Value),
                value => new ConfigEdit { SyncIntervalMinutes = value }), SettingKey.SyncIntervalMinutes);
        }

        Header("Offline");
        Card("", "Download quality", null, Picker(config.OfflineQuality == OfflineQuality.Unspecified ? OfflineQuality.Original : config.OfflineQuality,
            [new("128 kbps", OfflineQuality.Kbps128), new("160 kbps", OfflineQuality.Kbps160), new("192 kbps", OfflineQuality.Kbps192),
             new("256 kbps", OfflineQuality.Kbps256), new("320 kbps", OfflineQuality.Kbps320), new("Original", OfflineQuality.Original)],
            value => new ConfigEdit { OfflineQuality = value }), SettingKey.OfflineQuality);
        Card("", "Keep streamed songs for offline listening", "Kopuz caches what you stream and clears the oldest when space runs low.",
            Toggle(!config.HasOfflineCacheEnabled || config.OfflineCacheEnabled, value => new ConfigEdit { OfflineCacheEnabled = value }), SettingKey.OfflineCacheEnabled);
        try
        {
            var cache = await Session.Daemon.Api.GetOfflineCacheStatusAsync(new GetOfflineCacheStatusRequest(), cancellationToken: token);
            token.ThrowIfCancellationRequested();
            const double gb = 1024d * 1024 * 1024;
            Card("", "Cache size", null, Slide(1, 100, 1, Math.Max(1, cache.MaxBytes / gb), value => $"{value:0} GB",
                value => new ConfigEdit { OfflineCacheMaxBytes = (ulong)(value * gb) }), SettingKey.OfflineCacheMaxBytes);
            var clear = new Button { Content = WireText.T("Clear cache"), IsEnabled = cache.Tracks > 0 };
            clear.Click += async (_, _) =>
            {
                if (!await Dialogs.ConfirmAsync("Clear the offline cache?", "Songs you streamed will need the network again. Downloads are kept.", "Clear")) return;
                if (await Session.Try(cancel => Session.Daemon.Api.ClearOfflineCacheAsync(new ClearOfflineCacheRequest(), cancellationToken: cancel).ResponseAsync)) Reload();
            };
            Card("", "Cached songs", $"{Format.Count(cache.Tracks, "song")} · {cache.UsedBytes / 1024d / 1024:0} MB used", clear);
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
        }

        Header("Radio directories");
        foreach (var registry in config.RadioRegistries)
        {
            var toggle = new ToggleSwitch { IsOn = registry.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off") };
            toggle.Toggled += async (_, _) =>
            {
                if (toggle.IsOn)
                {
                    try
                    {
                        await Session.Daemon.Api.ValidateRadioRegistryAsync(new ValidateRadioRegistryRequest { Url = registry.Url }, cancellationToken: Session.Lifetime);
                    }
                    catch (RpcException error)
                    {
                        Session.Notify($"Couldn't turn this directory on: {error.Status.Detail}", InfoBarSeverity.Error);
                        toggle.IsOn = false;
                        return;
                    }
                }
                Apply(new ConfigEdit { RadioRegistries = new RadioRegistryOp { Put = new RegistryEntry { Url = registry.Url, Enabled = toggle.IsOn, IsDefault = registry.IsDefault } } });
            };
            var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { toggle } };
            if (!registry.IsDefault)
            {
                var delete = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(delete, WireText.T("Remove directory"));
                delete.Click += async (_, _) =>
                {
                    if (!await Dialogs.ConfirmAsync("Remove radio directory?", $"Remove \"{registry.Url}\" from your custom radio directories?", "Remove")) return;
                    if (await ApplyAsync(new ConfigEdit { RadioRegistries = new RadioRegistryOp { Remove = new RemoveRadioRegistry { Url = registry.Url } } })) Reload();
                };
                controls.Children.Add(delete);
            }
            Card("", registry.IsDefault ? "Kopuz radio directory" : registry.Url, registry.IsDefault ? registry.Url : null, controls, SettingKey.RadioRegistries);
        }
        var add = new Button { Content = WireText.T("Add directory…") };
        add.Click += async (_, _) =>
        {
            var url = new TextBox { Header = "Directory address", PlaceholderText = "https://" };
            if (await Dialogs.EditAsync("Add a radio directory", new StackPanel { Spacing = 12, MinWidth = 380, Children = { url } }, async cancel =>
                {
                    var value = url.Text.Trim();
                    if (value.Length == 0) return "Enter the directory's address.";
                    if (config.RadioRegistries.Any(entry => entry.Url == value)) return "That directory is already listed.";
                    var info = await Session.Daemon.Api.ValidateRadioRegistryAsync(new ValidateRadioRegistryRequest { Url = value }, cancellationToken: cancel);
                    // The dialog stays open unless the daemon saved it; a managed list refuses the edit.
                    if (!await ApplyAsync(new ConfigEdit { RadioRegistries = new RadioRegistryOp { Put = new RegistryEntry { Url = value, Enabled = true } } }))
                        return "Kopuz couldn't save this directory.";
                    Session.Notify($"Added a directory with {Format.Count(info.Stations, "station")}", InfoBarSeverity.Success);
                    return null;
                }, "Add")) Reload();
        };
        Card("", "Another directory", "Any radio directory in Kopuz's format.", add, SettingKey.RadioRegistries);

        Header("Covers");
        Card("", "Fetch missing covers", "Look up covers online for albums that have none.",
            Toggle(config.AutoFetchCovers, value => new ConfigEdit { AutoFetchCovers = value }), SettingKey.AutoFetchCovers);
        try
        {
            var artwork = await Session.Daemon.Api.GetArtworkSettingsAsync(new GetArtworkSettingsRequest(), cancellationToken: token);
            token.ThrowIfCancellationRequested();
            if (artwork.Fields.Count > 0)
            {
                var edit = new Button { Content = WireText.T("Settings…") };
                edit.Click += async (_, _) =>
                {
                    var form = new SchemaForm(artwork.Fields);
                    await Dialogs.EditAsync("Cover providers", form.Body, async cancel =>
                    {
                        var request = new SetArtworkSettingsRequest();
                        request.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                        request.Values.AddRange(form.Answers(secret: true));
                        if (request.Values.Count > 0) await Session.Daemon.Api.SetArtworkSettingsAsync(request, cancellationToken: cancel);
                        return null;
                    });
                };
                Card("", "Cover providers", "Where Kopuz looks for covers, and the keys it uses.", edit);
            }
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
        }
    }

    private async Task AddIntegrationsAsync(CancellationToken token)
    {
        Header("Integrations");
        var integrations = await Session.Daemon.Api.GetIntegrationsAsync(new GetIntegrationsRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        if (integrations.Integrations.Count == 0)
        {
            _body.Children.Add(Message("", "No integrations", "Plugins and services that connect to Kopuz show up here."));
            return;
        }
        foreach (var integration in integrations.Integrations)
        {
            var name = WireText.Render(integration.Name, integration.Id);
            var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            if (integration.Fields.Count > 0)
            {
                var configure = new Button { Content = WireText.T("Settings…") };
                configure.Click += async (_, _) =>
                {
                    var form = new SchemaForm(integration.Fields);
                    if (await Dialogs.EditAsync(name, form.Body, async cancel =>
                        {
                            var request = new SetIntegrationSettingsRequest { Id = integration.Id };
                            request.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                            request.Values.AddRange(form.Answers(secret: true));
                            if (request.Values.Count > 0) await Session.Daemon.Api.SetIntegrationSettingsAsync(request, cancellationToken: cancel);
                            return null;
                        })) Reload();
                };
                controls.Children.Add(configure);
            }
            if (integration.Connect == ConnectKind.WebSignIn)
            {
                var connect = new Button { Content = integration.Configured ? "Connect again" : "Connect" };
                if (!integration.Configured) connect.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
                connect.Click += async (_, _) =>
                {
                    connect.IsEnabled = false;
                    if (!await Imports.CanOpenBrowserAsync())
                    {
                        Session.Notify("Kopuz can't open a browser here to connect this.", InfoBarSeverity.Warning);
                        connect.IsEnabled = true;
                        return;
                    }
                    Session.Notify($"Finish connecting {name} in your browser…");
                    if (await Session.Try(cancel => Session.Daemon.Api.AuthenticateIntegrationAsync(new IntegrationId { Id = integration.Id }, cancellationToken: cancel).ResponseAsync))
                        Reload();
                    connect.IsEnabled = true;
                };
                controls.Children.Add(connect);
            }
            if (integration.Connect == ConnectKind.BrowserProfile)
            {
                var fromBrowser = new Button { Content = integration.Configured ? "Connect again" : "Connect from browser" };
                if (!integration.Configured) fromBrowser.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
                fromBrowser.Click += async (_, _) =>
                {
                    fromBrowser.IsEnabled = false;
                    try
                    {
                        if (await Imports.IntegrationFromBrowserAsync(integration.Id, name)) Reload();
                    }
                    catch (Exception error) when (error is System.Runtime.InteropServices.COMException or RpcException)
                    {
                        Session.Notify(error is RpcException rpc ? rpc.Status.Detail : error.Message, InfoBarSeverity.Warning);
                    }
                    finally
                    {
                        fromBrowser.IsEnabled = true;
                    }
                };
                controls.Children.Add(fromBrowser);
            }
            if (integration.Configured)
            {
                var clear = new Button { Content = WireText.T("Disconnect") };
                clear.Click += async (_, _) =>
                {
                    if (!await Dialogs.ConfirmAsync($"Disconnect {name}?", "Kopuz forgets its settings and sign-in.", "Disconnect")) return;
                    if (await Session.Try(cancel => Session.Daemon.Api.ClearIntegrationAsync(new IntegrationId { Id = integration.Id }, cancellationToken: cancel).ResponseAsync))
                        Reload();
                };
                controls.Children.Add(clear);
            }
            Card("", name, integration.Configured ? "Connected" : "Not set up", controls);
        }
    }

    private async Task AddPluginsAsync(CancellationToken token)
    {
        var catalog = await Session.Daemon.Api.GetPluginsAsync(new GetPluginsRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        var installed = catalog.Plugins.Where(plugin => plugin.HasInstalledVersion).ToList();
        var available = catalog.Plugins.Where(plugin => !plugin.HasInstalledVersion).ToList();
        Header("Installed");
        if (installed.Count == 0) _body.Children.Add(new TextBlock { Text = "No plugins installed.", Style = Res("Secondary") });
        foreach (var plugin in installed) PluginCard(plugin);
        Header("Available");
        if (catalog.HasMarketplaceError)
            _body.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = "Couldn't reach the plugin marketplace", Message = catalog.MarketplaceError });
        else if (available.Count == 0)
            _body.Children.Add(new TextBlock { Text = "Nothing new in the marketplace.", Style = Res("Secondary") });
        foreach (var plugin in available) PluginCard(plugin);
        var integrations = new StackPanel { Spacing = 8 };
        var integrationsHeading = new TextBlock
        {
            Text = "Live plugin panels",
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            Margin = new Thickness(0, 12, 0, 4),
            Visibility = Visibility.Collapsed,
        };
        _body.Children.Add(integrationsHeading);
        _body.Children.Add(integrations);
        await Controls.PluginPanels.PopulateIntegrationsAsync(integrations, token, () =>
            integrationsHeading.Visibility = integrations.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed);
    }

    /// <summary>What installing <paramref name="plugin"/>, or its waiting update, agrees to: its hosts plus a marker per
    /// grant, as <c>api::PluginInfo::consent</c> builds it, and the lines that show it to the user.</summary>
    private static (List<string> Consent, List<string> Shown) Consent(PluginInfo plugin)
    {
        var hosts = (plugin.Update?.Network ?? plugin.Network).ToList();
        var consent = new List<string>(hosts);
        var shown = new List<string>();
        if (hosts.Count > 0) shown.Add($"reach {Hosts(hosts)}");
        bool Adds(string grant) => plugin.Update?.AddedHosts.Contains(grant) == true;
        foreach (var (grant, held, label) in new[]
        {
            ("$playback:control", plugin.ControlsPlayback, "play, pause, skip and change the queue"),
            ("$library:read", plugin.ReadsLibrary, "read your library, playlists and favorites"),
            ("$audio:read", plugin.ReadsAudio, "read the audio of your songs"),
            ("$storage:own", plugin.KeepsStorage, "keep a small store of its own"),
            ("$folders:read", plugin.ReadsFolders, "read the files in your sources' folders"),
        })
        {
            if (!held && !Adds(grant)) continue;
            consent.Add(grant);
            shown.Add(label);
        }
        return (consent, shown);
    }

    private static string Hosts(IEnumerable<string> hosts) => string.Join(", ", hosts.Select(host => host == "$server" ? "your server" : host));

    private void PluginCard(PluginInfo plugin)
    {
        var details = Format.Join(plugin.Author.Length > 0 ? WireText.F("by { $author }", plugin.Author) : null,
            plugin.HasInstalledVersion ? $"v{plugin.InstalledVersion}" : plugin.HasAvailableVersion ? $"v{plugin.AvailableVersion}" : null,
            plugin.System ? "Built in" : null,
            plugin.Network.Count > 0 ? $"Reaches {Hosts(plugin.Network)}" : null);
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (!plugin.System)
        {
            if (!plugin.HasInstalledVersion || plugin.Update is not null)
            {
                var install = new Button { Content = plugin.HasInstalledVersion ? "Update" : "Install", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
                install.Click += async (_, _) =>
                {
                    // The version being installed (its update, if one waits) is what the user agrees to, hosts and grants alike.
                    var (consent, shown) = Consent(plugin);
                    if (!await Dialogs.ConfirmAsync($"{(plugin.HasInstalledVersion ? "Update" : "Install")} {plugin.Name}?",
                            shown.Count > 0 ? "It will be able to:\n• " + string.Join("\n• ", shown) : "It asks for no network access or permissions.", "Allow")) return;
                    install.IsEnabled = false;
                    var request = new InstallPluginRequest { Id = plugin.Id };
                    request.Network.AddRange(consent);
                    if (await Session.Try(cancel => Session.Daemon.Api.InstallPluginAsync(request, cancellationToken: cancel).ResponseAsync)) Reload();
                    install.IsEnabled = true;
                };
                controls.Children.Add(install);
            }
            if (plugin.HasInstalledVersion)
            {
                var remove = new Button { Content = WireText.T("Remove") };
                remove.Click += async (_, _) =>
                {
                    if (!await Dialogs.ConfirmAsync($"Remove {plugin.Name}?", "Its settings go with it.", "Remove")) return;
                    if (await Session.Try(cancel => Session.Daemon.Api.UninstallPluginAsync(new PluginId { Id = plugin.Id }, cancellationToken: cancel).ResponseAsync)) Reload();
                };
                controls.Children.Add(remove);
            }
        }
        Card("", plugin.Name, Format.Join(plugin.Description, details), controls);
    }

    private void AddGeneral(Config config)
    {
        Header("General");
        var check = new Button { Content = WireText.T("Check now") };
        check.Click += async (_, _) =>
        {
            check.IsEnabled = false;
            try
            {
                var status = await Session.Daemon.Api.CheckForUpdateAsync(new CheckForUpdateRequest(), cancellationToken: Session.Lifetime);
                if (status.StateCase == UpdateStatus.StateOneofCase.Current) Session.Notify("Kopuz is up to date", InfoBarSeverity.Success);
            }
            catch (RpcException error)
            {
                Session.Error(error);
            }
            check.IsEnabled = true;
        };
        Card("", "Check for updates automatically", null,
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { check, Toggle(config.AutoCheckUpdates, value => new ConfigEdit { AutoCheckUpdates = value }) } },
            SettingKey.AutoCheckUpdates);
        Card("", "Keep running in the notification area", "Closing the window keeps Kopuz running in the tray.",
            Toggle(config.MinimizeToTray, value => new ConfigEdit { MinimizeToTray = value }), SettingKey.MinimizeToTray);
        var songToasts = new ToggleSwitch { IsOn = SongToasts.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        songToasts.Toggled += (_, _) => SongToasts.Enabled = songToasts.IsOn;
        Card("\uE7E7", "Notify me when the song changes", "Shows a Windows notification with the cover while Kopuz is in the background.", songToasts);

        var shortcuts = new Button { Content = WireText.T("Edit") };
        shortcuts.Click += (_, _) => _ = Controls.ShortcutSheet.ShowAsync();
        Card("\uE765", "Keyboard shortcuts", "See every shortcut and change the keys. Ctrl+/ opens this anywhere.", shortcuts);

        var setupAgain = new Button { Content = WireText.T("Run setup") };
        setupAgain.Click += async (_, _) =>
        {
            await Controls.FirstRun.StoreAsync(false);
            Session.Window.ShowFirstRun();
        };
        Card("\uE7BE", "Run setup again", "Walk through language, music, look, playback, services and privacy again.", setupAgain);

        Header("Troubleshooting");
        var logCollection = new ToggleSwitch
        {
            IsOn = config.HasLogCollectionEnabled && config.LogCollectionEnabled,
            OnContent = WireText.T("On"),
            OffContent = WireText.T("Off"),
            MinWidth = 0,
        };
        var revertingLogCollection = false;
        logCollection.Toggled += async (_, _) =>
        {
            if (revertingLogCollection) return;
            var wanted = logCollection.IsOn;
            logCollection.IsEnabled = false;
            try
            {
                if (await ApplyAsync(new ConfigEdit { LogCollectionEnabled = new OptionalBool { Value = wanted } })) return;
                revertingLogCollection = true;
                logCollection.IsOn = !wanted;
                revertingLogCollection = false;
            }
            finally
            {
                logCollection.IsEnabled = !Locked(SettingKey.LogCollectionEnabled);
            }
        };
        Card("", WireText.Key("log_collection"), WireText.Key("log_collection_description"),
            logCollection, SettingKey.LogCollectionEnabled);
        var logUrlBox = new TextBox
        {
            Width = 260,
            PlaceholderText = "https://logs.kopuz.moe",
            Text = config.HasLogCollectionUrl && config.LogCollectionUrl.Length > 0 ? config.LogCollectionUrl : "https://logs.kopuz.moe",
        };
        var saveLogUrl = new Button { Content = WireText.T("Save") };
        saveLogUrl.Click += (_, _) =>
        {
            var value = logUrlBox.Text.Trim();
            if (value.Length == 0)
            {
                value = "https://logs.kopuz.moe";
                logUrlBox.Text = value;
            }
            Apply(new ConfigEdit { LogCollectionUrl = value });
        };
        Card("", WireText.Key("log_collection_url"), WireText.Key("log_collection_url_description"),
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { logUrlBox, saveLogUrl } },
            SettingKey.LogCollectionUrl);
        Card("", "Detailed logs", "Record more to the log files. Slower; turn it off when you're done.",
            Toggle(config.TracingEnabled, value => new ConfigEdit { TracingEnabled = value }), SettingKey.TracingEnabled);
        var logs = new Button { Content = WireText.T("Open folder") };
        logs.Click += async (_, _) =>
        {
            var root = App.DataPath;
            var folder = Directory.Exists(Path.Combine(root, "logs")) ? Path.Combine(root, "logs") : root;
            Directory.CreateDirectory(folder);
            await Windows.System.Launcher.LaunchFolderPathAsync(folder);
        };
        Card("", "Log files", "Attach these when reporting a problem.", logs);
    }

    private static async Task<List<Choice<string>>> OutputDevicesAsync(CancellationToken token)
    {
        var devices = new List<Choice<string>> { new("Windows default", "") };
        try
        {
            var result = await Session.Daemon.Api.GetOutputDevicesAsync(new GetOutputDevicesRequest(), cancellationToken: token);
            devices.AddRange(result.Devices.Where(device => device.Id.Length > 0).DistinctBy(device => device.Id)
                .Select(device => new Choice<string>(device.Name, device.Id)));
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
        }
        return devices;
    }
}
