using System.IO.Compression;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Microsoft.Win32;

namespace Kopuz.Pages;

/// <summary>Settings the way Windows lays them out: grouped cards, each applying its change as it is made.</summary>
public sealed partial class SettingsPage : KopuzPage
{
    private const string StartupRunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string StartupValueName = "Kopuz";

    private readonly StackPanel _root = new() { Spacing = 4, Padding = new Thickness(36, 28, 36, 48) };
    private readonly TextBlock _title = new() { Style = Res("PageTitle") };
    private readonly AutoSuggestBox _searchBox = new()
    {
        Width = 220,
        VerticalAlignment = VerticalAlignment.Bottom,
        QueryIcon = new SymbolIcon(Symbol.Filter),
    };
    private readonly SelectorBar _tabs = new() { Margin = new Thickness(0) };
    private readonly ScrollViewer _tabScroll;
    private readonly StackPanel _body = new() { Spacing = 4 };
    private readonly List<DispatcherQueueTimer> _timers = [];
    private readonly List<Action> _flushBeforeStop = [];
    private readonly DispatcherQueueTimer _configReconcile;
    private ConfigView? _view;
    private string _search = "";
    private bool _subscribed;
    private bool _syncingTabs;
    private long _ignoreConfigUntilTick;

    public SettingsPage()
    {
        var top = new Grid { ColumnSpacing = 16, Margin = new Thickness(0, 0, 0, 8) };
        top.ColumnDefinitions.Add(new ColumnDefinition());
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.Children.Add(_title);
        Grid.SetColumn(_searchBox, 1);
        top.Children.Add(_searchBox);
        _searchBox.TextChanged += (_, args) =>
        {
            if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            _search = _searchBox.Text.Trim();
            ApplySearchFilter();
        };

        foreach (var category in Categories)
            _tabs.Items.Add(new SelectorBarItem { Text = WireText.T(category), Tag = category });
        _tabs.SelectionChanged += (sender, _) =>
        {
            if (_syncingTabs || sender.SelectedItem?.Tag is not string chosen || chosen == _category) return;
            _category = chosen;
            Reload();
        };
        _tabScroll = new ScrollViewer
        {
            Content = _tabs,
            HorizontalScrollMode = ScrollMode.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
            Margin = new Thickness(0, 0, 0, 8),
        };
        SideScroll.Attach(_tabScroll);

        _configReconcile = DispatcherQueue.CreateTimer();
        _configReconcile.IsRepeating = false;
        _configReconcile.Tick += (_, _) => OnExternalConfigChanged();

        _root.Children.Add(top);
        _root.Children.Add(_tabScroll);
        _root.Children.Add(_body);
        Content = Column(_root);
        Loaded += (_, _) =>
        {
            if (_subscribed) return;
            _subscribed = true;
            Session.ConfigChanged += OnExternalConfigChanged;
            Session.PluginsChanged += OnPluginsChanged;
        };
        Unloaded += (_, _) =>
        {
            _configReconcile.Stop();
            StopTimers(flush: true);
            if (!_subscribed) return;
            _subscribed = false;
            Session.ConfigChanged -= OnExternalConfigChanged;
            Session.PluginsChanged -= OnPluginsChanged;
        };
    }

