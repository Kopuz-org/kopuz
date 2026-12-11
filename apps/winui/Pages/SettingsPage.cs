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

    protected override void ShowDisconnected()
    {
        _body.Children.Clear();
        _body.Children.Add(new TextBlock { Text = "Settings", Style = Res("PageTitle"), Margin = new Thickness(0, 0, 0, 16) });
        AddAppearance();
        _body.Children.Add(Disconnected());
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        _view = await Session.Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: token);
        var devices = await OutputDevicesAsync(token);
        token.ThrowIfCancellationRequested();
        _body.Children.Clear();
        _body.Children.Add(new TextBlock { Text = "Settings", Style = Res("PageTitle"), Margin = new Thickness(0, 0, 0, 16) });
        AddAppearance();
        if (_view.Config is { } config) AddPlayback(config, devices);
        AddLibrary();
        AddAbout();
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];

    private void Header(string text) => _body.Children.Add(new TextBlock
    {
        Text = text, Style = Res("BodyStrongTextBlockStyle"), Margin = new Thickness(0, 24, 0, 6),
    });

    private Border Card(string glyph, string title, string? description, FrameworkElement? control, SettingKey? key = null)
    {
        var grid = new Grid { ColumnSpacing = 16, MinHeight = 44 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 18, VerticalAlignment = VerticalAlignment.Center });
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 1 };
        text.Children.Add(new TextBlock { Text = title, TextWrapping = TextWrapping.Wrap });
        var note = description;
        if (key is { } setting && _view?.Locks.FirstOrDefault(entry => entry.Key == setting) is { } locked)
        {
            if (control is Control input) input.IsEnabled = false;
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
                Foreground = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["TextFillColorSecondaryBrush"] });
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        if (control is not null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(control, 2);
            grid.Children.Add(control);
            if (control is not ToggleSwitch) Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(control, title);
        }
        var card = new Border { Style = Res("Card"), Padding = new Thickness(16, 12, 16, 12), Child = grid, CornerRadius = new CornerRadius(4) };
        _body.Children.Add(card);
        return card;
    }

    private void Apply(ConfigEdit edit)
    {
        _ = ApplyAsync();
        async Task ApplyAsync()
        {
            try
            {
                var report = await Session.Daemon.Api.EditConfigAsync(new EditConfigRequest { Edits = { edit } }, cancellationToken: Session.Lifetime);
                var refused = report.Outcomes.FirstOrDefault(outcome => outcome.OutcomeCase != EditOutcome.OutcomeOneofCase.Applied);
                if (refused is not null) Session.Notify(refused.Invalid?.Reason ?? "That setting is managed elsewhere and can't change here.", InfoBarSeverity.Warning);
            }
            catch (RpcException error)
            {
                Session.Error(error);
            }
        }
    }

    private ToggleSwitch Toggle(bool value, Func<bool, ConfigEdit> edit)
    {
        var toggle = new ToggleSwitch { IsOn = value, OnContent = "On", OffContent = "Off", MinWidth = 0 };
        toggle.Toggled += (_, _) => Apply(edit(toggle.IsOn));
        return toggle;
    }

    private ComboBox Picker<T>(T value, IEnumerable<Choice<T>> options, Func<T, ConfigEdit> edit)
    {
        var choices = options.ToArray();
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
        if (Session.Window.Look == Look.Windows)
        {
            var themes = new[] { new Choice<ElementTheme>("Use system setting", ElementTheme.Default), new("Light", ElementTheme.Light), new("Dark", ElementTheme.Dark) };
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
        Card("", "Theme", "Shared with the Kopuz app on this PC.", Picker(current, options, value => new ConfigEdit { Theme = value }), SettingKey.Theme);
        AddSwatches();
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
                BorderBrush = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"], BorderThickness = new Thickness(1),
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
        Card("", "When the output device changes", null, Picker(config.DeviceChangeBehavior,
            [new("Keep playing", DeviceChangeBehavior.Resume), new("Pause", DeviceChangeBehavior.Pause)],
            value => new ConfigEdit { DeviceChangeBehavior = value }), SettingKey.DeviceChangeBehavior);
        Card("", "Sample rate", null, Picker(config.SampleRateMode,
            [new("Use the device's rate", SampleRateMode.System), new("Match each song", SampleRateMode.Source)],
            value => new ConfigEdit { SampleRateMode = value }), SettingKey.SampleRateMode);
        Card("", "Channels", null, Picker(config.ChannelMode,
            [new("Stereo", ChannelMode.Stereo), new("Mono", ChannelMode.Mono), new("Left only", ChannelMode.LeftOnly),
             new("Right only", ChannelMode.RightOnly), new("Swap left and right", ChannelMode.SwapLeftRight)],
            value => new ConfigEdit { ChannelMode = value }), SettingKey.ChannelMode);

        var gain = config.ReplayGain ?? new ReplayGainSettings();
        Card("", "Volume leveling (ReplayGain)", "Evens out loudness between songs.", Picker(gain.Mode,
            [new("Off", ReplayGainMode.Off), new("By song", ReplayGainMode.Track), new("By album", ReplayGainMode.Album), new("Automatic", ReplayGainMode.Auto)],
            value =>
            {
                var updated = gain.Clone();
                updated.Mode = value;
                return new ConfigEdit { ReplayGain = updated };
            }), SettingKey.ReplayGain);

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
        Card("", "Skip explicit songs", null,
            Toggle(config.SkipExplicit, value => new ConfigEdit { SkipExplicit = value }), SettingKey.SkipExplicit);
        Card("", "Prefer lyrics from my files", "Use lyrics embedded in or next to your files before looking online.",
            Toggle(config.PreferLocalLyrics, value => new ConfigEdit { PreferLocalLyrics = value }), SettingKey.PreferLocalLyrics);
        Card("", "Keep streamed songs for offline listening", "Kopuz caches what you stream and clears it when space runs low.",
            Toggle(!config.HasOfflineCacheEnabled || config.OfflineCacheEnabled, value => new ConfigEdit { OfflineCacheEnabled = value }), SettingKey.OfflineCacheEnabled);
    }

    private void AddLibrary()
    {
        Header("Library");
        var sources = new Button { Content = "Manage" };
        sources.Click += (_, _) => Session.Navigate(typeof(SourcesPage));
        Card("", "Music sources", Session.Source is { } source ? $"Playing from {source.Name}" : "No source selected", sources);
        var capabilities = Session.Capabilities;
        if (capabilities.ScanFolders || capabilities.Sync)
        {
            var refresh = new Button { Content = capabilities.ScanFolders ? "Scan now" : "Sync now" };
            refresh.Click += (_, _) => _ = Actions.RefreshLibraryAsync();
            Card("", capabilities.ScanFolders ? "Scan music folders" : "Sync library", "Pick up songs added or changed since the last time.", refresh);
        }
        var offline = new ToggleSwitch { IsOn = Session.Network is { } network && network.OfflineMode != OfflineMode.Off, OnContent = "On", OffContent = "Off" };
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
        var activity = new Button { Content = "Open" };
        activity.Click += (_, _) => Session.Navigate(typeof(ActivityPage), "Listening");
        Card("", "Listening history", "Your last 30 days of plays.", activity);
    }

    private void AddAbout()
    {
        Header("About");
        var version = typeof(SettingsPage).Assembly.GetName().Version?.ToString(3) ?? "";
        Card("", "Kopuz for Windows", Format.Join(version.Length > 0 && version != "0.0.0" ? $"Version {version}" : "Development build",
            Session.Daemon.Connected ? "Connected to the Kopuz service" : null), null);
        Card("", "Keyboard shortcuts",
            "Ctrl+P play or pause · Ctrl+F next · Ctrl+B previous · Ctrl+E search · Alt+Left back · Media keys work anywhere", null);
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
