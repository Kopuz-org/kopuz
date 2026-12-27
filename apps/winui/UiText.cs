using System.Text.RegularExpressions;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Kopuz;

internal static partial class WireText
{
    /// <summary>GPUI's English wording back to every key that uses it, so text worded the same here takes GPUI's translation.</summary>
    private static readonly Lazy<Dictionary<string, List<string>>> ReverseEnglish = new(BuildReverseEnglish);

    private static Dictionary<string, List<string>> BuildReverseEnglish()
    {
        var reverse = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
        foreach (var (key, value) in English.Value)
        {
            if (!reverse.TryGetValue(Normal(value), out var keys)) reverse[Normal(value)] = keys = [];
            keys.Add(key);
        }
        return reverse;
    }

    private static string? Shared(string english)
    {
        if (!ReverseEnglish.Value.TryGetValue(Normal(english), out var keys)) return null;
        string? fallback = null;
        string? otherCase = null;
        foreach (var key in keys)
        {
            if (!Current().TryGetValue(key, out var local) || local.Length == 0) continue;
            var source = English.Value.GetValueOrDefault(key) ?? "";
            if (local.Equals(source, StringComparison.Ordinal)) continue;
            if (Normal(source).Equals(Normal(english), StringComparison.Ordinal) && SameCase(local, english)) return local;
            if (SameCase(local, english)) fallback ??= local;
            otherCase ??= local;
        }
        return fallback ?? otherCase;
    }

    /// <summary>Single-variable Fluent substitution.</summary>
    public static string F(string template, string value)
    {
        var start = template.IndexOf("{ $", StringComparison.Ordinal);
        if (start < 0) return T(template);
        var end = template.IndexOf('}', start);
        if (end < 0) return T(template);
        var variable = template[start..(end + 1)];
        var local = T(template);
        return (local.Contains(variable, StringComparison.Ordinal) ? local : template).Replace(variable, value);
    }

    /// <summary>Multi-variable Fluent substitution with inline plural/select block support.</summary>
    public static string Format(string template, IReadOnlyDictionary<string, object?> args)
    {
        var resolved = T(template);
        // Resolve basic Fluent select expressions: { $var -> [one] ... *[other] ... }
        resolved = SelectRegex().Replace(resolved, match =>
        {
            var varName = match.Groups[1].Value;
            var body = match.Groups[2].Value;
            args.TryGetValue(varName, out var rawVal);
            var key = rawVal switch
            {
                int i => i == 1 ? "one" : i.ToString(),
                long l => l == 1 ? "one" : l.ToString(),
                uint u => u == 1 ? "one" : u.ToString(),
                ulong ul => ul == 1 ? "one" : ul.ToString(),
                string s => s,
                _ => rawVal?.ToString() ?? "",
            };
            string? defaultBranch = null;
            foreach (Match branch in VariantRegex().Matches(body))
            {
                var isDefault = branch.Groups[1].Value == "*";
                var label = branch.Groups[2].Value.Trim();
                var text = branch.Groups[3].Value.Trim();
                if (label.Equals(key, StringComparison.OrdinalIgnoreCase) ||
                    (rawVal is int or long or uint or ulong && label == rawVal.ToString()))
                    return text;
                if (isDefault) defaultBranch = text;
            }
            return defaultBranch ?? "";
        });

        foreach (var (name, value) in args)
        {
            var text = value?.ToString() ?? "";
            resolved = resolved
                .Replace($"{{ ${name} }}", text, StringComparison.Ordinal)
                .Replace($"{{${name}}}", text, StringComparison.Ordinal);
        }
        return resolved;
    }

    [GeneratedRegex(@"\{\s*\$([A-Za-z0-9_-]+)\s*->\s*([\s\S]*?)\}", RegexOptions.CultureInvariant)]
    private static partial Regex SelectRegex();

    [GeneratedRegex(@"(\*?)\[([^\]]+)\]\s*([^\r\n\[]+)", RegexOptions.CultureInvariant)]
    private static partial Regex VariantRegex();

    private static bool SameCase(string local, string english)
    {
        var first = local.FirstOrDefault(char.IsLetter);
        var source = english.FirstOrDefault(char.IsLetter);
        if (first == default || source == default || char.ToUpperInvariant(first) == char.ToLowerInvariant(first)) return true;
        var letters = local.Where(char.IsLetter).ToArray();
        if (letters.Length > 1 && letters.All(char.IsUpper) && english.Any(char.IsLower)) return false;
        return char.IsUpper(first) == char.IsUpper(source);
    }

    private static string Normal(string text) => text.Trim().TrimEnd('…', ':').Trim();

    private static readonly Dictionary<string, Dictionary<string, string>> OwnCache = new(StringComparer.OrdinalIgnoreCase);