    private void SyncChrome(bool connected)
    {
        _title.Text = WireText.T("Settings");
        var filterLabel = WireText.T("Filter settings");
        _searchBox.PlaceholderText = filterLabel;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_searchBox, filterLabel);
        _searchBox.Visibility = connected ? Visibility.Visible : Visibility.Collapsed;
        _tabScroll.Visibility = connected ? Visibility.Visible : Visibility.Collapsed;
        _syncingTabs = true;
        try
        {
            foreach (var item in _tabs.Items)
                if (item.Tag is string cat) item.Text = WireText.T(cat);
            var target = _tabs.Items.FirstOrDefault(item => (string?)item.Tag == _category) ?? _tabs.Items.FirstOrDefault();
            if (!ReferenceEquals(_tabs.SelectedItem, target)) _tabs.SelectedItem = target;
        }
        finally
        {
            _syncingTabs = false;
        }
    }

    public override string? Section => "Settings";

    protected override bool ReloadsOnLibrary => false;

    protected override bool ReloadsOnReconnect => true;

    protected override void OnNavigatedFrom(NavigationEventArgs args)
    {
        _configReconcile.Stop();
        StopTimers(flush: true);
        base.OnNavigatedFrom(args);
    }

    private void StopTimers(bool flush = false)
    {
        var flushes = _flushBeforeStop.ToArray();
        _flushBeforeStop.Clear();
        if (flush)
        {
            foreach (var run in flushes) run();
        }
        foreach (var timer in _timers) timer.Stop();
        _timers.Clear();
    }

    private DispatcherQueueTimer TrackTimer(TimeSpan interval)
    {
        var timer = DispatcherQueue.CreateTimer();
        timer.Interval = interval;
        timer.IsRepeating = false;
        _timers.Add(timer);
        return timer;
    }

    private void OnExternalConfigChanged()
    {
        if (!IsActivePage) return;
        var now = Environment.TickCount64;
        if (now < _ignoreConfigUntilTick || _timers.Any(timer => timer.IsRunning))
        {
            _configReconcile.Stop();
            var delayMs = Math.Max(200, _ignoreConfigUntilTick - now + 40);
            _configReconcile.Interval = TimeSpan.FromMilliseconds(delayMs);
            _configReconcile.Start();
            return;
        }
        if (_view is not null && Session.ConfigView?.Revision == _view.Revision) return;
        Reload();
    }

    private void OnPluginsChanged()
    {
        if (_category is "Plugins" or "Integrations") Reload();
    }

    protected override void ShowDisconnected()
    {
        StopTimers();
        SyncChrome(connected: false);
        _body.Children.Clear();
        AddAppearance();
        _body.Children.Add(Disconnected());
    }

    protected override void ShowError(RpcException error)
    {
        StopTimers();
        SyncChrome(connected: false);
        _body.Children.Clear();
        _body.Children.Add(Message("\uE783", "Couldn't load settings", Session.DescribeError(error), ("Try again", Reload, true)));
    }

    private static string _category = "Appearance";
    private static readonly string[] Categories = ["Appearance", "Playback", "Lyrics", "Library", "Integrations", "Plugins", "General"];

    protected override async Task LoadAsync(CancellationToken token)
    {
        StopTimers();
        SyncChrome(connected: true);
        _view = await Session.Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: token);
        _ignoreConfigUntilTick = Environment.TickCount64 + 600;
        Session.ApplyConfigView(_view);
        token.ThrowIfCancellationRequested();
        _body.Children.Clear();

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
        ApplySearchFilter();
    }

    private TextBlock? _noMatches;

    private void ApplySearchFilter()
    {
        var q = _search;
        if (_noMatches is not null)
        {
            _body.Children.Remove(_noMatches);
            _noMatches = null;
        }
        TextBlock? currentHeader = null;
        var headerHasVisible = false;
        var anyVisible = false;
        for (var i = 0; i < _body.Children.Count; i++)
        {
            var child = _body.Children[i];
            if (child is TextBlock { Tag: "section-header" } header)
            {
                if (currentHeader is not null)
                    currentHeader.Visibility = q.Length == 0 || headerHasVisible ? Visibility.Visible : Visibility.Collapsed;
                currentHeader = header;
                headerHasVisible = false;
                continue;
            }
            if (child is Border { Tag: string searchable } card)
            {
                var show = q.Length == 0 || searchable.Contains(q, StringComparison.CurrentCultureIgnoreCase);
                card.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
                if (show)
                {
                    headerHasVisible = true;
                    anyVisible = true;
                }
            }
            else if (child is FrameworkElement fe)
            {
                if (q.Length > 0) fe.Visibility = Visibility.Collapsed;
                else
                {
                    fe.Visibility = Visibility.Visible;
                    headerHasVisible = true;
                }
            }
        }
        if (currentHeader is not null)
            currentHeader.Visibility = q.Length == 0 || headerHasVisible ? Visibility.Visible : Visibility.Collapsed;
        if (q.Length > 0 && !anyVisible)
        {
            _noMatches = new TextBlock
            {
                Text = WireText.T("No matching settings in this section."),
                Style = Res("Secondary"),
                Margin = new Thickness(0, 20, 0, 0),
            };
            _body.Children.Add(_noMatches);
        }
    }

    private static Style Res(string key) => (Style)Application.Current.Resources[key];

    private void Header(string text)
    {
        text = WireText.T(text);
        var header = new TextBlock
        {
            Text = text, Style = Res("BodyStrongTextBlockStyle"), Margin = new Thickness(0, 28, 0, 8), Tag = "section-header",
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetHeadingLevel(header, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        _body.Children.Add(header);
    }

    private Border Card(string glyph, string title, string? description, FrameworkElement? control, SettingKey? key = null, bool dataTitle = false)
    {
        var grid = new Grid { ColumnSpacing = 16, MinHeight = 44 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center });
        var displayTitle = dataTitle ? title : WireText.T(title);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 2 };
        var titleBlock = new TextBlock { Text = displayTitle, TextWrapping = TextWrapping.Wrap };
        if (dataTitle) UiText.Skip(titleBlock);
        text.Children.Add(titleBlock);
        var note = description is null ? null : WireText.T(description);
        if (!string.IsNullOrEmpty(note))
            text.Children.Add(new TextBlock
            {
                Text = note, Style = Res("CaptionTextBlockStyle"), TextWrapping = TextWrapping.Wrap,
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            });
        if (key is { } setting && _view?.Locks.FirstOrDefault(entry => entry.Key == setting) is { } locked)
        {
            if (control is not null) Lock(control);
            text.Children.Add(new TextBlock
            {
                Text = Session.DescribeLock(locked),
                Style = Res("CaptionTextBlockStyle"),
                TextWrapping = TextWrapping.Wrap,
                Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush"),
            });
        }
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        if (control is not null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(control, 2);
            grid.Children.Add(control);
            SetControlAutomationName(control, displayTitle);
        }
        var card = new Border
        {
            Style = Res("Card"),
            Padding = new Thickness(16, 12, 16, 12),
            Child = grid,
            CornerRadius = new CornerRadius(4),
            Tag = $"{displayTitle} {note}",
        };
        _body.Children.Add(card);
        return card;
    }

    private static void SetControlAutomationName(FrameworkElement control, string title)
    {
        if (control is StackPanel panel)
        {
            foreach (var child in panel.Children)
            {
                if (child is Slider or ToggleSwitch or TextBox or ComboBox &&
                    string.IsNullOrEmpty(Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(child)))
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(child, title);
            }
        }
        else if (string.IsNullOrEmpty(Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(control)))
        {
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(control, title);
        }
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
        if (edit is null) return;
        _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
        _ = ApplyAsync(edit);
    }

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
                if (edit.HasLanguage || edit.HasTheme) await Session.RefreshConfigAsync();
                return true;
            }
            var lockedKey = Session.KeyOf(edit);
            var reason = refused.OutcomeCase == EditOutcome.OutcomeOneofCase.Locked
                ? Session.DescribeLock(report.View?.Locks.FirstOrDefault(l => l.Key == lockedKey) ?? Session.ConfigView?.Locks.FirstOrDefault(l => l.Key == lockedKey))
                : refused.Invalid?.Reason ?? WireText.T("That setting is managed elsewhere and can't change here.");
            Session.Notify(reason, InfoBarSeverity.Warning);
            return false;
        }
        catch (RpcException error)
        {
            Session.Error(error);
            return false;
        }
    }

    // ReplayGain is one message behind five controls; each edit builds on the last one the daemon accepted, in turn.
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
        _ignoreConfigUntilTick = Environment.TickCount64 + 1500;
        _ = SaveGainAsync();
        return null;
        async Task SaveGainAsync()
        {
            await _gainSaves.WaitAsync();
            try
            {
                var updated = _gain.Clone();
                change(updated);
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
        var reverting = false;
        toggle.Toggled += async (_, _) =>
        {
            if (reverting) return;
            var wanted = toggle.IsOn;
            var change = edit(wanted);
            if (change is null) return;
            _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
            if (!await ApplyAsync(change))
            {
                reverting = true;
                toggle.IsOn = !wanted;
                reverting = false;
            }
        };
        return toggle;
    }

    private ComboBox Picker<T>(T value, IEnumerable<Choice<T>> options, Func<T, ConfigEdit?> edit, bool translateLabels = true)
    {
        var choices = options.Select(option => translateLabels ? option with { Label = WireText.T(option.Label) } : option).ToArray();
        var box = new ComboBox { ItemsSource = choices, MinWidth = 220 };
        var previous = choices.FirstOrDefault(choice => EqualityComparer<T>.Default.Equals(choice.Value, value)) ?? choices.FirstOrDefault();
        box.SelectedItem = previous;
        var reverting = false;
        box.SelectionChanged += async (_, _) =>
        {
            if (reverting || box.SelectedItem is not Choice<T> chosen) return;
            var change = edit(chosen.Value);
            if (change is null)
            {
                previous = chosen;
                return;
            }
            _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
            if (await ApplyAsync(change))
            {
                previous = chosen;
            }
            else
            {
                reverting = true;
                box.SelectedItem = previous;
                reverting = false;
            }
        };
        return box;
    }

    /// <summary>A slider that sends its value a moment after the last move, reverting on refusal.</summary>
    private StackPanel Slide(double min, double max, double step, double value, Func<double, string> label, Func<double, ConfigEdit?> edit, double width = 200)
    {
        var accepted = Math.Clamp(value, min, max);
        var slider = new Slider { Minimum = min, Maximum = max, StepFrequency = step, Value = accepted, Width = width };
        var text = new TextBlock { Text = label(accepted), VerticalAlignment = VerticalAlignment.Center, MinWidth = 56, TextAlignment = TextAlignment.Right };
        var timer = TrackTimer(TimeSpan.FromMilliseconds(420));
        var reverting = false;
        timer.Tick += async (_, _) =>
        {
            var wanted = slider.Value;
            var change = edit(wanted);
            if (change is null)
            {
                accepted = wanted;
                return;
            }
            _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
            if (await ApplyAsync(change))
            {
                accepted = wanted;
            }
            else
            {
                reverting = true;
                slider.Value = accepted;
                text.Text = label(accepted);
                reverting = false;
            }
        };
        slider.ValueChanged += (_, args) =>
        {
            if (reverting) return;
            text.Text = label(args.NewValue);
            timer.Stop();
            timer.Start();
        };
        return new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { text, slider } };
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
        Card("\uE771", "Look", "Windows uses Mica and your accent colour. Kopuz uses the Kopuz app's themes.", look);
        if (Session.Config is { } cfg)
        {
            var langs = WireText.AvailableLocales.Select(entry => new Choice<string>(entry.Code == "auto" ? WireText.T(entry.Label) : entry.Label, entry.Code));
            Card("\uE774", "Language", "Choose the display language or follow Windows.",
                Picker(string.IsNullOrEmpty(cfg.Language) ? "auto" : cfg.Language, langs, value => new ConfigEdit { Language = value }, translateLabels: false),
                SettingKey.Language);
        }
        if (Session.Window.Look == Look.Windows)
        {
            var themes = new[]
            {
                new Choice<ElementTheme>(WireText.T("Use system setting"), ElementTheme.Default),
                new(WireText.T("Light"), ElementTheme.Light),
                new(WireText.T("Dark"), ElementTheme.Dark),
            };
            var theme = new ComboBox { ItemsSource = themes, MinWidth = 220, SelectedItem = themes.First(choice => choice.Value == Session.Window.Theme) };
            theme.SelectionChanged += (_, _) =>
            {
                if (theme.SelectedItem is Choice<ElementTheme> chosen) Session.Window.Theme = chosen.Value;
            };
            Card("\uE790", "App theme", null, theme);
            return;
        }
        var current = Session.Config?.Theme is { Length: > 0 } name ? name : "default";
        var options = Palette.BuiltIn.Select(palette => new Choice<string>(Palette.Label(palette.Name), palette.Name)).ToList();
        options.Add(new Choice<string>(WireText.T("System"), "system"));
        options.Add(new Choice<string>(WireText.T("Album art"), "album-art"));
        options.Add(new Choice<string>(WireText.T("Live file"), "live"));
        if (Session.Config?.CustomThemes is { } custom)
            options.AddRange(custom.OrderBy(entry => entry.Value.Name.Length > 0 ? entry.Value.Name : entry.Key, StringComparer.CurrentCultureIgnoreCase)
                .Select(entry => new Choice<string>(entry.Value.Name.Length > 0 ? entry.Value.Name : entry.Key, entry.Key)));
        if (options.All(option => option.Value != current)) options.Insert(0, new Choice<string>(Palette.Label(current), current));
        Card("\uE790", "Theme", "Shared with the Kopuz app on this PC.",
            Picker(current, options, value => new ConfigEdit { Theme = value }, translateLabels: false), SettingKey.Theme);

        if (string.Equals(current, "live", StringComparison.OrdinalIgnoreCase) && Session.Config is { } liveCfg)
        {
            var livePath = new TextBox { Width = 240, Text = liveCfg.LiveThemePath, PlaceholderText = @"C:\path\to\colors.json" };
            var browseLive = new Button { Content = WireText.T("Choose…") };
            browseLive.Click += async (_, _) =>
            {
                if (await Dialogs.PickSingleFileAsync(".json") is not { } file) return;
                livePath.Text = file.Path;
                if (await ApplyAsync(new ConfigEdit { LiveThemePath = file.Path })) Reload();
            };
            var saveLive = new Button { Content = WireText.T("Save") };
            saveLive.Click += async (_, _) =>
            {
                if (await ApplyAsync(new ConfigEdit { LiveThemePath = livePath.Text.Trim() })) Reload();
            };
            Card("\uE8E5", "Live theme file", "Matugen or pywal JSON file watched for colour updates.",
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { livePath, browseLive, saveLive } },
                SettingKey.LiveThemePath);
        }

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
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { edit, Share(theme), delete } },
                SettingKey.CustomThemes, dataTitle: true);
        }
    }

    /// <summary>The palette's tokens as chips, so a theme can be judged before living with it.</summary>
    private void AddSwatches()
    {
        var palette = Session.Window.CurrentPalette;
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        foreach (var (label, hex) in new[]
        {
            ("Background", palette.Bg), ("Raised", palette.Raised), ("Text", palette.Text), ("Muted", palette.TextMuted),
            ("Accent", palette.Accent), ("Soft", palette.AccentSoft), ("Highlight", palette.Highlight), ("Progress", palette.Progress), ("Danger", palette.Danger),
        })
        {
            var chip = new Border
            {
                Width = 28, Height = 28, CornerRadius = new CornerRadius(14), Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Palette.Parse(hex)),
                BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), BorderThickness = new Thickness(1),
            };
            ToolTipService.SetToolTip(chip, $"{label} {hex}");
            row.Children.Add(chip);
        }
        Card("\uE7F4", "Colours", null, row);
    }

    private void AddPlayback(Config config, List<Choice<string>> devices)
    {
        Header("Playback");
        var preferred = config.HasOutputDevice ? config.OutputDevice : "";
        if (preferred.Length > 0 && devices.All(device => device.Value != preferred))
            devices.Add(new Choice<string>($"{preferred} ({WireText.T("not connected")})", preferred));
        var outputPicker = Picker(preferred, devices, value =>
        {
            var device = new OptionalString();
            if (value.Length > 0) device.Value = value;
            return new ConfigEdit { OutputDevice = device };
        }, translateLabels: false);
        var refreshDevices = new Button { Content = new FontIcon { Glyph = "\uE72C", FontSize = 14 } };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(refreshDevices, WireText.T("Refresh audio devices"));
        ToolTipService.SetToolTip(refreshDevices, WireText.T("Refresh audio devices"));
        refreshDevices.Click += (_, _) => Reload();
        Card("\uE7F5", "Audio output", "Where Kopuz plays sound.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { outputPicker, refreshDevices } }, SettingKey.OutputDevice);
        Card("\uE9F5", "Exclusive mode", "Take sole control of the device for bit-perfect output.",
            Toggle(config.ExclusiveOutput, value => new ConfigEdit { ExclusiveOutput = value }), SettingKey.ExclusiveOutput);
        Card("\uE7E8", "On output device change", null, Picker(config.DeviceChangeBehavior,
            [new("Keep playing", DeviceChangeBehavior.Resume), new("Pause", DeviceChangeBehavior.Pause)],
            value => new ConfigEdit { DeviceChangeBehavior = value }), SettingKey.DeviceChangeBehavior);
        Card("\uE9D2", "Sample rate", null, Picker(config.SampleRateMode,
            [new("Use the device's rate", SampleRateMode.System), new("Match each song", SampleRateMode.Source)],
            value => new ConfigEdit { SampleRateMode = value }), SettingKey.SampleRateMode);
        Card("\uE7F6", "Channels", null, Picker(config.ChannelMode,
            [new("Stereo", ChannelMode.Stereo), new("Mono", ChannelMode.Mono), new("Left only", ChannelMode.LeftOnly),
             new("Right only", ChannelMode.RightOnly), new("Swap left and right", ChannelMode.SwapLeftRight)],
            value => new ConfigEdit { ChannelMode = value }), SettingKey.ChannelMode);

        _gain = config.ReplayGain?.Clone() ?? new ReplayGainSettings();
        var gainModePicker = Picker(_gain.Mode,
            [new("Off", ReplayGainMode.Off), new("By song", ReplayGainMode.Track), new("By album", ReplayGainMode.Album), new("Automatic", ReplayGainMode.Auto)],
            value => Gain(settings => settings.Mode = value));
        Card("\uE994", "Volume leveling (ReplayGain)", "Evens out loudness between songs.", gainModePicker, SettingKey.ReplayGain);

        Card("\uE8CB", "Crossfade", "Blend the end of one song into the next.",
            Slide(0, 12, 1, config.CrossfadeSeconds, value => $"{value:0} s", value => new ConfigEdit { CrossfadeSeconds = (uint)Math.Round(value) }),
            SettingKey.CrossfadeSeconds);
        Card("\uE945", "Smart crossfade", "Skip the fade where an album plays gaplessly.",
            Toggle(!config.HasSmartCrossfade || config.SmartCrossfade, value => new ConfigEdit { SmartCrossfade = value }), SettingKey.SmartCrossfade);
        Card("\uE8AB", "Soft track switch", "Fade smoothly when you manually skip or pick another song instead of cutting abruptly.",
            Toggle(config.SoftSwitch, value => new ConfigEdit { SoftSwitch = value }), SettingKey.SoftSwitch);
        Card("\uE93E", "Keep the music going", "Play similar songs when the queue runs out.",
            Toggle(config.AutoplayRadio, value => new ConfigEdit { AutoplayRadio = value }), SettingKey.AutoplayRadio);
        Card("\uE7BA", "Skip explicit tracks", "Automatically skip songs marked explicit.",
            Toggle(config.SkipExplicit, value => new ConfigEdit { SkipExplicit = value }), SettingKey.SkipExplicit);
        Card("\uE897", "Skip non-music segments (SponsorBlock)", "Skip intros, outros, and sponsor segments on supported sources.",
            Toggle(config.SkipSponsors, value => new ConfigEdit { SkipSponsors = value }), SettingKey.SkipSponsors);
        AddPlaybackMore(config, gainModePicker);
    }

    private void AddLibrary()
    {
        Header("Library");
        var sources = new Button { Content = WireText.T("Manage") };
        sources.Click += (_, _) => Session.Navigate(typeof(SourcesPage));
        Card("\uE8F1", "Music sources", Session.Source is { } source ? WireText.F("Listening from { $source }", source.Name) : "No source selected", sources);
        var capabilities = Session.Capabilities;
        if (capabilities.ScanFolders || capabilities.Sync)
        {
            var refresh = new Button { Content = WireText.T(capabilities.ScanFolders ? "Scan now" : "Sync now") };
            refresh.Click += (_, _) => _ = Actions.RefreshLibraryAsync();
            Card("\uE72C", capabilities.ScanFolders ? "Scan music folders" : "Sync library", "Pick up songs added or changed since the last time.", refresh);
        }
        var offline = new ToggleSwitch { IsOn = Session.Network is { } network && network.OfflineMode != OfflineMode.Off, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        var revertingOffline = false;
        offline.Toggled += async (_, _) =>
        {
            if (revertingOffline) return;
            var wanted = offline.IsOn;
            try
            {
                await Session.Daemon.Api.SetOfflineAsync(new SetOfflineRequest { Offline = wanted }, cancellationToken: Session.Lifetime);
                await Session.RefreshAsync();
            }
            catch (RpcException error)
            {
                Session.Error(error);
                revertingOffline = true;
                offline.IsOn = !wanted;
                revertingOffline = false;
            }
        };
        Card("\uE871", "Offline mode", "Only play what's downloaded or cached, and stay off the network.", offline);
        var activity = new Button { Content = WireText.T("Open") };
        activity.Click += (_, _) => Session.Navigate(typeof(ActivityPage), "Listening");
        Card("\uE81C", "Listening history", "Your recent plays and listening stats.", activity);
    }

    private void AddAbout()
    {
        Header("About");
        var version = typeof(SettingsPage).Assembly.GetName().Version?.ToString(3) ?? "";
        Card("\uE946", "Kopuz for Windows", Format.Join(version.Length > 0 && version != "0.0.0" ? $"Version {version}" : "Development build",
            Session.Daemon.Connected ? "Connected to the Kopuz service" : null), null);
        var debugBtn = new Button { Content = WireText.T("Toggle overlay") };
        debugBtn.Click += (_, _) => Session.Window.ToggleDebugOverlay();
        Card("\uEBE8", "Debug overlay", "Show live daemon, output route, and playback diagnostics (Ctrl+Shift+D).", debugBtn);
        Card("\uE765", "Keyboard shortcuts",
            "Ctrl+P play or pause · Ctrl+F next · Ctrl+B previous · Ctrl+E search · Alt+Left back · Media keys work anywhere", null);
    }

    private void AddAppearanceMore(Config config)
    {
        Header("Interface");
        Card("\uE8B9", "Covers in song lists", null, Toggle(config.ShowRowImages, value => new ConfigEdit { ShowRowImages = value }), SettingKey.ShowRowImages);
        Card("\uE8B7", "Show the source switcher", "The source menu in the title bar.",
            Toggle(config.ShowSourceToggle, value => new ConfigEdit { ShowSourceToggle = value }), SettingKey.ShowSourceToggle);
        Card("\uE81E", "Player bar position", null, Picker(config.PlayerBarPosition == PlayerBarPosition.Top ? PlayerBarPosition.Top : PlayerBarPosition.Bottom,
            [new("Bottom", PlayerBarPosition.Bottom), new("Top", PlayerBarPosition.Top)], value => new ConfigEdit { PlayerBarPosition = value }), SettingKey.PlayerBarPosition);
        Card("\uE916", "Reduce animations", "Turn off page transitions and visualizers.", Toggle(config.ReduceAnimations, value => new ConfigEdit { ReduceAnimations = value }), SettingKey.ReduceAnimations);
        var snow = new ToggleSwitch { IsOn = ChristmasSnow.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        snow.Toggled += (_, _) => ChristmasSnow.Enabled = snow.IsOn;
        Card("\uE787", "Christmas snow", "Snow falls for a moment when Kopuz opens on Christmas Eve and Christmas Day.", snow);

        Header("Now playing");
        Card("\uE91B", "Cover art background", "Blur the song's cover behind the full-screen player.",
            Toggle(config.CoverArtBackground, value => new ConfigEdit { CoverArtBackground = value }), SettingKey.CoverArtBackground);
        Card("\uE706", "Darken the background", null,
            Slide(0, 95, 1, config.CoverArtDarkening, value => $"{value:0}%", value => new ConfigEdit { CoverArtDarkening = (uint)Math.Round(value) }), SettingKey.CoverArtDarkening);
        Card("\uE790", "Background blur", null,
            Slide(0, 100, 1, config.CoverArtBlur, value => $"{value:0}%", value => new ConfigEdit { CoverArtBlur = (uint)Math.Round(value) }), SettingKey.CoverArtBlur);
        Card("\uE740", "Use player bar in fullscreen", "Keep the standard player bar in fullscreen mode.",
            Toggle(config.FullscreenUsePlayerBar, value => new ConfigEdit { FullscreenUsePlayerBar = value }), SettingKey.FullscreenUsePlayerBar);
        var path = UiText.Skip(new TextBlock
        {
            Text = config.CustomBackgroundPath.Length > 0 ? Path.GetFileName(config.CustomBackgroundPath) : WireText.T("None"),
            VerticalAlignment = VerticalAlignment.Center, MaxWidth = 220, TextTrimming = TextTrimming.CharacterEllipsis,
        });
        var choose = new Button { Content = WireText.T("Choose…") };
        choose.Click += async (_, _) =>
        {
            if (await Dialogs.PickImageAsync() is not { } file) return;
            if (await ApplyAsync(new ConfigEdit { CustomBackgroundPath = file.Path })) Reload();
        };
        var remove = new Button { Content = WireText.T("Remove"), IsEnabled = config.CustomBackgroundPath.Length > 0 };
        remove.Click += async (_, _) =>
        {
            if (await ApplyAsync(new ConfigEdit { CustomBackgroundPath = "" })) Reload();
        };
        Card("\uE8B9", "Custom background", "Shown behind the full-screen player instead of the cover.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { path, choose, remove } }, SettingKey.CustomBackgroundPath);
    }

    private void AddPlaybackMore(Config config, ComboBox gainModePicker)
    {
        Card("\uE892", "Previous button", null, Picker(config.BackBehavior == BackBehavior.AlwaysPrev ? BackBehavior.AlwaysPrev : BackBehavior.RewindThenPrev,
            [new("Restart the song first", BackBehavior.RewindThenPrev), new("Always go to the previous song", BackBehavior.AlwaysPrev)],
            value => new ConfigEdit { BackBehavior = value }), SettingKey.BackBehavior);
        var stepPercent = config.VolumeScrollStep is > 0 and <= 1 ? config.VolumeScrollStep * 100 : config.VolumeScrollStep > 1 ? config.VolumeScrollStep : 5;
        Card("\uE995", "Volume scroll step", "How far one turn of the mouse wheel moves the volume.",
            Slide(1, 50, 1, stepPercent, value => $"{value:0}%", value => new ConfigEdit { VolumeScrollStep = (float)(value / 100.0) }), SettingKey.VolumeScrollStep);
        var capabilities = Session.Capabilities;
        if (capabilities.StreamQuality)
            Card("\uE9E9", "Streaming quality", null, Picker(config.StreamQuality == StreamQuality.Unspecified ? StreamQuality.High : config.StreamQuality,
                [new("Low", StreamQuality.Low), new("Normal", StreamQuality.Normal), new("High", StreamQuality.High)],
                value => new ConfigEdit { StreamQuality = value }), SettingKey.StreamQuality);
        if (capabilities.WatchHistory)
            Card("\uE81C", "Pause watch history", "Stop the source recording what you play.",
                Toggle(config.PauseWatchHistory, value => new ConfigEdit { PauseWatchHistory = value }), SettingKey.PauseWatchHistory);
        var gain = _gain;
        var preventClipping = Toggle(gain.PreventClipping, value => Gain(settings => settings.PreventClipping = value));
        var preampRow = Slide(-15, 15, 0.5, gain.PreampDb, value => $"{value:+0.0;-0.0;0} dB", value => Gain(settings => settings.PreampDb = (float)value));
        var fallbackRow = Slide(-15, 15, 0.5, gain.FallbackGainDb, value => $"{value:+0.0;-0.0;0} dB", value => Gain(settings => settings.FallbackGainDb = (float)value));
        var normalize = Toggle(!gain.HasNormalizeLoudness || gain.NormalizeLoudness, value => Gain(settings => settings.NormalizeLoudness = value));
        _restoreGainControls = () =>
        {
            if (gainModePicker.ItemsSource is Choice<ReplayGainMode>[] modes)
                gainModePicker.SelectedItem = modes.FirstOrDefault(choice => choice.Value == _gain.Mode) ?? modes.FirstOrDefault();
            preventClipping.IsOn = _gain.PreventClipping;
            if (preampRow.Children.OfType<Slider>().FirstOrDefault() is { } ps) ps.Value = _gain.PreampDb;
            if (preampRow.Children.OfType<TextBlock>().FirstOrDefault() is { } pl) pl.Text = $"{_gain.PreampDb:+0.0;-0.0;0} dB";
            if (fallbackRow.Children.OfType<Slider>().FirstOrDefault() is { } fs) fs.Value = _gain.FallbackGainDb;
            if (fallbackRow.Children.OfType<TextBlock>().FirstOrDefault() is { } fl) fl.Text = $"{_gain.FallbackGainDb:+0.0;-0.0;0} dB";
            normalize.IsOn = !_gain.HasNormalizeLoudness || _gain.NormalizeLoudness;
        };
        Card("\uE9F5", "Prevent clipping", "Lower the gain where leveling would push a song past full scale.", preventClipping, SettingKey.ReplayGain);
        Card("\uE994", "Leveling pre-amp", null, preampRow, SettingKey.ReplayGain);
        Card("\uE994", "Fallback gain", "Gain applied to songs that carry no ReplayGain tags.", fallbackRow, SettingKey.ReplayGain);
        Card("\uE994", "Normalize streaming loudness", "Even out songs from streaming services that carry no ReplayGain tags.", normalize, SettingKey.ReplayGain);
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
        eq.PreampDb = Math.Clamp(eq.PreampDb, -12, 6);
        var accepted = eq.Clone();
        var eqSaves = new SemaphoreSlim(1, 1);
        var eqVersion = 0;
        var restoringEq = false;
        Action? restoreEqControls = null;
        var preview = TrackTimer(TimeSpan.FromMilliseconds(80));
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
        var commit = TrackTimer(TimeSpan.FromMilliseconds(600));
        async Task CommitEqAsync()
        {
            var snapshot = eq.Clone();
            var version = eqVersion;
            _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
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
        }
        commit.Tick += async (_, _) => await CommitEqAsync();
        _flushBeforeStop.Add(() =>
        {
            if (commit.IsRunning && !eqLocked && Session.Daemon.Connected)
            {
                commit.Stop();
                preview.Stop();
                _ = CommitEqAsync();
            }
        });
        void Changed()
        {
            eqVersion++;
            preview.Stop();
            preview.Start();
            commit.Stop();
            commit.Start();
        }

        var enabled = new ToggleSwitch { IsOn = eq.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        Card("\uE9E9", "Equalizer", "Shape the sound with ten bands.", enabled, SettingKey.Equalizer);
        var sliders = new List<Slider>();
        var preamp = new Slider { Minimum = -12, Maximum = 6, StepFrequency = 0.5, Value = eq.PreampDb, Width = 200 };
        var presetChoices = Presets.Select(entry => new Choice<EqPreset>(WireText.T(entry.Label), entry.Preset)).Append(new Choice<EqPreset>(WireText.T("Custom"), EqPreset.Custom)).ToArray();
        var preset = new ComboBox
        {
            ItemsSource = presetChoices, MinWidth = 180,
            SelectedItem = presetChoices.FirstOrDefault(choice => choice.Value == eq.Preset) ?? presetChoices[^1],
        };
        var settingPreset = false;
        void ApplyPreset(EqPreset target)
        {
            var entry = Presets.First(item => item.Preset == target);
            settingPreset = true;
            eq.Preset = target;
            for (var band = 0; band < 10; band++) sliders[band].Value = entry.Gains[band];
            preamp.Value = Math.Clamp(entry.Preamp, -12, 6);
            settingPreset = false;
            Changed();
        }
        preset.SelectionChanged += (_, _) =>
        {
            if (settingPreset || preset.SelectedItem is not Choice<EqPreset> chosen || chosen.Value == EqPreset.Custom) return;
            ApplyPreset(chosen.Value);
        };
        var resetEq = new Button { Content = WireText.T("Reset") };
        resetEq.Click += (_, _) =>
        {
            if (ReferenceEquals(preset.SelectedItem, presetChoices[0])) ApplyPreset(presetChoices[0].Value);
            else preset.SelectedItem = presetChoices[0];
        };
        Card("\uE8CB", "Preset", null, new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { preset, resetEq } }, SettingKey.Equalizer);
        var preampLabel = new TextBlock { Text = $"{eq.PreampDb:+0.0;-0.0;0} dB", MinWidth = 52, TextAlignment = TextAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
        preamp.ValueChanged += (_, args) =>
        {
            if (restoringEq) return;
            eq.PreampDb = (float)args.NewValue;
            preampLabel.Text = $"{args.NewValue:+0.0;-0.0;0} dB";
            Changed();
        };
        Card("\uE994", "Pre-amp", "Lower it when boosted bands clip.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { preampLabel, preamp } },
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
                    new TextBlock
                    {
                        Text = Bands[band], HorizontalAlignment = HorizontalAlignment.Center, Style = Res("CaptionTextBlockStyle"),
                        Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                    },
                },
            };
            Grid.SetColumn(column, band);
            bands.Children.Add(column);
        }
        _body.Children.Add(new Border { Style = Res("Card"), CornerRadius = new CornerRadius(4), Child = bands, Tag = "Equalizer bands" });
        if (eqLocked) Lock(bands);
        void Gate()
        {
            var open = !eqLocked && enabled.IsOn;
            preset.IsEnabled = resetEq.IsEnabled = open;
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
                preamp.Value = Math.Clamp(eq.PreampDb, -12, 6);
                preampLabel.Text = $"{preamp.Value:+0.0;-0.0;0} dB";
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
        Card("\uE8BD", "Prefer lyrics from my files", "Use lyrics embedded in or next to your files before looking online.",
            Toggle(config.PreferLocalLyrics, value => new ConfigEdit { PreferLocalLyrics = value }), SettingKey.PreferLocalLyrics);
        Card("\uE8C1", "Romanize lyrics", "Show a Latin-letter reading under lyrics in other scripts.",
            Toggle(config.RomanizeLyrics, value => new ConfigEdit { RomanizeLyrics = value }), SettingKey.RomanizeLyrics);
        Card("\uE8D2", "Prefer word-by-word lyrics", null,
            Toggle(config.PreferWordSyncedLyrics, value => new ConfigEdit { PreferWordSyncedLyrics = value }), SettingKey.PreferWordSyncedLyrics);
        Card("\uE790", "Lyrics depth blur", "Softly blur inactive lines to keep focus on the active lyric.",
            Toggle(config.LyricsDepthBlur, value => new ConfigEdit { LyricsDepthBlur = value }), SettingKey.LyricsDepthBlur);
        Card("\uE790", "Lyrics blur strength", null,
            Slide(0, 100, 5, config.LyricsDepthBlurStrength, value => $"{value:0}%", value => new ConfigEdit { LyricsDepthBlurStrength = (uint)Math.Round(value) }),
            SettingKey.LyricsDepthBlurStrength);
        var latency = Session.Daemon.State is { HasOutputLatencyMs: true } state ? $" ({state.OutputLatencyMs} ms)" : "";
        var offset = Slide(-1000, 1000, 25, Math.Clamp(config.LyricsOffsetMs, -1000, 1000), value => $"{value:+0;-0;0} ms", value => new ConfigEdit { LyricsOffsetMs = (int)Math.Round(value) });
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
            _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
            if (await ApplyAsync(new ConfigEdit { LyricsOffsetAuto = wanted }))
            {
                Follow(wanted);
                return;
            }
            reverting = true;
            auto.IsOn = !wanted;
            reverting = false;
        };
        Card("\uE916", "Match the audio device's delay", WireText.T("Shift lyrics by the output delay measured by Kopuz.") + latency, auto, SettingKey.LyricsOffsetAuto);
        Card("\uE916", "Lyrics offset", "Positive shows lines later.", offset, SettingKey.LyricsOffsetMs);
    }

    private async Task AddLibraryMoreAsync(Config config, CancellationToken token)
    {
        var interval = config.HasSyncIntervalMinutes ? config.SyncIntervalMinutes : 0u;
        List<Choice<uint>> intervals =
            [new("Only when I ask", 0u), new("15 minutes", 15u), new("30 minutes", 30u), new("Hour", 60u), new("6 hours", 360u), new("Day", 1440u)];
        if (intervals.All(choice => choice.Value != interval))
            intervals.Add(new(interval % 60 == 0 ? Format.Count(interval / 60, "hour") : Format.Count(interval, "minute"), interval));
        Card("\uE895", "Sync every", "How often Kopuz refreshes remote sources in the background.",
            Picker(interval, intervals.OrderBy(choice => choice.Value), value => new ConfigEdit { SyncIntervalMinutes = value }), SettingKey.SyncIntervalMinutes);

        Header("Offline");
        Card("\uE896", "Download quality", null, Picker(config.OfflineQuality == OfflineQuality.Unspecified ? OfflineQuality.Original : config.OfflineQuality,
            [new("128 kbps", OfflineQuality.Kbps128), new("160 kbps", OfflineQuality.Kbps160), new("192 kbps", OfflineQuality.Kbps192),
             new("256 kbps", OfflineQuality.Kbps256), new("320 kbps", OfflineQuality.Kbps320), new("Original", OfflineQuality.Original)],
            value => new ConfigEdit { OfflineQuality = value }), SettingKey.OfflineQuality);
        Card("\uE896", "Keep streamed songs for offline listening", "Kopuz caches what you stream and clears the oldest when space runs low.",
            Toggle(!config.HasOfflineCacheEnabled || config.OfflineCacheEnabled, value => new ConfigEdit { OfflineCacheEnabled = value }), SettingKey.OfflineCacheEnabled);
        try
        {
            var cache = await Session.Daemon.Api.GetOfflineCacheStatusAsync(new GetOfflineCacheStatusRequest(), cancellationToken: token);
            token.ThrowIfCancellationRequested();
            const double gb = 1024d * 1024 * 1024;
            Card("\uEDA2", "Cache size", null, Slide(1, 100, 1, Math.Max(1, cache.MaxBytes / gb), value => $"{value:0} GB",
                value => new ConfigEdit { OfflineCacheMaxBytes = (ulong)(value * gb) }), SettingKey.OfflineCacheMaxBytes);
            var clear = new Button { Content = WireText.T("Clear cache"), IsEnabled = cache.Tracks > 0 };
            clear.Click += async (_, _) =>
            {
                if (!await Dialogs.ConfirmDestructiveAsync("Clear the offline cache?", "Songs you streamed will need the network again. Downloads are kept.", "Clear")) return;
                if (await Session.Try(cancel => Session.Daemon.Api.ClearOfflineCacheAsync(new ClearOfflineCacheRequest(), cancellationToken: cancel).ResponseAsync)) Reload();
            };
            Card("\uE74D", "Cached songs", $"{Format.Count(cache.Tracks, "song")} · {cache.UsedBytes / 1024d / 1024:0} MB used", clear);
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
        }

        Header("Radio directories");
        foreach (var registry in config.RadioRegistries)
        {
            var toggle = new ToggleSwitch { IsOn = registry.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
            var revertingRegistry = false;
            toggle.Toggled += async (_, _) =>
            {
                if (revertingRegistry) return;
                var wanted = toggle.IsOn;
                if (wanted)
                {
                    try
                    {
                        await Session.Daemon.Api.ValidateRadioRegistryAsync(new ValidateRadioRegistryRequest { Url = registry.Url }, cancellationToken: Session.Lifetime);
                    }
                    catch (RpcException error)
                    {
                        Session.Notify($"Couldn't turn this directory on: {Session.DescribeError(error)}", InfoBarSeverity.Error);
                        revertingRegistry = true;
                        toggle.IsOn = false;
                        revertingRegistry = false;
                        return;
                    }
                }
                _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
                if (!await ApplyAsync(new ConfigEdit { RadioRegistries = new RadioRegistryOp { Put = new RegistryEntry { Url = registry.Url, Enabled = wanted, IsDefault = registry.IsDefault } } }))
                {
                    revertingRegistry = true;
                    toggle.IsOn = !wanted;
                    revertingRegistry = false;
                }
            };
            var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { toggle } };
            if (!registry.IsDefault)
            {
                var delete = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 } };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(delete, WireText.T("Remove directory"));
                delete.Click += async (_, _) =>
                {
                    if (!await Dialogs.ConfirmDestructiveAsync("Remove radio directory?", $"Remove \"{registry.Url}\" from your custom radio directories?", "Remove")) return;
                    if (await ApplyAsync(new ConfigEdit { RadioRegistries = new RadioRegistryOp { Remove = new RemoveRadioRegistry { Url = registry.Url } } })) Reload();
                };
                controls.Children.Add(delete);
            }
            Card("\uEC05", registry.IsDefault ? "Kopuz radio directory" : registry.Url, registry.IsDefault ? registry.Url : null, controls,
                SettingKey.RadioRegistries, dataTitle: !registry.IsDefault);
        }
        var add = new Button { Content = WireText.T("Add directory…") };
        add.Click += async (_, _) =>
        {
            var url = new TextBox { Header = WireText.T("Directory address"), PlaceholderText = "https://" };
            if (await Dialogs.EditAsync("Add a radio directory", new StackPanel { Spacing = 12, MinWidth = 380, Children = { url } }, async cancel =>
                {
                    var value = url.Text.Trim();
                    if (value.Length == 0) return "Enter the directory's address.";
                    if (config.RadioRegistries.Any(entry => entry.Url == value)) return "That directory is already listed.";
                    var info = await Session.Daemon.Api.ValidateRadioRegistryAsync(new ValidateRadioRegistryRequest { Url = value }, cancellationToken: cancel);
                    if (!await ApplyAsync(new ConfigEdit { RadioRegistries = new RadioRegistryOp { Put = new RegistryEntry { Url = value, Enabled = true } } }))
                        return "Kopuz couldn't save this directory.";
                    Session.Notify($"Added a directory with {Format.Count(info.Stations, "station")}", InfoBarSeverity.Success);
                    return null;
                }, "Add")) Reload();
        };
        Card("\uE710", "Another directory", "Any radio directory in Kopuz's format.", add, SettingKey.RadioRegistries);

        Header("Covers");
        Card("\uE91B", "Fetch missing covers", "Look up covers online for albums that have none.",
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
                    var form = new SchemaForm(artwork.Fields, _view?.Locks);
                    await Dialogs.EditAsync("Cover providers", form.Body, async cancel =>
                    {
                        var request = new SetArtworkSettingsRequest();
                        request.Values.AddRange(form.Answers(secret: false, changesOnly: true));
                        request.Values.AddRange(form.Answers(secret: true));
                        if (request.Values.Count > 0) await Session.Daemon.Api.SetArtworkSettingsAsync(request, cancellationToken: cancel);
                        return null;
                    });
                };
                Card("\uE8B9", "Cover providers", "Where Kopuz looks for covers, and the keys it uses.", edit);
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
            _body.Children.Add(Message("\uE71B", "No integrations", "Plugins and services that connect to Kopuz show up here."));
        }
        else
        {
            foreach (var integration in integrations.Integrations)
            {
                var name = WireText.Render(integration.Name, integration.Id);
                var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                if (integration.Fields.Count > 0)
                {
                    var configure = new Button { Content = WireText.T("Settings…") };
                    configure.Click += async (_, _) =>
                    {
                        var form = new SchemaForm(integration.Fields, _view?.Locks);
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
                    var connect = new Button { Content = WireText.T(integration.Configured ? "Connect again" : "Connect") };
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
                    var fromBrowser = new Button { Content = WireText.T(integration.Configured ? "Connect again" : "Connect from browser") };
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
                            Session.Notify(error is RpcException rpc ? Session.DescribeError(rpc) : error.Message, InfoBarSeverity.Warning);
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
                        if (!await Dialogs.ConfirmDestructiveAsync($"Disconnect {name}?", "Kopuz forgets its settings and sign-in.", "Disconnect")) return;
                        if (await Session.Try(cancel => Session.Daemon.Api.ClearIntegrationAsync(new IntegrationId { Id = integration.Id }, cancellationToken: cancel).ResponseAsync))
                            Reload();
                    };
                    controls.Children.Add(clear);
                }
                Card("\uE71B", name, integration.Configured ? "Connected" : "Not set up", controls, dataTitle: true);
            }
        }

        // Live integration controls belong right under Integrations.
        var livePanels = new StackPanel { Spacing = 8 };
        var liveHeading = new TextBlock
        {
            Text = WireText.T("Live integration controls"),
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            Margin = new Thickness(0, 20, 0, 6),
            Visibility = Visibility.Collapsed,
        };
        _body.Children.Add(liveHeading);
        _body.Children.Add(livePanels);
        await Controls.PluginPanels.PopulateIntegrationsAsync(livePanels, token, () =>
            liveHeading.Visibility = livePanels.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed);
    }

    private async Task AddPluginsAsync(CancellationToken token)
    {
        var catalog = await Session.Daemon.Api.GetPluginsAsync(new GetPluginsRequest(), cancellationToken: token);
        token.ThrowIfCancellationRequested();
        var installed = catalog.Plugins.Where(plugin => plugin.HasInstalledVersion).ToList();
        var available = catalog.Plugins.Where(plugin => !plugin.HasInstalledVersion).ToList();
        Header("Installed");
        if (installed.Count == 0) _body.Children.Add(new TextBlock { Text = WireText.T("No plugins installed."), Style = Res("Secondary") });
        foreach (var plugin in installed) PluginCard(plugin);
        Header("Available");
        if (catalog.HasMarketplaceError)
            _body.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = WireText.T("Couldn't reach the plugin marketplace"), Message = catalog.MarketplaceError });
        else if (available.Count == 0)
            _body.Children.Add(new TextBlock { Text = WireText.T("Nothing new in the marketplace."), Style = Res("Secondary") });
        foreach (var plugin in available) PluginCard(plugin);
    }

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
            plugin.System ? WireText.T("Built in") : null,
            plugin.Network.Count > 0 ? $"Reaches {Hosts(plugin.Network)}" : null);
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (!plugin.System)
        {
            if (!plugin.HasInstalledVersion || plugin.Update is not null)
            {
                var install = new Button { Content = WireText.T(plugin.HasInstalledVersion ? "Update" : "Install"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
                install.Click += async (_, _) =>
                {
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
                    if (!await Dialogs.ConfirmDestructiveAsync($"Remove {plugin.Name}?", "Its settings go with it.", "Remove")) return;
                    if (await Session.Try(cancel => Session.Daemon.Api.UninstallPluginAsync(new PluginId { Id = plugin.Id }, cancellationToken: cancel).ResponseAsync)) Reload();
                };
                controls.Children.Add(remove);
            }
        }
        Card("\uEA86", plugin.Name, Format.Join(plugin.Description, details), controls, dataTitle: true);
    }

    private void AddGeneral(Config config)
    {
        Header("General");
        var autoUpdateToggle = Toggle(config.AutoCheckUpdates, value => new ConfigEdit { AutoCheckUpdates = value });
        Card("\uE895", "Check for updates automatically", null, autoUpdateToggle, SettingKey.AutoCheckUpdates);

        var updateStatus = new TextBlock
        {
            Style = Res("CaptionTextBlockStyle"),
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        var check = new Button { Content = WireText.T("Check now") };
        check.Click += async (_, _) =>
        {
            check.IsEnabled = false;
            updateStatus.Text = WireText.T("Checking…");
            try
            {
                var status = await Session.Daemon.Api.CheckForUpdateAsync(new CheckForUpdateRequest(), cancellationToken: Session.Lifetime);
                updateStatus.Text = status.StateCase switch
                {
                    UpdateStatus.StateOneofCase.Current => WireText.T("Kopuz is up to date"),
                    UpdateStatus.StateOneofCase.Available => $"v{status.Available.Version} available",
                    UpdateStatus.StateOneofCase.Failed => $"Couldn't install v{status.Failed.Version}",
                    _ => "",
                };
                if (status.StateCase == UpdateStatus.StateOneofCase.Current)
                    Session.Notify("Kopuz is up to date", InfoBarSeverity.Success);
            }
            catch (RpcException error)
            {
                updateStatus.Text = Session.DescribeError(error);
                Session.Error(error);
            }
            finally
            {
                check.IsEnabled = true;
            }
        };
        Card("\uE777", "Software updates", "Check for a newer version of Kopuz.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Children = { updateStatus, check } });

        var startupToggle = new ToggleSwitch { IsOn = IsStartupEnabled(), OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        startupToggle.Toggled += (_, _) => SetStartupEnabled(startupToggle.IsOn);
        Card("\uE7E8", "Launch at Windows sign-in", "Start Kopuz automatically when you sign in to Windows.", startupToggle);

        Card("\uE7C3", "Keep running in the notification area", "Closing the window keeps Kopuz running in the tray.",
            Toggle(config.MinimizeToTray, value => new ConfigEdit { MinimizeToTray = value }), SettingKey.MinimizeToTray);
        var songToasts = new ToggleSwitch { IsOn = SongToasts.Enabled, OnContent = WireText.T("On"), OffContent = WireText.T("Off"), MinWidth = 0 };
        songToasts.Toggled += (_, _) => SongToasts.Enabled = songToasts.IsOn;
        Card("\uE7E7", "Notify me when the song changes", "Shows a Windows notification with the cover while Kopuz is in the background.", songToasts);

        var shortcuts = new Button { Content = WireText.T("Edit") };
        shortcuts.Click += (_, _) => _ = Controls.ShortcutSheet.ShowAsync();
        Card("\uE765", "Keyboard shortcuts", "See every shortcut and change the keys. Ctrl+/ opens this anywhere.", shortcuts);

        var setupAgain = new Button { Content = WireText.T("Run setup") };
        setupAgain.Click += (_, _) => Session.Window.ShowFirstRun(revisit: true);
        Card("\uE7BE", "Run setup again", "Walk through language, music, look, playback, services and privacy again.", setupAgain);

        Header("Network & server");
        var hubUrlBox = new TextBox { Width = 240, Text = config.HasHubUrl ? config.HubUrl : "", PlaceholderText = "https://hub.kopuz.moe" };
        var saveHubUrl = new Button { Content = WireText.T("Save") };
        saveHubUrl.Click += (_, _) => Apply(new ConfigEdit { HubUrl = hubUrlBox.Text.Trim() });
        Card("\uE774", "Hub server address", "Leave blank to use the default Kopuz Hub.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { hubUrlBox, saveHubUrl } }, SettingKey.HubUrl);

        var listenBox = new TextBox { Width = 220, Text = config.ListenAddress, PlaceholderText = "127.0.0.1:0" };
        var saveListen = new Button { Content = WireText.T("Save") };
        saveListen.Click += (_, _) => Apply(new ConfigEdit { ListenAddress = listenBox.Text.Trim() });
        Card("\uE968", "Daemon listen address", "Optional TCP address for remote clients; restart kopuzd after changing.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { listenBox, saveListen } }, SettingKey.ListenAddress);

        var checkUrls = new TextBox
        {
            Width = 260,
            Text = config.ConnectivityCheckUrls is { } list ? string.Join(", ", list.Values) : "",
            PlaceholderText = "https://...",
        };
        var saveCheckUrls = new Button { Content = WireText.T("Save") };
        saveCheckUrls.Click += (_, _) =>
        {
            var urls = new StringList();
            urls.Values.AddRange(checkUrls.Text.Split([',', '\n'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries));
            Apply(new ConfigEdit { ConnectivityCheckUrls = urls });
        };
        Card("\uE701", "Connectivity check URLs", "Comma-separated addresses kopuzd checks to detect online status.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { checkUrls, saveCheckUrls } }, SettingKey.ConnectivityCheckUrls);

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
            _ignoreConfigUntilTick = Environment.TickCount64 + 1200;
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
        Card("\uEBE8", WireText.Key("log_collection"), WireText.Key("log_collection_description"),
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
        Card("\uE774", WireText.Key("log_collection_url"), WireText.Key("log_collection_url_description"),
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { logUrlBox, saveLogUrl } },
            SettingKey.LogCollectionUrl);
        Card("\uEBE8", "Detailed logs", "Record more to the log files. Slower; turn it off when you're done.",
            Toggle(config.TracingEnabled, value => new ConfigEdit { TracingEnabled = value }), SettingKey.TracingEnabled);
        var logs = new Button { Content = WireText.T("Open folder") };
        logs.Click += async (_, _) =>
        {
            try
            {
                var folder = App.LogsPath;
                Directory.CreateDirectory(folder);
                await Windows.System.Launcher.LaunchFolderPathAsync(folder);
            }
            catch (Exception error)
            {
                Session.Notify(error.Message, InfoBarSeverity.Warning);
            }
        };
        var exportLogs = new Button { Content = WireText.T("Export zip…") };
        exportLogs.Click += async (_, _) => await ExportLogsAsync();
        Card("\uE838", "Log files", "Attach these when reporting a problem.",
            new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { logs, exportLogs } });
    }

    private static bool IsStartupEnabled()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(StartupRunKey, writable: false);
            return key?.GetValue(StartupValueName) is string value && value.Length > 0;
        }
        catch
        {
            return false;
        }
    }

    private static void SetStartupEnabled(bool enabled)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(StartupRunKey, writable: true)
                ?? Registry.CurrentUser.CreateSubKey(StartupRunKey);
            if (key is null) return;
            if (enabled)
            {
                var exe = Environment.ProcessPath;
                if (!string.IsNullOrEmpty(exe)) key.SetValue(StartupValueName, $"\"{exe}\"");
            }
            else
            {
                key.DeleteValue(StartupValueName, throwOnMissingValue: false);
            }
        }
        catch (Exception error)
        {
            Session.Notify(error.Message, InfoBarSeverity.Warning);
        }
    }

    private static async Task ExportLogsAsync()
    {
        try
        {
            var picker = new Windows.Storage.Pickers.FileSavePicker
            {
                SuggestedStartLocation = Windows.Storage.Pickers.PickerLocationId.Desktop,
                SuggestedFileName = $"kopuz-logs-{DateTime.Now:yyyyMMdd-HHmmss}",
            };
            picker.FileTypeChoices.Add("ZIP archive", [".zip"]);
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(Session.Window));
            var target = await picker.PickSaveFileAsync();
            if (target is null) return;
            var logsDir = App.LogsPath;
            Directory.CreateDirectory(logsDir);
            if (File.Exists(target.Path)) File.Delete(target.Path);
            using (var zip = ZipFile.Open(target.Path, ZipArchiveMode.Create))
            {
                foreach (var file in Directory.EnumerateFiles(logsDir, "*", SearchOption.TopDirectoryOnly))
                {
                    try
                    {
                        using var fs = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
                        var entry = zip.CreateEntry(Path.GetFileName(file));
                        using var es = entry.Open();
                        fs.CopyTo(es);
                    }
                    catch (IOException)
                    {
                    }
                }
            }
            Session.Notify("Exported log files.", InfoBarSeverity.Success);
        }
        catch (Exception error)
        {
            Session.Notify(error.Message, InfoBarSeverity.Error);
        }
    }

    private static async Task<List<Choice<string>>> OutputDevicesAsync(CancellationToken token)
    {
        var devices = new List<Choice<string>> { new(WireText.T("Windows default"), "") };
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
