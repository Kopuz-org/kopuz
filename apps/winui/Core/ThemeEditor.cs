using System.Text.RegularExpressions;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Kopuz;

/// <summary>
/// The Kopuz theme editor: a name, the 13 palette tokens as hex colours with a live preview, saved to the shared
/// custom themes the GPUI app reads too.
/// </summary>
internal static partial class ThemeEditor
{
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

    [GeneratedRegex("^#?([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$")]
    private static partial Regex Hex();

    /// <summary>"#abc" or "abc" to "#aabbcc"; null when it is not a colour.</summary>
    public static string? Normalize(string text)
    {
        var match = Hex().Match(text.Trim());
        if (!match.Success) return null;
        var digits = match.Groups[1].Value.ToLowerInvariant();
        if (digits.Length == 3) digits = string.Concat(digits.Select(digit => $"{digit}{digit}"));
        return $"#{digits}";
    }

    private static string Slug(string name)
    {
        var slug = Regex.Replace(name.Trim().ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-');
        return slug.Length == 0 ? "theme" : slug;
    }

    /// <summary>Edits <paramref name="id"/> (or starts from <paramref name="start"/> as a new theme); returns the saved id.</summary>
    public static async Task<string?> EditAsync(string? id, CustomTheme? existing, Palette? start)
    {
        var values = new Dictionary<string, string>(Defaults);
        if (existing is not null)
        {
            foreach (var (key, value) in existing.Vars)
                if (Normalize(value) is { } color) values[key] = color;
        }
        else if (start is not null)
        {
            values["bg"] = start.Bg; values["raised"] = start.Raised; values["surface"] = start.Surface; values["text"] = start.Text;
            values["text-muted"] = start.TextMuted; values["accent"] = start.Accent; values["accent-soft"] = start.AccentSoft;
            values["accent-alt"] = start.AccentAlt; values["accent-deep"] = start.AccentDeep; values["highlight"] = start.Highlight;
            values["highlight-dark"] = start.HighlightDark; values["progress"] = start.Progress; values["danger"] = start.Danger;
        }

        var name = new TextBox { Header = "Name", Text = existing?.Name ?? (start is null ? "My theme" : $"{Palette.Label(start.Name)} copy") };
        var preview = new Border { CornerRadius = new CornerRadius(8), Padding = new Thickness(16), BorderThickness = new Thickness(1) };
        var previewTitle = new TextBlock { Text = "Now playing", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, FontSize = 16 };
        var previewMuted = new TextBlock { Text = "Artist · 2:41 / 4:05", FontSize = 12 };
        var previewTrack = new Border { Height = 4, CornerRadius = new CornerRadius(2) };
        var previewFill = new Border { Height = 4, Width = 140, CornerRadius = new CornerRadius(2), HorizontalAlignment = HorizontalAlignment.Left };
        var chips = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        Border Chip(string text) => new() { CornerRadius = new CornerRadius(10), Padding = new Thickness(10, 2, 10, 3), Child = new TextBlock { Text = text, FontSize = 12 } };
        var accentChip = Chip("Accent");
        var highlightChip = Chip("Highlight");
        var dangerChip = Chip("Danger");
        chips.Children.Add(accentChip);
        chips.Children.Add(highlightChip);
        chips.Children.Add(dangerChip);
        preview.Child = new StackPanel { Spacing = 8, Children = { previewTitle, previewMuted, new Grid { Children = { previewTrack, previewFill } }, chips } };

        SolidColorBrush Brush(string key) => new(Palette.Parse(values[key]));
        void Paint()
        {
            preview.Background = Brush("bg");
            preview.BorderBrush = Brush("surface");
            previewTitle.Foreground = Brush("text");
            previewMuted.Foreground = Brush("text-muted");
            previewTrack.Background = Brush("raised");
            previewFill.Background = Brush("progress");
            accentChip.Background = Brush("accent");
            highlightChip.Background = Brush("highlight");
            dangerChip.Background = Brush("danger");
            foreach (var chip in new[] { accentChip, highlightChip, dangerChip })
                ((TextBlock)chip.Child).Foreground = Palette.Luminance(((SolidColorBrush)chip.Background).Color) > .55 ? new SolidColorBrush(Microsoft.UI.Colors.Black) : new SolidColorBrush(Microsoft.UI.Colors.White);
        }

        var rows = new Grid { ColumnSpacing = 10, RowSpacing = 6 };
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(120) });
        foreach (var (key, label) in Tokens)
        {
            var row = rows.RowDefinitions.Count;
            rows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var swatch = new Border { Width = 24, Height = 24, CornerRadius = new CornerRadius(12), Background = Brush(key), BorderThickness = new Thickness(1),
                BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"], VerticalAlignment = VerticalAlignment.Center };
            var text = new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center };
            var box = new TextBox { Text = values[key], FontFamily = new FontFamily("Consolas") };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, label);
            var picker = new ColorPicker { Color = Palette.Parse(values[key]), IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorChannelTextInputVisible = false };
            var pick = new Button { Content = swatch, Padding = new Thickness(2), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                Flyout = new Flyout { Content = picker } };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(pick, $"Pick {label}");
            var syncing = false;
            void Set(string color)
            {
                values[key] = color;
                swatch.Background = Brush(key);
                Paint();
            }
            picker.ColorChanged += (_, args) =>
            {
                if (syncing) return;
                var color = $"#{args.NewColor.R:x2}{args.NewColor.G:x2}{args.NewColor.B:x2}";
                syncing = true;
                box.Text = color;
                syncing = false;
                Set(color);
            };
            box.TextChanged += (_, _) =>
            {
                if (syncing || Normalize(box.Text) is not { } color) return;
                syncing = true;
                picker.Color = Palette.Parse(color);
                syncing = false;
                Set(color);
            };
            box.LostFocus += (_, _) => box.Text = Normalize(box.Text) ?? values[key];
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

        var columns = new Grid { ColumnSpacing = 24 };
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(240) });
        var side = new StackPanel { Spacing = 8, Children = { new TextBlock { Text = "Preview", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] }, preview } };
        Grid.SetColumn(side, 1);
        columns.Children.Add(rows);
        columns.Children.Add(side);
        var body = new StackPanel { Spacing = 16, Children = { name, columns } };

        string? saved = null;
        await Dialogs.EditAsync(existing is null ? "New theme" : "Edit theme", body, async token =>
        {
            var label = name.Text.Trim();
            if (label.Length == 0) return "Give the theme a name.";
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
            await Session.Daemon.Api.EditConfigAsync(new EditConfigRequest
            {
                Edits =
                {
                    new ConfigEdit { CustomThemes = new CustomThemeOp { Put = new PutCustomTheme { Name = key, Theme = theme } } },
                    new ConfigEdit { Theme = key },
                },
            }, cancellationToken: token);
            saved = key;
            return null;
        });
        if (saved is not null) await Session.RefreshConfigAsync();
        return saved;
    }

    public static async Task DeleteAsync(string id, CustomTheme theme)
    {
        if (!await Dialogs.ConfirmAsync($"Delete “{(theme.Name.Length > 0 ? theme.Name : id)}”?", "The Kopuz app on this PC loses it too.", "Delete")) return;
        var request = new EditConfigRequest { Edits = { new ConfigEdit { CustomThemes = new CustomThemeOp { Delete = new DeleteCustomTheme { Name = id } } } } };
        if (Session.Config?.Theme == id) request.Edits.Add(new ConfigEdit { Theme = "default" });
        if (await Session.Try(token => Session.Daemon.Api.EditConfigAsync(request, cancellationToken: token).ResponseAsync)) await Session.RefreshConfigAsync();
    }
}
