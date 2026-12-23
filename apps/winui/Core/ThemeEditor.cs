using System.Text.Json;
using System.Text.RegularExpressions;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Kopuz;

/// <summary>
/// The Kopuz theme editor: a name, the 13 palette tokens as hex colors with a pinned live preview,
/// WCAG contrast warning, preset switcher, and JSON import/export.
/// </summary>
internal static partial class ThemeEditor
{
    private const int MaxNameLength = 64;

    private static readonly (string Key, string Label)[] Tokens =
    [
        ("bg", "Background"), ("raised", "Raised surface"), ("surface", "Surface"), ("text", "Text"), ("text-muted", "Muted text"),
        ("accent", "Accent"), ("accent-soft", "Soft accent"), ("accent-alt", "Alternate accent"), ("accent-deep", "Deep accent"),
        ("highlight", "Highlight"), ("highlight-dark", "Dark highlight"), ("progress", "Progress"), ("danger", "Danger"),
    ];

    private static readonly Dictionary<string, string> Defaults = new()
    {
        ["bg"] = "#0f0f17", ["raised"] = "#1a1a2a", ["surface"] = "#282838", ["text"] = "#e2e2f0", ["text-muted"] = "#7878a0",
        ["accent"] = "#5f8aff", ["accent-soft"] = "#8faeff", ["accent-alt"] = "#3a5fd9", ["accent-deep"] = "#0a0a1a",
        ["highlight"] = "#c77dff", ["highlight-dark"] = "#9d4edd", ["progress"] = "#5f8aff", ["danger"] = "#ff6b6b",
    };

    [GeneratedRegex("^#?([0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$")]
    private static partial Regex Hex();

    /// <summary>"#abc", "#aabbcc", or "#aabbccdd" to "#rrggbb"; null when it is not a valid hex color.</summary>
    public static string? Normalize(string text)
    {
        var match = Hex().Match(text.Trim());
        if (!match.Success) return null;
        var digits = match.Groups[1].Value.ToLowerInvariant();
        if (digits.Length == 3) digits = string.Concat(digits.Select(digit => $"{digit}{digit}"));
        if (digits.Length == 8) digits = digits[..6];
        return $"#{digits}";
    }

