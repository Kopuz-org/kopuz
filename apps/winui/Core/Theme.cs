using System.Text.Json;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI.ViewManagement;
using Color = Windows.UI.Color;

namespace Kopuz;

/// <summary>One of Kopuz's palettes: the 13 tokens every GPUI theme defines, in its order.</summary>
public sealed record Palette(string Name, bool Dark, string Bg, string Raised, string Surface, string Text, string TextMuted,
    string Accent, string AccentSoft, string AccentAlt, string AccentDeep, string Highlight, string HighlightDark,
    string Progress, string Danger)
{
    /// <summary>The built-in palettes, taken from the GPUI app's <c>theme/src/palettes.rs</c>.</summary>
    public static readonly Palette[] BuiltIn =
    [
        new("default", true, "#000000", "#171717", "#64748b", "#ffffff", "#94a3b8", "#d9842f", "#e8a866", "#b86a22", "#3a2410", "#cf7a3a", "#a85f28", "#22c55e", "#f87171"),
        new("amoled", true, "#000000", "#000000", "#6b6b6b", "#ffffff", "#a3a3a3", "#d9842f", "#e8a866", "#b86a22", "#1c1206", "#cf7a3a", "#a85f28", "#22c55e", "#f87171"),
        new("gruvbox", true, "#1d2021", "#282828", "#7c6f64", "#d4be98", "#a89984", "#7daea3", "#89b482", "#d3869b", "#1b1b1b", "#d3869b", "#b16286", "#a9b665", "#ea6962"),
        new("gruvbox-classic", true, "#282828", "#3c3836", "#665c54", "#ebdbb2", "#aea08d", "#458588", "#83a598", "#fabd2f", "#1d2021", "#d3869b", "#b16286", "#b8bb26", "#fb4934"),
        new("gruvbox-dark-soft", true, "#32302f", "#3c3836", "#7c6f64", "#fbf1c7", "#aea08d", "#83a598", "#8ec07c", "#458588", "#3c3836", "#d3869b", "#b16286", "#b8bb26", "#fb4934"),
        new("dracula", true, "#282a36", "#21222c", "#44475a", "#f8f8f2", "#8390b7", "#bd93f9", "#caa7fc", "#bd93f9", "#191a21", "#ff79c6", "#ff79c6", "#50fa7b", "#ff5555"),
        new("nord", true, "#2e3440", "#3b4252", "#4c566a", "#d8dee9", "#97b1cb", "#88c0d0", "#8fbcbb", "#5e81ac", "#242933", "#b48ead", "#a3799d", "#a3be8c", "#bf616a"),
        new("catppuccin", true, "#1e1e2e", "#181825", "#585b70", "#cdd6f4", "#bac2de", "#89b4fa", "#89dceb", "#7287fd", "#11111b", "#cba6f7", "#b4befe", "#a6e3a1", "#f38ba8"),
        new("ef-night", true, "#000e17", "#1a202b", "#3a4a66", "#afbcbf", "#7787a4", "#379cf6", "#6fafff", "#6a88ff", "#000810", "#af8aff", "#d570af", "#1fa526", "#ef656a"),
        new("ayu-dark", true, "#0a0e14", "#0d1017", "#3d424d", "#b3b1ad", "#747d88", "#39bae6", "#59c2ff", "#59c2ff", "#050810", "#d2a6ff", "#c7a1eb", "#c2d94c", "#f07178"),
        new("ayu-mirage", true, "#1f2430", "#242936", "#3e4b59", "#cbccc6", "#87909f", "#5ccfe6", "#73d0ff", "#73d0ff", "#171b24", "#d4bfff", "#c7a1eb", "#bae67e", "#f28779"),
        new("vague", true, "#141415", "#1c1c24", "#333738", "#cdcdcd", "#82829b", "#6e94b2", "#7e98e8", "#90a0b5", "#0e0e0f", "#bb9dbd", "#aeaed1", "#7fa563", "#d8647e"),
        new("onedarkpro", true, "#282c34", "#21252b", "#3e4452", "#abb2bf", "#8f939b", "#61afef", "#61afef", "#528bcc", "#1e2127", "#c678dd", "#b15fcf", "#98c379", "#e06c75"),
        new("osmium", true, "#14131e", "#1f1d2d", "#353553", "#c8d5f1", "#949bb9", "#b0a8eb", "#9abfe8", "#9abfe8", "#0e0d16", "#d9a1e8", "#b0a8eb", "#c9de96", "#e55376"),
        new("kanagawa-dragon", true, "#181616", "#1d1c19", "#393836", "#c5c9c5", "#a6a69c", "#949fb5", "#8ba4b0", "#8992a7", "#0d0c0c", "#a292a3", "#8992a7", "#87a987", "#c4746e"),
        new("everforest", true, "#272e33", "#2d353b", "#414b50", "#d3c6aa", "#949f97", "#7fbbb3", "#7fbbb3", "#83c092", "#1e2326", "#d699b6", "#c48da6", "#a7c080", "#e67e80"),
        new("rosepine", true, "#191724", "#1f1d2e", "#403d52", "#e0def4", "#908caa", "#31748f", "#c4a7e7", "#c4a7e7", "#110f1c", "#c4a7e7", "#31748f", "#9ccfd8", "#eb6f92"),
        new("kettek16", true, "#090909", "#1d1f21", "#bbbbbb", "#fef638", "#dddddd", "#33bbee", "#66ccee", "#0077bb", "#1d1f21", "#ee3377", "#aa3377", "#009988", "#ee6677"),
        new("default-light", false, "#f8fafc", "#f1f5f9", "#cbd5e1", "#1e293b", "#475569", "#4f46e5", "#6366f1", "#4338ca", "#e8eaf0", "#7c3aed", "#6d28d9", "#16a34a", "#ef4444"),
        new("catppuccin-latte", false, "#eff1f5", "#e6e9ef", "#bcc0cc", "#4c4f69", "#65687d", "#1e66f5", "#209fb5", "#1e66f5", "#dce0e8", "#8839ef", "#7c2ee0", "#40a02b", "#d20f39"),
        new("rosepine-dawn", false, "#faf4ed", "#fffaf3", "#cecacd", "#575279", "#6e6a86", "#286983", "#286983", "#9076c4", "#f2e9e1", "#9076c4", "#7c5ead", "#569486", "#b4637a"),
        new("everforest-light", false, "#fdf6e3", "#f8f0dc", "#d4cfc4", "#5c6a72", "#637162", "#3a94c5", "#35a77c", "#3a94c5", "#f4f0d9", "#df69ba", "#c55ba4", "#8da101", "#f85552"),
        new("ayu-light", false, "#fafafa", "#f3f3f3", "#d8d8d8", "#5c6166", "#697079", "#399ee6", "#55b4d4", "#399ee6", "#f0f0f0", "#a37acc", "#9063b8", "#86b300", "#f07171"),
        new("one-light", false, "#fafafa", "#f0f0f0", "#d3d5db", "#383a42", "#696c77", "#4078f2", "#0184bc", "#4078f2", "#ecedf0", "#a626a4", "#9118a1", "#50a14f", "#e45649"),
        new("gruvbox-light", false, "#f2e5bc", "#f9f5d7", "#d5c4a1", "#3c3836", "#665c54", "#458588", "#076678", "#458588", "#ebdbb2", "#8f3f71", "#b16286", "#79740e", "#cc241d"),
        new("flexoki", true, "#100f0f", "#1c1b1a", "#575653", "#cecdc3", "#878580", "#3aa99f", "#5abdac", "#4385be", "#100f0f", "#8b7ec8", "#5e409d", "#879a39", "#d14d41"),
        new("flexoki-light", false, "#fffcf0", "#f2f0e5", "#cecdc3", "#100f0f", "#575653", "#24837b", "#3aa99f", "#205ea6", "#e6e4d9", "#5e409d", "#4f3685", "#66800b", "#af3029"),
    ];

    public static Palette Default => BuiltIn[0];
    public static Palette DefaultLight => BuiltIn.First(p => p.Name == "default-light");

    /// <summary>Live palette derived from the currently playing track's cover art or live theme file.</summary>
    public static Palette? Live { get; set; }

    public static Palette FromAccent(string name, Color accent, bool dark = true)
    {
        static string Hex(Color c) => $"#{c.R:x2}{c.G:x2}{c.B:x2}";
        static Color Mix(Color a, Color b, double t) => Color.FromArgb(255,
            (byte)Math.Clamp(Math.Round(a.R + (b.R - a.R) * t), 0, 255),
            (byte)Math.Clamp(Math.Round(a.G + (b.G - a.G) * t), 0, 255),
            (byte)Math.Clamp(Math.Round(a.B + (b.B - a.B) * t), 0, 255));

        var bg = dark
            ? Mix(accent, Color.FromArgb(255, 10, 10, 14), 0.92)
            : Mix(accent, Color.FromArgb(255, 250, 250, 252), 0.94);
        var raised = dark
            ? Mix(accent, Color.FromArgb(255, 24, 24, 28), 0.86)
            : Mix(accent, Color.FromArgb(255, 242, 244, 248), 0.90);
        var clampedAccent = Theme.ReadableOn(accent, bg, 4.5);
        var soft = Theme.ReadableOn(Mix(clampedAccent, dark ? Color.FromArgb(255, 255, 255, 255) : Color.FromArgb(255, 0, 0, 0), 0.2), bg, 4.5);
        var alt = Mix(clampedAccent, Color.FromArgb(255, 0, 0, 0), 0.22);
        var deep = Mix(clampedAccent, dark ? Color.FromArgb(255, 0, 0, 0) : Color.FromArgb(255, 255, 255, 255), 0.78);
        return new Palette(name, dark, Hex(bg), Hex(raised), dark ? "#64748b" : "#cbd5e1",
            dark ? "#ffffff" : "#1e293b", dark ? "#a3b1c6" : "#475569",
            Hex(clampedAccent), Hex(soft), Hex(alt), Hex(deep), Hex(soft), Hex(alt),
            dark ? "#22c55e" : "#16a34a", dark ? "#f87171" : "#dc2626");
    }

    /// <summary>A custom theme's editor keys, falling back to the editor's defaults for any it leaves out.</summary>
    public static Palette FromCustom(string name, CustomTheme theme)
    {
        string Get(string key, string fallback) =>
            theme.Vars.TryGetValue(key, out var value) && ThemeEditor.Normalize(value) is { } valid ? valid : fallback;
        var bg = Get("bg", "#0f0f17");
        return new Palette(name, Luminance(Parse(bg)) < 0.179, bg, Get("raised", "#1a1a2a"), Get("surface", "#282838"),
            Get("text", "#e2e2f0"), Get("text-muted", "#7878a0"), Get("accent", "#5f8aff"), Get("accent-soft", "#8faeff"),
            Get("accent-alt", "#3a5fd9"), Get("accent-deep", "#0a0a1a"), Get("highlight", "#c77dff"),
            Get("highlight-dark", "#9d4edd"), Get("progress", "#5f8aff"), Get("danger", "#ff6b6b"));
    }

    /// <summary>The palette a theme name resolves to; album-art, live and system resolve dynamically.</summary>
    public static Palette Resolve(string? name, Config? config)
    {
        if (string.IsNullOrEmpty(name)) return Default;
        if (name == "system")
        {
            var ui = new UISettings();
            var dark = Luminance(ui.GetColorValue(UIColorType.Background)) < 0.179;
            return FromAccent("system", ui.GetColorValue(UIColorType.Accent), dark);
        }
        if (name is "album-art" or "live") return Live ?? Default;
        if (BuiltIn.FirstOrDefault(palette => palette.Name == name) is { } builtIn) return builtIn;
        if (config?.CustomThemes is { } custom && custom.TryGetValue(name, out var theme)) return FromCustom(name, theme);
        return Default;
    }

    public static string Label(string name) => name switch
    {
        "default" => "Kopuz",
        "system" => "System",
        "album-art" => "Album art",
        "live" => "Live",
        "flexoki" => "Flexoki",
        "flexoki-light" => "Flexoki Light",
        "default-light" => "Kopuz Light",
        "amoled" => "AMOLED",
        "onedarkpro" => "One Dark Pro",
        "ef-night" => "Ef Night",
        "kettek16" => "Kettek16",
        _ => string.Join(' ', name.Split('-').Select(part => part.Length == 0 ? part : char.ToUpperInvariant(part[0]) + part[1..])),
    };

    public static Color Parse(string hex)
    {
        var value = hex.Trim().TrimStart('#');
        if (value.Length == 3) value = string.Concat(value.Select(digit => $"{digit}{digit}"));
        if (value.Length == 8 && uint.TryParse(value, System.Globalization.NumberStyles.HexNumber, null, out var rgba))
            return Color.FromArgb((byte)(rgba & 0xFF), (byte)(rgba >> 24), (byte)(rgba >> 16), (byte)(rgba >> 8));
        if (value.Length != 6 || !uint.TryParse(value, System.Globalization.NumberStyles.HexNumber, null, out var rgb))
            return Color.FromArgb(255, 0, 0, 0);
        return Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
    }

    /// <summary>WCAG 2.1 relative luminance (0 = black, 1 = white; pivot ~0.179).</summary>
    public static double Luminance(Color color) => Theme.RelativeLuminance(color);
}

