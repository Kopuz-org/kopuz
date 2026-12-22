using System.Globalization;
using System.Text;
using Kopuz.V1;

namespace Kopuz;

internal static partial class WireText
{
    private static readonly Lazy<Dictionary<string, string>> English = new(() => ReadLocale("en"));
    private static readonly Dictionary<string, Dictionary<string, string>> Cache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly HashSet<string> RtlLocales = new(StringComparer.OrdinalIgnoreCase) { "ar", "he" };
    private static readonly Dictionary<string, string> ResourceLocaleMap = BuildResourceLocaleMap();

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

    private static Dictionary<string, string> BuildResourceLocaleMap()
    {
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        const string prefix = "Kopuz.locales.";
        const string suffix = ".ftl";
        foreach (var name in typeof(WireText).Assembly.GetManifestResourceNames())
        {
            if (name.StartsWith(prefix, StringComparison.Ordinal) && name.EndsWith(suffix, StringComparison.Ordinal))
            {
                var code = name[prefix.Length..^suffix.Length];
                map[code] = code;
            }
        }
        return map;
    }

    internal static void ApplyLanguage(string? configured)
    {
        var resolved = ResolveLocale(configured);
        ActiveLocale = resolved;
        try
        {
            var cultureCode = resolved switch
            {
                "gr" => "el",
                "tok" or "tok-SP" => "en",
                _ => resolved,
            };
            var culture = CultureInfo.GetCultureInfo(cultureCode);
            CultureInfo.CurrentUICulture = culture;
            CultureInfo.CurrentCulture = culture;
        }
        catch (CultureNotFoundException)
        {
        }
    }

    private static string ResolveLocale(string? configured)
    {
        var raw = string.IsNullOrWhiteSpace(configured) || configured.Equals("auto", StringComparison.OrdinalIgnoreCase)
            ? CultureInfo.CurrentUICulture.Name
            : configured.Trim();
        raw = raw.Replace('_', '-');

        if (raw.StartsWith("zh-Hans", StringComparison.OrdinalIgnoreCase) || raw.Equals("zh-SG", StringComparison.OrdinalIgnoreCase) || raw.Equals("zh", StringComparison.OrdinalIgnoreCase))
            raw = "zh-CN";
        else if (raw.Equals("el", StringComparison.OrdinalIgnoreCase) || raw.StartsWith("el-", StringComparison.OrdinalIgnoreCase))
            raw = "gr";
        else if (raw.Equals("pt", StringComparison.OrdinalIgnoreCase))
            raw = "pt-PT";
        else if (raw.Equals("vi", StringComparison.OrdinalIgnoreCase))
            raw = "vi-VN";
        else if (raw.Equals("tl", StringComparison.OrdinalIgnoreCase) || raw.StartsWith("tl-", StringComparison.OrdinalIgnoreCase))
            raw = "fil";

        if (ResourceLocaleMap.TryGetValue(raw, out var exact)) return exact;
        var dash = raw.IndexOf('-');
        if (dash > 0)
        {
            var baseLang = raw[..dash];
            if (baseLang.Equals("el", StringComparison.OrdinalIgnoreCase)) baseLang = "gr";
            else if (baseLang.Equals("pt", StringComparison.OrdinalIgnoreCase)) baseLang = "pt-PT";
            else if (baseLang.Equals("vi", StringComparison.OrdinalIgnoreCase)) baseLang = "vi-VN";
            else if (baseLang.Equals("tl", StringComparison.OrdinalIgnoreCase)) baseLang = "fil";
            if (ResourceLocaleMap.TryGetValue(baseLang, out var matched)) return matched;
        }
        return "en";
    }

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

    private static Dictionary<string, string> ReadLocale(string code) =>
        ParseFtlResource($"Kopuz.locales.{code}.ftl");

    /// <summary>
    /// Parses a Fluent .ftl resource including multiline continuations, terms, and basic plural/select blocks.
    /// </summary>
    private static Dictionary<string, string> ParseFtlResource(string resource)
    {
        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        using var stream = typeof(WireText).Assembly.GetManifestResourceStream(resource);
        if (stream is null) return values;
        using var reader = new StreamReader(stream);

        string? currentKey = null;
        var currentValue = new StringBuilder();

        void Flush()
        {
            if (currentKey is null) return;
            var raw = currentValue.ToString().Trim();
            if (raw.Length > 0)
            {
                raw = raw.Replace("{\"{\"}", "{").Replace("{\"}\"}", "}");
                values.TryAdd(currentKey, raw);
            }
            currentKey = null;
            currentValue.Clear();
        }

        while (reader.ReadLine() is { } line)
        {
            if (line.Length == 0 || line[0] == '#')
            {
                if (line.Length == 0) Flush();
                continue;
            }
            if ((line[0] == ' ' || line[0] == '\t') && currentKey is not null)
            {
                if (currentValue.Length > 0) currentValue.Append('\n');
                currentValue.Append(line.Trim());
                continue;
            }
            Flush();
            if (!char.IsLetter(line[0]) && line[0] != '-') continue;
            var eq = line.IndexOf('=');
            if (eq < 1) continue;
            currentKey = line[..eq].Trim();
            var rest = line[(eq + 1)..].Trim();
            if (rest.Length > 0) currentValue.Append(rest);
        }
        Flush();
        return values;
    }
}