    private static Dictionary<string, string> Own()
    {
        if (OwnCache.TryGetValue(ActiveLocale, out var cached)) return cached;
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var local = ParseFtlResource($"Kopuz.winui.{ActiveLocale}.ftl");
        foreach (var (key, english) in ParseFtlResource("Kopuz.winui.en.ftl"))
            if (local.TryGetValue(key, out var translated) && translated.Length > 0) map.TryAdd(Normal(english), translated);
        OwnCache[ActiveLocale] = map;
        return map;
    }

    /// <summary>
    /// The active language's wording for an interface string, when GPUI or WinUI has the same English text; else the string as
    /// written. A trailing "…" or ":" is kept, since it says something about the control rather than the words.
    /// </summary>
    public static string T(string english)
    {
        if (english.Length == 0 || ActiveLocale.Equals("en", StringComparison.OrdinalIgnoreCase)) return english;
        var local = Own().GetValueOrDefault(Normal(english)) ?? Shared(english);
        if (local is null)
        {
            var gap = english.IndexOf("   ", StringComparison.Ordinal);
            if (gap > 0) return T(english[..gap]) + english[gap..];
            var shortcut = english.LastIndexOf(" (", StringComparison.Ordinal);
            if (shortcut > 0 && english.EndsWith(')') && english.AsSpan(shortcut).Contains('+'))
                return T(english[..shortcut]) + english[shortcut..];
            return english;
        }
        var trimmed = english.TrimEnd();
        var suffix = trimmed.EndsWith('…') ? "…" : trimmed.EndsWith(':') ? ":" : "";
        return suffix.Length > 0 && !local.EndsWith(suffix, StringComparison.Ordinal) ? local + suffix : local;
    }
}

/// <summary>
/// Puts a tree's interface text into the active language. Lists and grids are left alone, along with the names a
/// page shows for a song, album, artist or playlist, so data never changes even when it happens to match a label.
/// </summary>
internal sealed partial class UiText : DependencyObject
{
    private static readonly HashSet<string> DataNames = new(StringComparer.Ordinal)
    {
        "TitleText", "ArtistText", "SubtitleText", "AlbumText", "MetaText", "Facts", "DescriptionText", "AppTitle", "HeaderText", "StraplineText",
        "MetaValue", "MiniTitle", "MiniArtist", "SourceText",
    };

    public static bool Active => !WireText.ActiveLocale.Equals("en", StringComparison.OrdinalIgnoreCase);

    private static bool _everTranslated;

    private sealed class Originals
    {
        public Dictionary<string, (string Source, string Rendered)> Values { get; } = new();
    }

    private static readonly DependencyProperty OriginalsProperty = DependencyProperty.RegisterAttached(
        "Originals", typeof(object), typeof(UiText), new PropertyMetadata(null));

    private static readonly DependencyProperty SkipProperty = DependencyProperty.RegisterAttached(
        "Skip", typeof(bool), typeof(UiText), new PropertyMetadata(false));

    /// <summary>Marks a control as user/media metadata so automatic UI translation leaves its text untouched.</summary>
    public static T Skip<T>(T element) where T : DependencyObject
    {
        element.SetValue(SkipProperty, true);
        return element;
    }

    internal static string Localize(DependencyObject owner, string property, string value)
    {
        var entries = (owner.GetValue(OriginalsProperty) as Originals)?.Values;
        var source = entries is not null && entries.TryGetValue(property, out var previous) && previous.Rendered == value
            ? previous.Source : value;
        var rendered = WireText.T(source);
        if (rendered != source)
        {
            if (entries is null)
            {
                var originals = new Originals();
                owner.SetValue(OriginalsProperty, originals);
                entries = originals.Values;
            }
            entries[property] = (source, rendered);
        }
        else
            entries?.Remove(property);
        return rendered;
    }

    public static void Apply(DependencyObject? root)
    {
        if (root is null) return;
        if (Active) _everTranslated = true;
        else if (!_everTranslated)
        {
            // Still propagate AutoSuggestBox accessibility names to their inner TextBox in English.
            SyncAutoSuggestAccessibility(root);
            return;
        }
        Walk(root);
    }

    private static void SyncAutoSuggestAccessibility(DependencyObject element)
    {
        if (element is SelectorItem or ItemsStackPanel or ItemsWrapGrid or ItemsRepeater or Controls.Shelf) return;
        if (element is AutoSuggestBox search)
        {
            if (search.FindName("TextBox") is TextBox input && AutomationProperties.GetName(search) is { Length: > 0 } nameForInput)
                AutomationProperties.SetName(input, nameForInput);
            return;
        }
        var count = VisualTreeHelper.GetChildrenCount(element);
        for (var i = 0; i < count; i++) SyncAutoSuggestAccessibility(VisualTreeHelper.GetChild(element, i));
    }