public enum Look { Windows, Kopuz }

/// <summary>
/// Paints the window: Windows keeps Mica and the system accent; Kopuz paints a palette over every WinUI colour slot
/// the app's controls draw with, including PopupRoot surfaces (ContentDialog, MenuFlyout, ComboBox).
/// </summary>
internal static class Theme
{
    private static readonly string LookPath = Path.Combine(App.SettingsPath, "look");
    private static ResourceDictionary? _appOverrides;

    /// <summary>The look the window shows now, for code-built pieces that differ between the two.</summary>
    public static Look Current { get; set; } = ReadLook();

    public static bool Windows => Current == Look.Windows;

    public static Look ReadLook()
    {
        try
        {
            return File.ReadAllText(LookPath).Trim() == "kopuz" ? Look.Kopuz : Look.Windows;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return Look.Windows;
        }
    }

    public static void SaveLook(Look look)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(LookPath)!);
            File.WriteAllText(LookPath, look == Look.Kopuz ? "kopuz" : "windows");
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
        }
    }

    private static ResourceDictionary? Overrides;
    private static bool _dark;
    private static readonly AccessibilitySettings Accessibility = new();
    private static readonly string[] DarkVariants = ["Dark", "Default"];
    private static readonly string[] LightVariants = ["Light"];
    private static readonly Dictionary<string, Brush> CurrentBrushCache = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, Brush> DarkBrushCache = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, Brush> LightBrushCache = new(StringComparer.Ordinal);
    private static bool _lastBrushHighContrast;

    /// <summary>Monotonically increases whenever brushes or theme overrides change, so rows skip redundant repaints.</summary>
    public static int Generation { get; private set; }

    /// <summary>Whether Windows High Contrast is on, in which case the system colours replace every palette.</summary>
    public static bool HighContrast => Accessibility.HighContrast;

    /// <summary>Whether the user asked Kopuz to minimize animations and motion.</summary>
    public static bool ReduceAnimations => Session.Config?.ReduceAnimations == true;

    /// <summary>Raised after <see cref="Fill"/> and window RequestedTheme finish swapping brushes.</summary>
    public static event Action? Changed;

    public static void NotifyChanged() => Changed?.Invoke();

    private static void InvalidateBrushCaches()
    {
        Generation++;
        CurrentBrushCache.Clear();
        DarkBrushCache.Clear();
        LightBrushCache.Clear();
    }

    public static Brush Brush(string key, bool dark)
    {
        if (dark == _dark) return Brush(key);
        var hc = Accessibility.HighContrast;
        if (hc != _lastBrushHighContrast)
        {
            _lastBrushHighContrast = hc;
            InvalidateBrushCaches();
        }
        if (hc) return (Brush)Application.Current.Resources[key];
        var cache = dark ? DarkBrushCache : LightBrushCache;
        if (cache.TryGetValue(key, out var cached)) return cached;
        var resolved = Themed(Application.Current.Resources, key, dark) as Brush ?? (Brush)Application.Current.Resources[key];
        cache[key] = resolved;
        return resolved;
    }

    public static Brush Brush(string key)
    {
        var hc = Accessibility.HighContrast;
        if (hc != _lastBrushHighContrast)
        {
            _lastBrushHighContrast = hc;
            InvalidateBrushCaches();
        }
        if (hc) return (Brush)Application.Current.Resources[key];
        if (CurrentBrushCache.TryGetValue(key, out var cached)) return cached;
        Brush resolved;
        if (Overrides is not null && Overrides.TryGetValue(key, out var value) && value is Brush brush)
            resolved = brush;
        else
            resolved = Themed(Application.Current.Resources, key, _dark) as Brush ?? (Brush)Application.Current.Resources[key];
        CurrentBrushCache[key] = resolved;
        return resolved;
    }

    private static object? Themed(ResourceDictionary dictionary, string key, bool dark)
    {
        foreach (var variant in dark ? DarkVariants : LightVariants)
            if (dictionary.ThemeDictionaries.TryGetValue(variant, out var themed) && themed is ResourceDictionary variantDictionary
                && variantDictionary.TryGetValue(key, out var found))
                return found;
        for (var i = dictionary.MergedDictionaries.Count - 1; i >= 0; i--)
            if (Themed(dictionary.MergedDictionaries[i], key, dark) is { } found)
                return found;
        return null;
    }

    public static void Fill(ResourceDictionary resources, Palette? palette, bool dark, bool notify = true)
    {
        _dark = dark;
        _lastBrushHighContrast = Accessibility.HighContrast;
        InvalidateBrushCaches();
        resources.ThemeDictionaries.Clear();
        resources.ThemeDictionaries["HighContrast"] = new ResourceDictionary();
        if (Accessibility.HighContrast)
        {
            Overrides = null;
            SyncAppPopupOverrides(null, dark);
            if (notify) Changed?.Invoke();
            return;
        }
        var themed = new ResourceDictionary();
        Toggles(themed, palette, dark);
        if (palette is not null) Kopuz(themed, palette);
        resources.ThemeDictionaries[dark ? "Dark" : "Light"] = themed;
        Overrides = themed;
        SyncAppPopupOverrides(palette is not null ? themed : null, dark);
        if (notify) Changed?.Invoke();
    }

    /// <summary>Mirrors popup/dialog/flyout palette overrides into Application.Current.Resources so PopupRoot inherits them.</summary>
    private static void SyncAppPopupOverrides(ResourceDictionary? paletteDict, bool dark)
    {
        var merged = Application.Current.Resources.MergedDictionaries;
        if (_appOverrides is not null)
        {
            merged.Remove(_appOverrides);
            _appOverrides = null;
        }
        if (paletteDict is null) return;
        var wrapper = new ResourceDictionary();
        var copy = new ResourceDictionary();
        foreach (var kv in paletteDict) copy[kv.Key] = kv.Value;
        wrapper.ThemeDictionaries[dark ? "Dark" : "Light"] = copy;
        wrapper.ThemeDictionaries["HighContrast"] = new ResourceDictionary();
        merged.Add(wrapper);
        _appOverrides = wrapper;
    }

    /// <summary>Ensures a ContentDialog picks up active Kopuz palette overrides even inside PopupRoot, and clears them if High Contrast toggles on.</summary>
    public static void ApplyToDialog(ContentDialog dialog)
    {
        var appliedKeys = new List<object>();
        void Sync()
        {
            foreach (var k in appliedKeys) dialog.Resources.Remove(k);
            appliedKeys.Clear();
            if (Accessibility.HighContrast || Overrides is null) return;
            foreach (var kv in Overrides)
            {
                dialog.Resources[kv.Key] = kv.Value;
                appliedKeys.Add(kv.Key);
            }
        }
        Sync();
        Changed += Sync;
        dialog.Closed += (_, _) => Changed -= Sync;
    }

    private static SolidColorBrush Brush(Color color) => new(color);

    public static double RelativeLuminance(Color color)
    {
        static double Linear(byte channel)
        {
            var value = channel / 255.0;
            return value <= 0.03928 ? value / 12.92 : Math.Pow((value + 0.055) / 1.055, 2.4);
        }
        return 0.2126 * Linear(color.R) + 0.7152 * Linear(color.G) + 0.0722 * Linear(color.B);
    }

    public static double Contrast(Color a, Color b)
    {
        var (light, dark) = (Math.Max(RelativeLuminance(a), RelativeLuminance(b)), Math.Min(RelativeLuminance(a), RelativeLuminance(b)));
        return (light + 0.05) / (dark + 0.05);
    }

    /// <summary>Nudges <paramref name="fg"/> toward white or black until it meets <paramref name="minRatio"/> on <paramref name="bg"/>.</summary>
    public static Color ReadableOn(Color fg, Color bg, double minRatio = 4.5)
    {
        if (Contrast(fg, bg) >= minRatio) return fg;
        var target = RelativeLuminance(bg) < 0.179 ? Color.FromArgb(255, 255, 255, 255) : Color.FromArgb(255, 0, 0, 0);
        var lo = 0.0;
        var hi = 1.0;
        for (var i = 0; i < 12; i++)
        {
            var mid = (lo + hi) * 0.5;
            var cand = Color.FromArgb(255,
                (byte)Math.Round(fg.R + (target.R - fg.R) * mid),
                (byte)Math.Round(fg.G + (target.G - fg.G) * mid),
                (byte)Math.Round(fg.B + (target.B - fg.B) * mid));
            if (Contrast(cand, bg) >= minRatio) hi = mid;
            else lo = mid;
        }
        return Color.FromArgb(255,
            (byte)Math.Round(fg.R + (target.R - fg.R) * hi),
            (byte)Math.Round(fg.G + (target.G - fg.G) * hi),
            (byte)Math.Round(fg.B + (target.B - fg.B) * hi));
    }

    private static Color Alpha(Color color, double alpha) => Color.FromArgb((byte)Math.Round(255 * alpha), color.R, color.G, color.B);

    private static void Toggles(ResourceDictionary themed, Palette? palette, bool dark)
    {
        var bg = palette is null
            ? (dark ? Color.FromArgb(255, 28, 28, 28) : Color.FromArgb(255, 248, 248, 248))
            : Palette.Parse(palette.Bg);
        var ink = palette is null
            ? (dark ? Color.FromArgb(255, 255, 255, 255) : Color.FromArgb(255, 0, 0, 0))
            : Palette.Parse(palette.Text);
        var lit = palette is null
            ? (Color)Application.Current.Resources[dark ? "SystemAccentColorLight2" : "SystemAccentColorDark1"]
            : ReadableOn(Palette.Parse(palette.AccentSoft), bg, 4.5);
        themed["ToggleButtonBackgroundChecked"] = Brush(Alpha(ink, .08));
        themed["ToggleButtonBackgroundCheckedPointerOver"] = Brush(Alpha(ink, .12));
        themed["ToggleButtonBackgroundCheckedPressed"] = Brush(Alpha(ink, .06));
        themed["ToggleButtonForegroundChecked"] = Brush(lit);
        themed["ToggleButtonForegroundCheckedPointerOver"] = Brush(lit);
        themed["ToggleButtonForegroundCheckedPressed"] = Brush(Alpha(lit, .85));
        foreach (var key in new[] { "ToggleButtonBorderBrushChecked", "ToggleButtonBorderBrushCheckedPointerOver", "ToggleButtonBorderBrushCheckedPressed" })
            themed[key] = Brush(Color.FromArgb(0, 0, 0, 0));
        if (palette is not null)
        {
            foreach (var key in new[] { "NavigationViewSelectionIndicatorForeground", "ListViewItemSelectionIndicatorBrush", "ListViewItemSelectionIndicatorPointerOverBrush",
                         "ListViewItemSelectionIndicatorPressedBrush", "GridViewItemSelectionIndicatorBrush", "SelectorBarItemPillFill" })
                themed[key] = Brush(lit);
        }
    }

    private static void Kopuz(ResourceDictionary themed, Palette palette)
    {
        var bg = Palette.Parse(palette.Bg);
        var raised = Palette.Parse(palette.Raised);
        var text = Palette.Parse(palette.Text);
        var muted = ReadableOn(Palette.Parse(palette.TextMuted), bg, 4.5);
        var tertiary = ReadableOn(Alpha(muted, .85), bg, 3.2);
        var accent = Palette.Parse(palette.Accent);
        var soft = ReadableOn(Palette.Parse(palette.AccentSoft), bg, 4.5);
        var onAccent = Contrast(accent, Color.FromArgb(255, 0, 0, 0)) >= Contrast(accent, Color.FromArgb(255, 255, 255, 255))
            ? Color.FromArgb(255, 0, 0, 0) : Color.FromArgb(255, 255, 255, 255);
        var cardSurface = palette.Dark ? Alpha(text, .05) : Color.FromArgb(230, 255, 255, 255);
        var controlSurface = palette.Dark ? Alpha(text, .06) : Color.FromArgb(200, 255, 255, 255);
        var controlHover = palette.Dark ? Alpha(text, .10) : Alpha(text, .06);
        void Set(Color color, params string[] keys)
        {
            foreach (var key in keys) themed[key] = Brush(color);
        }

        Set(bg, "ApplicationPageBackgroundThemeBrush", "SolidBackgroundFillColorBaseBrush", "LayerFillColorDefaultBrush",
            "LayerOnMicaBaseAltFillColorDefaultBrush", "NavigationViewDefaultPaneBackground", "NavigationViewExpandedPaneBackground",
            "NavigationViewTopPaneBackground", "NavigationViewMinimalHeaderBackground");
        Set(raised, "SolidBackgroundFillColorSecondaryBrush", "SolidBackgroundFillColorTertiaryBrush", "SolidBackgroundFillColorQuarternaryBrush",
            "FlyoutPresenterBackground", "MenuFlyoutPresenterBackground", "ContentDialogBackground", "ControlFillColorInputActiveBrush",
            "AcrylicInAppFillColorDefaultBrush", "AcrylicBackgroundFillColorDefaultBrush", "ComboBoxDropDownBackground",
            "TextControlBackgroundFocused");
        Set(Color.FromArgb(140, 0, 0, 0), "SmokeFillColorDefaultBrush");
        Set(cardSurface, "CardBackgroundFillColorDefaultBrush", "LayerFillColorAltBrush");
        Set(Alpha(text, .09), "CardBackgroundFillColorSecondaryBrush", "CardStrokeColorDefaultBrush", "DividerStrokeColorDefaultBrush",
            "SurfaceStrokeColorDefaultBrush", "ControlStrokeColorSecondaryBrush", "ControlElevationBorderBrush");
        Set(controlSurface, "ControlFillColorDefaultBrush", "TextControlBackground");
        Set(Alpha(text, .07), "SubtleFillColorSecondaryBrush", "ControlStrokeColorDefaultBrush");
        Set(controlHover, "ControlFillColorSecondaryBrush", "TextControlBackgroundPointerOver");
        Set(Alpha(text, .04), "ControlFillColorTertiaryBrush", "SubtleFillColorTertiaryBrush");
        Set(Alpha(text, .5), "ControlStrongFillColorDefaultBrush", "ControlStrongStrokeColorDefaultBrush");
        Set(text, "TextFillColorPrimaryBrush", "SystemControlForegroundBaseHighBrush",
            "ButtonForeground", "ButtonForegroundPointerOver", "ButtonForegroundPressed",
            "ToggleButtonForeground", "ToggleButtonForegroundPointerOver", "ToggleButtonForegroundPressed",
            "TextControlForeground", "TextControlForegroundPointerOver", "TextControlForegroundFocused");
        Set(muted, "TextFillColorSecondaryBrush", "TextControlPlaceholderForeground", "TextControlPlaceholderForegroundPointerOver",
            "TextControlPlaceholderForegroundFocused");
        Set(tertiary, "TextFillColorTertiaryBrush");
        Set(Alpha(muted, .6), "TextFillColorDisabledBrush", "ButtonForegroundDisabled", "AccentButtonForegroundDisabled", "TextOnAccentFillColorDisabledBrush");
        Set(Alpha(text, .10), "AccentButtonBackgroundDisabled", "AccentButtonBorderBrushDisabled");
        Set(accent, "AccentFillColorDefaultBrush", "SliderTrackValueFill", "SliderTrackValueFillPointerOver", "SliderTrackValueFillPressed",
            "SliderThumbBackground", "SliderThumbBackgroundPointerOver", "SliderThumbBackgroundPressed", "ToggleSwitchFillOn",
            "ToggleSwitchFillOnPointerOver", "ToggleSwitchFillOnPressed",
            "ProgressBarForeground", "ProgressRingForegroundThemeBrush",
            "AccentControlElevationBorderBrush", "SystemControlHighlightAccentBrush", "TextControlBorderBrushFocused",
            "RadioButtonOuterEllipseCheckedFill", "CheckBoxCheckBackgroundFillChecked", "InfoBadgeBackground");
        Set(Alpha(accent, .9), "AccentFillColorSecondaryBrush", "RadioButtonOuterEllipseCheckedFillPointerOver",
            "CheckBoxCheckBackgroundFillCheckedPointerOver");
        Set(Alpha(accent, .8), "AccentFillColorTertiaryBrush", "RadioButtonOuterEllipseCheckedFillPressed", "CheckBoxCheckBackgroundFillCheckedPressed");
        Set(Alpha(text, .16), "AccentFillColorDisabledBrush");
        Set(soft, "AccentTextFillColorPrimaryBrush", "AccentTextFillColorSecondaryBrush", "HyperlinkButtonForeground",
            "HyperlinkButtonForegroundPointerOver");
        Set(accent, "AccentTextFillColorTertiaryBrush", "HyperlinkButtonForegroundPressed");
        Set(onAccent, "TextOnAccentFillColorPrimaryBrush", "TextOnAccentFillColorSecondaryBrush", "AccentButtonForeground",
            "AccentButtonForegroundPointerOver", "AccentButtonForegroundPressed");
        Set(accent, "AccentButtonBackground");
        Set(Alpha(accent, .9), "AccentButtonBackgroundPointerOver");
        Set(Alpha(accent, .8), "AccentButtonBackgroundPressed");
        Set(Alpha(accent, .16), "ListViewItemBackgroundSelected", "GridViewItemBackgroundSelected");
        Set(Alpha(accent, .22), "ListViewItemBackgroundSelectedPointerOver", "GridViewItemBackgroundSelectedPointerOver");
        Set(Alpha(accent, .12), "ListViewItemBackgroundSelectedPressed", "GridViewItemBackgroundSelectedPressed");
        Set(Palette.Parse(palette.Danger), "SystemFillColorCriticalBrush");
        Set(Palette.Parse(palette.Progress), "SystemFillColorSuccessBrush");
        Set(Palette.Parse(palette.Highlight), "SystemFillColorCautionBrush");
        Set(Alpha(Palette.Parse(palette.Danger), .15), "SystemFillColorCriticalBackgroundBrush");
        Set(Alpha(Palette.Parse(palette.Highlight), .15), "SystemFillColorCautionBackgroundBrush");
        Set(Alpha(Palette.Parse(palette.Progress), .15), "SystemFillColorSuccessBackgroundBrush");
        Set(Alpha(accent, .12), "SystemFillColorAttentionBackgroundBrush");
        Set(accent, "SystemFillColorAttentionBrush");
        themed["SolidBackgroundFillColorBase"] = bg;
        themed["SystemAccentColor"] = accent;
        themed["SystemAccentColorLight1"] = soft;
        themed["SystemAccentColorLight2"] = soft;
        themed["SystemAccentColorLight3"] = soft;
        themed["SystemAccentColorDark1"] = Palette.Parse(palette.AccentAlt);
        themed["SystemAccentColorDark2"] = Palette.Parse(palette.AccentAlt);
        themed["SystemAccentColorDark3"] = Palette.Parse(palette.AccentDeep);
    }

    /// <summary>Reads a live theme JSON file (matugen flat map or pywal special/colors format) from <paramref name="path"/>.</summary>
    public static Palette? LoadLiveFilePalette(string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) return null;
        try
        {
            using var doc = JsonDocument.Parse(File.ReadAllText(path));
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return null;

            string? Pick(JsonElement obj, params string[] keys)
            {
                foreach (var k in keys)
                    if (obj.TryGetProperty(k, out var el) && el.ValueKind == JsonValueKind.String
                        && ThemeEditor.Normalize(el.GetString() ?? "") is { } hex)
                        return hex;
                return null;
            }

            if (root.TryGetProperty("special", out var special) && special.ValueKind == JsonValueKind.Object
                && root.TryGetProperty("colors", out var pywalColors) && pywalColors.ValueKind == JsonValueKind.Object)
            {
                var bg = Pick(special, "background") ?? "#0f0f17";
                var fg = Pick(special, "foreground") ?? "#ffffff";
                var accent = Pick(pywalColors, "color4", "color1", "color2", "color6") ?? "#d9842f";
                var dark = Palette.Luminance(Palette.Parse(bg)) < 0.179;
                return Palette.FromAccent("live", Palette.Parse(accent), dark) with { Bg = bg, Text = fg };
            }

            var flatBg = Pick(root, "bg", "background", "surface");
            var flatAccent = Pick(root, "accent", "primary", "color4", "color1");
            if (flatAccent is not null)
            {
                var dark = flatBg is null || Palette.Luminance(Palette.Parse(flatBg)) < 0.179;
                var built = Palette.FromAccent("live", Palette.Parse(flatAccent), dark);
                return built with
                {
                    Bg = flatBg ?? built.Bg,
                    Raised = Pick(root, "raised", "surface_container", "surface_variant") ?? built.Raised,
                    Text = Pick(root, "text", "on_background", "on_surface", "foreground") ?? built.Text,
                    TextMuted = Pick(root, "text-muted", "on_surface_variant") ?? built.TextMuted,
                };
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
        }
        return null;
    }

    /// <summary>Extracts a dominant, vibrant, AA-safe accent color from cover art via 4-bit quantized RGB buckets.</summary>
    public static async Task<Palette?> ExtractTrackPaletteAsync(TrackInfo? track, string mode, CancellationToken token)
    {
        if (track?.Artwork is null || !Session.Daemon.Connected) return null;
        try
        {
            using var response = Session.Daemon.Api.GetArtwork(new ArtworkRequest { Track = track.Key, Hq = false }, cancellationToken: token);
            using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(token))
            {
                if (stream.Size + (ulong)chunk.Data.Length > 4 * 1024 * 1024) return null;
                await stream.WriteAsync(System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions.AsBuffer(chunk.Data.ToByteArray()));
            }
            if (stream.Size == 0) return null;
            stream.Seek(0);
            var decoder = await global::Windows.Graphics.Imaging.BitmapDecoder.CreateAsync(stream);
            var transform = new global::Windows.Graphics.Imaging.BitmapTransform { ScaledWidth = 32, ScaledHeight = 32 };
            var pixels = (await decoder.GetPixelDataAsync(
                global::Windows.Graphics.Imaging.BitmapPixelFormat.Rgba8,
                global::Windows.Graphics.Imaging.BitmapAlphaMode.Ignore,
                transform,
                global::Windows.Graphics.Imaging.ExifOrientationMode.IgnoreExifOrientation,
                global::Windows.Graphics.Imaging.ColorManagementMode.DoNotColorManage)).DetachPixelData();

            var buckets = new Dictionary<int, (int Count, long R, long G, long B)>();
            for (var i = 0; i + 3 < pixels.Length; i += 4)
            {
                var r = pixels[i];
                var g = pixels[i + 1];
                var b = pixels[i + 2];
                var bucket = ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4);
                if (buckets.TryGetValue(bucket, out var entry))
                    buckets[bucket] = (entry.Count + 1, entry.R + r, entry.G + g, entry.B + b);
                else
                    buckets[bucket] = (1, r, g, b);
            }

            Color best = Color.FromArgb(255, 217, 132, 47);
            double bestScore = -1;
            foreach (var (_, (count, sr, sg, sb)) in buckets)
            {
                var r = (byte)(sr / count);
                var g = (byte)(sg / count);
                var b = (byte)(sb / count);
                var max = Math.Max(r, Math.Max(g, b));
                var min = Math.Min(r, Math.Min(g, b));
                if (max < 48) continue;
                var sat = (max - min) / (double)max;
                var lum = RelativeLuminance(Color.FromArgb(255, r, g, b));
                if (lum < 0.04 || lum > 0.85) continue;
                var weight = Math.Log2(count + 1);
                var score = sat * weight * (1.0 - Math.Abs(lum - 0.35));
                if (score > bestScore)
                {
                    bestScore = score;
                    best = Color.FromArgb(255, r, g, b);
                }
            }
            return Palette.FromAccent(mode, best, dark: true);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException or System.Runtime.InteropServices.COMException)
        {
            return null;
        }
    }
}