    private static string Slug(string name)
    {
        var slug = Regex.Replace(name.Trim().ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-');
        return slug.Length == 0 ? "theme" : slug;
    }

    private static Dictionary<string, string> FromPalette(Palette p) => new()
    {
        ["bg"] = p.Bg, ["raised"] = p.Raised, ["surface"] = p.Surface, ["text"] = p.Text, ["text-muted"] = p.TextMuted,
        ["accent"] = p.Accent, ["accent-soft"] = p.AccentSoft, ["accent-alt"] = p.AccentAlt, ["accent-deep"] = p.AccentDeep,
        ["highlight"] = p.Highlight, ["highlight-dark"] = p.HighlightDark, ["progress"] = p.Progress, ["danger"] = p.Danger,
    };

    /// <summary>Edits <paramref name="id"/> (or starts from <paramref name="start"/> as a new theme); returns the saved id.</summary>
    public static async Task<string?> EditAsync(string? id, CustomTheme? existing, Palette? start)
    {
        var baseline = new Dictionary<string, string>(Defaults);
        if (existing is not null)
        {
            foreach (var (key, value) in existing.Vars)
                if (Normalize(value) is { } color) baseline[key] = color;
        }
        else if (start is not null)
        {
            foreach (var (k, v) in FromPalette(start)) baseline[k] = v;
        }
        var values = new Dictionary<string, string>(baseline);

        var name = new TextBox
        {
            Header = "Name",
            MaxLength = MaxNameLength,
            Text = existing?.Name ?? (start is null ? "My theme" : $"{Palette.Label(start.Name)} copy"),
        };

        var preview = new Border { CornerRadius = new CornerRadius(8), Padding = new Thickness(16), BorderThickness = new Thickness(1) };
        var previewTitle = new TextBlock { Text = "Now playing", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] };
        var previewMuted = new TextBlock { Text = "Artist · 2:41 / 4:05", Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] };
        var previewTrack = new Border { Height = 4, CornerRadius = new CornerRadius(2) };
        var previewFill = new Border { Height = 4, Width = 140, CornerRadius = new CornerRadius(2), HorizontalAlignment = HorizontalAlignment.Left };
        var chips = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        var chips2 = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        Border Chip(string text) => new()
        {
            CornerRadius = new CornerRadius(4),
            Padding = new Thickness(8, 2, 8, 2),
            Child = new TextBlock { Text = text, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] },
        };
        var accentChip = Chip("Accent");
        var softChip = Chip("Soft");
        var altChip = Chip("Alt");
        var highlightChip = Chip("Highlight");
        var dangerChip = Chip("Danger");
        chips.Children.Add(accentChip);
        chips.Children.Add(softChip);
        chips.Children.Add(altChip);
        chips2.Children.Add(highlightChip);
        chips2.Children.Add(dangerChip);
        var contrastWarning = new InfoBar
        {
            Severity = InfoBarSeverity.Warning,
            IsClosable = false,
            IsOpen = false,
            Message = WireText.T("Low contrast between text and background may be hard to read."),
        };
        preview.Child = new StackPanel { Spacing = 8, Children = { previewTitle, previewMuted, new Grid { Children = { previewTrack, previewFill } }, chips, chips2 } };

        SolidColorBrush Brush(string key) => new(Palette.Parse(values[key]));
        static SolidColorBrush InkOn(Windows.UI.Color bg) =>
            global::Kopuz.Theme.Contrast(bg, Microsoft.UI.Colors.Black) >= global::Kopuz.Theme.Contrast(bg, Microsoft.UI.Colors.White)
                ? new SolidColorBrush(Microsoft.UI.Colors.Black)
                : new SolidColorBrush(Microsoft.UI.Colors.White);

        void Paint()
        {
            var bgColor = Palette.Parse(values["bg"]);
            var raisedColor = Palette.Parse(values["raised"]);
            var textColor = Palette.Parse(values["text"]);
            var mutedColor = Palette.Parse(values["text-muted"]);
            preview.Background = new SolidColorBrush(bgColor);
            preview.BorderBrush = Brush("surface");
            previewTitle.Foreground = new SolidColorBrush(textColor);
            previewMuted.Foreground = new SolidColorBrush(mutedColor);
            previewTrack.Background = new SolidColorBrush(raisedColor);
            previewFill.Background = Brush("progress");
            accentChip.Background = Brush("accent");
            ((TextBlock)accentChip.Child).Foreground = InkOn(Palette.Parse(values["accent"]));
            softChip.Background = Brush("accent-deep");
            ((TextBlock)softChip.Child).Foreground = Brush("accent-soft");
            altChip.Background = Brush("accent-alt");
            ((TextBlock)altChip.Child).Foreground = InkOn(Palette.Parse(values["accent-alt"]));
            highlightChip.Background = Brush("highlight-dark");
            ((TextBlock)highlightChip.Child).Foreground = Brush("highlight");
            dangerChip.Background = Brush("danger");
            ((TextBlock)dangerChip.Child).Foreground = InkOn(Palette.Parse(values["danger"]));

            var minContrast = Math.Min(
                global::Kopuz.Theme.Contrast(textColor, bgColor),
                Math.Min(global::Kopuz.Theme.Contrast(textColor, raisedColor), global::Kopuz.Theme.Contrast(mutedColor, bgColor)));
            contrastWarning.IsOpen = minContrast < 4.5;
        }

        var tokenControllers = new Dictionary<string, Action<string>>();
        var rows = new Grid { ColumnSpacing = 10, RowSpacing = 6 };
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(116) });
        foreach (var (key, label) in Tokens)
        {
            var row = rows.RowDefinitions.Count;
            rows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var swatch = new Border
            {
                Width = 24, Height = 24, CornerRadius = new CornerRadius(12), Background = Brush(key), BorderThickness = new Thickness(1),
                BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), VerticalAlignment = VerticalAlignment.Center,
            };
            var text = new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center };
            var box = new TextBox { Text = values[key], FontFamily = new FontFamily("Consolas"), MaxLength = 9 };
            AutomationProperties.SetName(box, label);
            var picker = new ColorPicker { Color = Palette.Parse(values[key]), IsAlphaEnabled = false, IsMoreButtonVisible = true, IsColorChannelTextInputVisible = true };
            var pick = new Button
            {
                Content = swatch, Padding = new Thickness(4), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                Flyout = new Flyout { Content = picker },
            };
            void UpdatePickLabels(string hex)
            {
                var tip = $"{WireText.T(label)} ({hex})";
                AutomationProperties.SetName(pick, tip);
                ToolTipService.SetToolTip(pick, tip);
            }
            UpdatePickLabels(values[key]);
            var syncing = false;
            void Set(string color, bool updateBox, bool updatePicker)
            {
                values[key] = color;
                swatch.Background = Brush(key);
                UpdatePickLabels(color);
                syncing = true;
                if (updateBox) box.Text = color;
                if (updatePicker) picker.Color = Palette.Parse(color);
                syncing = false;
                Paint();
            }
            tokenControllers[key] = color => Set(color, updateBox: true, updatePicker: true);
            picker.ColorChanged += (_, args) =>
            {
                if (syncing) return;
                var color = $"#{args.NewColor.R:x2}{args.NewColor.G:x2}{args.NewColor.B:x2}";
                Set(color, updateBox: true, updatePicker: false);
            };
            box.TextChanged += (_, _) =>
            {
                if (syncing) return;
                // Only auto-apply full 6-digit hex mid-typing so typing "#112" en route to "#112233" does not jump.
                var trimmed = box.Text.Trim().TrimStart('#');
                if (trimmed.Length == 6 && Normalize(box.Text) is { } color)
                    Set(color, updateBox: false, updatePicker: true);
            };
            box.LostFocus += (_, _) =>
            {
                if (Normalize(box.Text) is { } color) Set(color, updateBox: true, updatePicker: true);
                else box.Text = values[key];
            };
            box.KeyDown += (_, args) =>
            {
                if (args.Key != Windows.System.VirtualKey.Enter) return;
                if (Normalize(box.Text) is { } color && !string.Equals(color, values[key], StringComparison.OrdinalIgnoreCase))
                {
                    Set(color, updateBox: true, updatePicker: true);
                    args.Handled = true;
                }
            };
            Grid.SetRow(pick, row);
            Grid.SetRow(text, row);
            Grid.SetColumn(text, 1);
            Grid.SetRow(box, row);
            Grid.SetColumn(box, 2);
            rows.Children.Add(pick);
            rows.Children.Add(text);
            rows.Children.Add(box);
        }
        Paint();

        // Preset switcher + Reset + Import/Export toolbar
        var presetPicker = new ComboBox { PlaceholderText = WireText.T("Load preset…"), MinWidth = 160 };
        foreach (var p in Palette.BuiltIn) presetPicker.Items.Add(new Choice<Palette>(Palette.Label(p.Name), p));
        presetPicker.SelectionChanged += (_, _) =>
        {
            if (presetPicker.SelectedItem is not Choice<Palette> chosen) return;
            foreach (var (k, v) in FromPalette(chosen.Value))
                if (tokenControllers.TryGetValue(k, out var set)) set(v);
        };
        var resetBtn = new Button { Content = WireText.T("Reset") };
        resetBtn.Click += (_, _) =>
        {
            foreach (var (k, v) in baseline)
                if (tokenControllers.TryGetValue(k, out var set)) set(v);
        };
        var importBtn = new Button { Content = WireText.T("Import…") };
        importBtn.Click += async (_, _) =>
        {
            var file = await Dialogs.PickSingleFileAsync(PickerLocationId.DocumentsLibrary, ".json");
            if (file is null) return;
            try
            {
                using var doc = JsonDocument.Parse(await File.ReadAllTextAsync(file.Path));
                var root = doc.RootElement;
                if (root.ValueKind != JsonValueKind.Object)
                {
                    Session.Notify("Couldn't read that theme file.", InfoBarSeverity.Error);
                    return;
                }
                if (root.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String && n.GetString() is { Length: > 0 } importedName)
                    name.Text = importedName.Length > MaxNameLength ? importedName[..MaxNameLength] : importedName;
                var varsObj = root.TryGetProperty("vars", out var v) ? v : root;
                if (varsObj.ValueKind != JsonValueKind.Object)
                {
                    Session.Notify("Couldn't read that theme file.", InfoBarSeverity.Error);
                    return;
                }
                foreach (var (k, _) in Tokens)
                    if (varsObj.TryGetProperty(k, out var raw) && raw.ValueKind == JsonValueKind.String
                        && Normalize(raw.GetString() ?? "") is { } hex && tokenControllers.TryGetValue(k, out var set))
                        set(hex);
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
            {
                Session.Notify("Couldn't read that theme file.", InfoBarSeverity.Error);
            }
        };
        var exportBtn = new Button { Content = WireText.T("Export…") };
        exportBtn.Click += async (_, _) =>
        {
            try
            {
                var picker = new FileSavePicker
                {
                    SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
                    SuggestedFileName = $"{Slug(name.Text)}.kopuz-theme",
                };
                picker.FileTypeChoices.Add("Kopuz theme JSON", [".json"]);
                InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(Session.Window));
                var file = await picker.PickSaveFileAsync();
                if (file is null) return;
                var json = JsonSerializer.Serialize(new { name = name.Text.Trim(), vars = values }, new JsonSerializerOptions { WriteIndented = true });
                await File.WriteAllTextAsync(file.Path, json);
                Session.Notify("Theme exported.");
            }
            catch (Exception error) when (error is System.Runtime.InteropServices.COMException or IOException or UnauthorizedAccessException)
            {
                Session.Notify("Couldn't export the theme.", InfoBarSeverity.Error);
            }
        };
        var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { presetPicker, resetBtn, importBtn, exportBtn } };

        var tokenScroll = new ScrollViewer
        {
            Content = rows,
            MaxHeight = 320,
            HorizontalScrollMode = ScrollMode.Disabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Padding = new Thickness(0, 0, 12, 0),
        };
        var columns = new Grid { ColumnSpacing = 20 };
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(240) });
        var previewHeading = new TextBlock { Text = "Preview", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] };
        AutomationProperties.SetHeadingLevel(previewHeading, AutomationHeadingLevel.Level3);
        var side = new StackPanel { Spacing = 8, Children = { previewHeading, preview, contrastWarning } };
        Grid.SetColumn(side, 1);
        columns.Children.Add(tokenScroll);
        columns.Children.Add(side);
        var body = new StackPanel { Spacing = 12, Children = { name, tools, columns } };

        string? saved = null;
        await Dialogs.EditAsync(existing is null ? "New theme" : "Edit theme", body, async token =>
        {
            var label = name.Text.Trim();
            if (label.Length == 0) return "Give the theme a name.";
            if (label.Length > MaxNameLength) return "Theme name is too long.";
            var key = id;
            if (key is null)
            {
                var slug = $"custom-{Slug(label)}";
                key = slug;
                var taken = Session.Config?.CustomThemes;
                for (var n = 2; taken is not null && taken.ContainsKey(key); n++) key = $"{slug}-{n}";
            }
            var theme = new CustomTheme { Name = label };
            foreach (var (part, value) in values) theme.Vars[part] = value;
            var edits = new[]
            {
                new ConfigEdit { CustomThemes = new CustomThemeOp { Put = new PutCustomTheme { Name = key, Theme = theme } } },
                new ConfigEdit { Theme = key },
            };
            var request = new EditConfigRequest();
            request.Edits.AddRange(edits);
            var report = await Session.Daemon.Api.EditConfigAsync(request, cancellationToken: token);
            if (report.View is not null) Session.ApplyConfigView(report.View);
            // Retain the newly created key if Put succeeded even when activation (Theme) was locked, preventing duplicates on retry.
            if (report.Outcomes.Count > 0 && report.Outcomes[0].OutcomeCase == EditOutcome.OutcomeOneofCase.Applied)
                id = key;
            for (var i = 0; i < report.Outcomes.Count; i++)
            {
                var outcome = report.Outcomes[i];
                if (outcome.OutcomeCase == EditOutcome.OutcomeOneofCase.Applied) continue;
                if (outcome.OutcomeCase == EditOutcome.OutcomeOneofCase.Locked)
                {
                    var lockedKey = i < edits.Length ? Session.KeyOf(edits[i]) : SettingKey.CustomThemes;
                    return Session.DescribeLock(report.View?.Locks.FirstOrDefault(l => l.Key == lockedKey));
                }
                return outcome.Invalid?.Reason ?? "Couldn't save this theme.";
            }
            saved = key;
            return null;
        }, configure: dialog => dialog.Resources["ContentDialogMaxWidth"] = 760d);
        return saved;
    }

    public static async Task DeleteAsync(string id, CustomTheme theme)
    {
        var label = theme.Name.Length > 0 ? theme.Name : id;
        if (!await Dialogs.ConfirmDestructiveAsync(WireText.F("Delete “{ $name }”?", label), "The Kopuz app on this PC loses it too.", "Delete")) return;
        var request = new EditConfigRequest { Edits = { new ConfigEdit { CustomThemes = new CustomThemeOp { Delete = new DeleteCustomTheme { Name = id } } } } };
        if (Session.Config?.Theme == id) request.Edits.Add(new ConfigEdit { Theme = "default" });
        try
        {
            var report = await Session.Daemon.Api.EditConfigAsync(request, cancellationToken: Session.Lifetime);
            if (report.View is not null) Session.ApplyConfigView(report.View);
            for (var i = 0; i < report.Outcomes.Count; i++)
            {
                var outcome = report.Outcomes[i];
                if (outcome.OutcomeCase == EditOutcome.OutcomeOneofCase.Applied) continue;
                var lockedKey = i < request.Edits.Count ? Session.KeyOf(request.Edits[i]) : SettingKey.CustomThemes;
                Session.Notify(outcome.OutcomeCase == EditOutcome.OutcomeOneofCase.Locked
                    ? Session.DescribeLock(report.View?.Locks.FirstOrDefault(l => l.Key == lockedKey))
                    : outcome.Invalid?.Reason ?? "Couldn't delete this theme.", InfoBarSeverity.Warning);
                break;
            }
        }
        catch (Grpc.Core.RpcException error)
        {
            Session.Error(error);
        }
    }
}