    private static void Walk(DependencyObject element)
    {
        if (element.GetValue(SkipProperty) is true) return;
        if (element is ItemsStackPanel or ItemsWrapGrid) return;
        if (element is SelectorItem && element is not ComboBoxItem) return;
        if (element is FrameworkElement { Name: { Length: > 0 } name } && DataNames.Contains(name)) return;
        if (element is NavigationViewItem { Tag: string tag } && tag.StartsWith("playlist:", StringComparison.Ordinal)) return;
        Translate(element);
        // Writing to a control's template children breaks their bindings on the next change.
        if (element is AutoSuggestBox search)
        {
            if (search.FindName("TextBox") is TextBox input && AutomationProperties.GetName(search) is { Length: > 0 } nameForInput)
                AutomationProperties.SetName(input, nameForInput);
            return;
        }
        if (element is NavigationViewItem or NavigationViewItemHeader or TextBox or PasswordBox or NumberBox
            or ComboBox or ComboBoxItem or InfoBar or SelectorBarItem or ToggleSwitch
            or ContentControl { Content: string }) return;
        var count = VisualTreeHelper.GetChildrenCount(element);
        for (var i = 0; i < count; i++) Walk(VisualTreeHelper.GetChild(element, i));
    }

    private static void Translate(DependencyObject element)
    {
        switch (element)
        {
            case TextBlock text when text.Inlines.Count <= 1 && text.Text.Length > 0:
                text.Text = Localize(element, "Text", text.Text);
                break;
            case ToggleSwitch toggle:
                if (toggle.Header is string header) toggle.Header = Localize(element, "Header", header);
                if (toggle.OnContent is string on) toggle.OnContent = Localize(element, "OnContent", on);
                if (toggle.OffContent is string off) toggle.OffContent = Localize(element, "OffContent", off);
                break;
            case TextBox box:
                if (box.Header is string boxHeader) box.Header = Localize(element, "Header", boxHeader);
                box.PlaceholderText = Localize(element, "PlaceholderText", box.PlaceholderText);
                break;
            case PasswordBox password:
                if (password.Header is string pwHeader) password.Header = Localize(element, "Header", pwHeader);
                password.PlaceholderText = Localize(element, "PlaceholderText", password.PlaceholderText);
                break;
            case NumberBox number:
                if (number.Header is string numHeader) number.Header = Localize(element, "Header", numHeader);
                number.PlaceholderText = Localize(element, "PlaceholderText", number.PlaceholderText);
                break;
            case AutoSuggestBox suggest:
                suggest.PlaceholderText = Localize(element, "PlaceholderText", suggest.PlaceholderText);
                break;
            case InfoBar bar:
                if (bar.Title.Length > 0) bar.Title = Localize(element, "Title", bar.Title);
                if (bar.Message.Length > 0) bar.Message = Localize(element, "Message", bar.Message);
                break;
            case ComboBox combo when combo.Header is string comboHeader:
                combo.Header = Localize(element, "Header", comboHeader);
                break;
            case ComboBoxItem item when item.Content is string itemLabel:
                item.Content = Localize(element, "Content", itemLabel);
                break;
            case SelectorBarItem tab:
                tab.Text = Localize(element, "Text", tab.Text);
                break;
            case NavigationViewItemHeader navHeader when navHeader.Content is string navText:
                navHeader.Content = Localize(element, "Content", navText);
                break;
            case ContentControl content when content.Content is string label:
                content.Content = Localize(element, "Content", label);
                break;
        }
        if (ToolTipService.GetToolTip(element) is string tip) ToolTipService.SetToolTip(element, Localize(element, "ToolTip", tip));
        if (AutomationProperties.GetName(element) is { Length: > 0 } spoken) AutomationProperties.SetName(element, Localize(element, "Name", spoken));
    }

    /// <summary>The sidebar's own entries, from its item lists, since entries off screen are not in the visual tree yet.</summary>
    public static void Apply(NavigationView nav)
    {
        foreach (var item in nav.MenuItems.Concat(nav.FooterMenuItems))
            if (item is NavigationViewItemHeader || item is NavigationViewItem { Tag: string tag } && !tag.StartsWith("playlist:", StringComparison.Ordinal))
                Translate((DependencyObject)item);
        if (nav.SettingsItem is NavigationViewItem settings)
        {
            var label = WireText.T("Settings");
            settings.Content = label;
            AutomationProperties.SetName(settings, label);
            ToolTipService.SetToolTip(settings, label);
        }
    }

    /// <summary>A menu's items, submenus included; called as it opens, since menus are built on demand.</summary>
    public static void Apply(MenuFlyout menu)
    {
        foreach (var item in menu.Items) Item(item);
        static void Item(MenuFlyoutItemBase item)
        {
            if (item is FrameworkElement { Tag: "data" }) return;
            switch (item)
            {
                case MenuFlyoutSubItem sub:
                    sub.Text = Localize(sub, "Text", sub.Text);
                    foreach (var child in sub.Items) Item(child);
                    break;
                case MenuFlyoutItem entry:
                    entry.Text = Localize(entry, "Text", entry.Text);
                    break;
            }
        }
    }
}
