using Kopuz.V1;

namespace Kopuz;

internal static class WireText
{
    private static readonly Lazy<Dictionary<string, string>> English = new(ReadEnglish);

    internal static string Render(Text? text, string fallback = "")
    {
        if (text is null || text.Value.Length == 0) return fallback;
        if (text.Kind != TextKind.Key) return text.Value;
        return English.Value.GetValueOrDefault(text.Value) ?? (fallback.Length > 0 ? fallback : text.Value.Replace('_', ' '));
    }

    /// <summary>The English for a bare key the daemon passes as a plain string (station descriptions), else the string itself.</summary>
    internal static string Key(string value) =>
        value.Length > 0 && !value.Contains(' ') ? English.Value.GetValueOrDefault(value) ?? value : value;

    private static Dictionary<string, string> ReadEnglish()
    {
        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        using var stream = typeof(WireText).Assembly.GetManifestResourceStream("Kopuz.en.ftl");
        if (stream is null) return values;
        using var reader = new StreamReader(stream);
        while (reader.ReadLine() is { } line)
        {
            if (string.IsNullOrEmpty(line) || !char.IsLetter(line[0])) continue;
            var separator = line.IndexOf(" = ", StringComparison.Ordinal);
            if (separator < 1) continue;
            var value = line[(separator + 3)..].Trim();
            if (value.Length > 0 && !value.Contains('{')) values.TryAdd(line[..separator], value);
        }
        return values;
    }
}
