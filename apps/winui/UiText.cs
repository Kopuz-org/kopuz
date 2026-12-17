using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Kopuz;

internal static partial class WireText
{
    /// <summary>GPUI's English wording back to its key, so text worded the same here takes GPUI's translation.</summary>
    private static readonly Lazy<Dictionary<string, string>> ReverseEnglish = new(() =>
    {
        var reverse = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var (key, value) in English.Value) reverse.TryAdd(Normal(value), key);
        return reverse;
    });

    private static string Normal(string text) => text.Trim().TrimEnd('…', ':').Trim();

    private static readonly Dictionary<string, Dictionary<string, string>> OwnCache = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>
    /// The WinUI app's own Fluent files (apps/winui/locales), for text GPUI does not show: English wording to the active
    /// language's, through the shared keys of locales/en.ftl, the same way GPUI's files are read.
    /// </summary>
    private static Dictionary<string, string> Own()
    {
        if (OwnCache.TryGetValue(ActiveLocale, out var cached)) return cached;
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var local = ReadFtl($"Kopuz.winui.{ActiveLocale}.ftl");
        foreach (var (key, english) in ReadFtl("Kopuz.winui.en.ftl"))
            if (local.TryGetValue(key, out var translated) && translated.Length > 0) map.TryAdd(Normal(english), translated);
        OwnCache[ActiveLocale] = map;
        return map;
    }

    private static Dictionary<string, string> ReadFtl(string resource)
    {
        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        using var stream = typeof(WireText).Assembly.GetManifestResourceStream(resource);
        if (stream is null) return values;
        using var reader = new StreamReader(stream);
        while (reader.ReadLine() is { } line)
        {
            if (line.Length == 0 || !char.IsLetter(line[0])) continue;
            var separator = line.IndexOf(" = ", StringComparison.Ordinal);
            if (separator < 1) continue;
            // The one placeable these files use is a literal brace, written {"{"} as Fluent requires.
            values.TryAdd(line[..separator], line[(separator + 3)..].Trim().Replace("{\"{\"}", "{"));
        }
        return values;
    }

    /// <summary>
    /// The active language's wording for an interface string, when GPUI has the same English text; else the string as
    /// written. A trailing "…" or ":" is kept, since it says something about the control rather than the words.
    /// </summary>
    public static string T(string english)
    {
        if (english.Length == 0 || ActiveLocale.Equals("en", StringComparison.OrdinalIgnoreCase)) return english;
        // "Search…   Ctrl+K": the words translate, the key hint stays as typed.
        var gap = english.IndexOf("   ", StringComparison.Ordinal);
        if (gap > 0) return T(english[..gap]) + english[gap..];
        string? local = null;
        if (ReverseEnglish.Value.TryGetValue(Normal(english), out var key) && Current().TryGetValue(key, out var shared) && shared.Length > 0
            && !shared.Equals(English.Value.GetValueOrDefault(key), StringComparison.Ordinal))
            local = shared;
        // Text only this app has: its own list, line by line against Strings/en.txt.
        local ??= Own().GetValueOrDefault(Normal(english));
        if (local is null) return english;
        var trimmed = english.TrimEnd();
        var suffix = trimmed.EndsWith('…') ? "…" : trimmed.EndsWith(':') ? ":" : "";
        return suffix.Length > 0 && !local.EndsWith(suffix, StringComparison.Ordinal) ? local + suffix : local;
    }
}

/// <summary>
/// Puts a tree's interface text into the active language. Lists and grids are left alone, along with the names a
/// page shows for a song, album, artist or playlist, so data never changes even when it happens to match a label.
/// </summary>
internal static class UiText
{
    private static readonly HashSet<string> DataNames = new(StringComparer.Ordinal)
    {
        "TitleText", "ArtistText", "SubtitleText", "AlbumText", "MetaText", "Facts", "DescriptionText", "AppTitle", "HeaderText", "StraplineText",
        "MetaValue",
    };

    public static bool Active => !WireText.ActiveLocale.Equals("en", StringComparison.OrdinalIgnoreCase);

    public static void Apply(DependencyObject? root)
    {
        if (root is null || !Active) return;
        Walk(root);
    }

    private static void Walk(DependencyObject element)
    {
        if (element is SelectorItem or ItemsRepeater) return;
        if (element is FrameworkElement { Name: { Length: > 0 } name } && DataNames.Contains(name)) return;
        if (element is NavigationViewItem { Tag: string tag } && tag.StartsWith("playlist:", StringComparison.Ordinal)) return;
        Translate(element);
        var count = VisualTreeHelper.GetChildrenCount(element);
        for (var i = 0; i < count; i++) Walk(VisualTreeHelper.GetChild(element, i));
    }

    private static void Translate(DependencyObject element)
    {
        switch (element)
        {
            case TextBlock text when text.Inlines.Count <= 1 && text.Text.Length > 0:
                text.Text = WireText.T(text.Text);
                break;
            case ToggleSwitch toggle:
                if (toggle.Header is string header) toggle.Header = WireText.T(header);
                if (toggle.OnContent is string on) toggle.OnContent = WireText.T(on);
                if (toggle.OffContent is string off) toggle.OffContent = WireText.T(off);
                break;
            case TextBox box:
                if (box.Header is string boxHeader) box.Header = WireText.T(boxHeader);
                box.PlaceholderText = WireText.T(box.PlaceholderText);
                break;
            case AutoSuggestBox suggest:
                suggest.PlaceholderText = WireText.T(suggest.PlaceholderText);
                break;
            case ComboBox combo when combo.Header is string comboHeader:
                combo.Header = WireText.T(comboHeader);
                break;
            case SelectorBarItem tab:
                tab.Text = WireText.T(tab.Text);
                break;
            case NavigationViewItemHeader navHeader when navHeader.Content is string navText:
                navHeader.Content = WireText.T(navText);
                break;
            case ContentControl content when content.Content is string label:
                content.Content = WireText.T(label);
                break;
        }
        if (ToolTipService.GetToolTip(element) is string tip) ToolTipService.SetToolTip(element, WireText.T(tip));
        if (AutomationProperties.GetName(element) is { Length: > 0 } spoken) AutomationProperties.SetName(element, WireText.T(spoken));
    }

    /// <summary>A menu's items, submenus included; called as it opens, since menus are built on demand.</summary>
    public static void Apply(MenuFlyout menu)
    {
        if (!Active) return;
        foreach (var item in menu.Items) Item(item);
        static void Item(MenuFlyoutItemBase item)
        {
            if (item is FrameworkElement { Tag: "data" }) return;
            switch (item)
            {
                case MenuFlyoutSubItem sub:
                    sub.Text = WireText.T(sub.Text);
                    foreach (var child in sub.Items) Item(child);
                    break;
                case MenuFlyoutItem entry:
                    entry.Text = WireText.T(entry.Text);
                    break;
            }
        }
    }
}
