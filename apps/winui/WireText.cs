using System.Globalization;
using Kopuz.V1;

namespace Kopuz;

internal static partial class WireText
{
    private static readonly Lazy<Dictionary<string, string>> English = new(() => ReadLocale("en"));
    private static readonly Dictionary<string, Dictionary<string, string>> Cache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly HashSet<string> RtlLocales = new(StringComparer.OrdinalIgnoreCase) { "ar", "he" };

    public static readonly (string Code, string Label)[] AvailableLocales =
    [
        ("auto", "Auto (system language)"),
        ("ar", "العربية (ar)"),
        ("de", "Deutsch (de)"),
        ("en", "English (en)"),
        ("es", "Español (es)"),
        ("fil", "Filipino (fil)"),
        ("fr", "Français (fr)"),
        ("gr", "Ελληνικά (gr)"),
        ("he", "עברית (he)"),
        ("hu", "Magyar (hu)"),
        ("id", "Bahasa Indonesia (id)"),
        ("it", "Italiano (it)"),
        ("ja", "日本語 (ja)"),
        ("ko", "한국어 (ko)"),
        ("ml", "മലയാളം (ml)"),
        ("nl", "Nederlands (nl)"),
        ("pl", "Polski (pl)"),
        ("pt-BR", "Português (Brasil)"),
        ("pt-PT", "Português (Portugal)"),
        ("ro", "Română (ro)"),
        ("ru", "Русский (ru)"),
        ("sv", "Svenska (sv)"),
        ("ta", "தமிழ் (ta)"),
        ("tok", "toki pona (tok)"),
        ("tok-SP", "toki pona (sitelen pona)"),
        ("tr", "Türkçe (tr)"),
        ("uk", "Українська (uk)"),
        ("vi-VN", "Tiếng Việt (vi-VN)"),
        ("zh-CN", "简体中文 (zh-CN)"),
    ];

    public static string ActiveLocale { get; private set; } = "en";

    public static bool IsRtl => RtlLocales.Contains(ActiveLocale);

    internal static void ApplyLanguage(string? configured)
    {
        var resolved = ResolveLocale(configured);
        ActiveLocale = resolved;
    }

    private static string ResolveLocale(string? configured)
    {
        var raw = string.IsNullOrWhiteSpace(configured) || configured.Equals("auto", StringComparison.OrdinalIgnoreCase)
            ? CultureInfo.CurrentUICulture.Name
            : configured.Trim();
        if (raw.Equals("el", StringComparison.OrdinalIgnoreCase)) raw = "gr";
        if (HasLocale(raw)) return raw;
        var dash = raw.IndexOf('-');
        if (dash > 0)
        {
            var baseLang = raw[..dash];
            // Greek ships as `gr`, a country code, as the shared resolver maps it.
            if (baseLang.Equals("el", StringComparison.OrdinalIgnoreCase)) baseLang = "gr";
            if (HasLocale(baseLang)) return baseLang;
        }
        return "en";
    }

    private static bool HasLocale(string code) =>
        typeof(WireText).Assembly.GetManifestResourceInfo($"Kopuz.locales.{code}.ftl") is not null;

    private static Dictionary<string, string> Current()
    {
        if (ActiveLocale.Equals("en", StringComparison.OrdinalIgnoreCase)) return English.Value;
        if (!Cache.TryGetValue(ActiveLocale, out var dict))
        {
            dict = ReadLocale(ActiveLocale);
            Cache[ActiveLocale] = dict;
        }
        return dict;
    }

    internal static string Render(Text? text, string fallback = "")
    {
        if (text is null || text.Value.Length == 0) return fallback;
        if (text.Kind != TextKind.Key) return text.Value;
        return Lookup(text.Value) ?? (fallback.Length > 0 ? fallback : text.Value.Replace('_', ' '));
    }

    /// <summary>The localized text for a bare key the daemon passes as a plain string, else the string itself.</summary>
    internal static string Key(string value) =>
        value.Length > 0 && !value.Contains(' ') ? Lookup(value) ?? value : value;

    private static string? Lookup(string key) =>
        Current().GetValueOrDefault(key) ?? English.Value.GetValueOrDefault(key);

    private static Dictionary<string, string> ReadLocale(string code)
    {
        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        using var stream = typeof(WireText).Assembly.GetManifestResourceStream($"Kopuz.locales.{code}.ftl");
        if (stream is null) return values;
        using var reader = new StreamReader(stream);
        while (reader.ReadLine() is { } line)
        {
            if (string.IsNullOrEmpty(line) || !char.IsLetter(line[0])) continue;
            var separator = line.IndexOf(" = ", StringComparison.Ordinal);
            if (separator < 1) continue;
            var value = line[(separator + 3)..].Trim();
            var key = line[..separator];
            if (value.Length > 0 && (!value.Contains('{') || key is "sleep_timer_minutes" or "sleep_timer_left" or "switch_to_source" or "hub_continue_with" or "no_results_found"))
                values.TryAdd(key, value);
        }
        return values;
    }
}
