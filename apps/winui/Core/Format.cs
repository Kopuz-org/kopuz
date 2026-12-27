namespace Kopuz;

internal static class Format
{
    public static string Duration(ulong milliseconds)
    {
        var seconds = (milliseconds + 500) / 1000;
        return seconds >= 3600
            ? $"{seconds / 3600}:{seconds / 60 % 60:00}:{seconds % 60:00}"
            : $"{seconds / 60}:{seconds % 60:00}";
    }

    /// <summary>"1 hr 12 min", the way an album header totals its length.</summary>
    public static string Length(ulong milliseconds)
    {
        var minutes = (milliseconds + 30_000) / 60_000;
        var min = WireText.T("min");
        var hr = WireText.T("hr");
        if (minutes < 60) return $"{minutes} {min}";
        return minutes % 60 == 0 ? $"{minutes / 60} {hr}" : $"{minutes / 60} {hr} {minutes % 60} {min}";
    }

    public static string Count(long count, string one, string? many = null)
    {
        // A category and a number avoid applying English plural rules to translated nouns.
        var category = one switch
        {
            "song" or "track" => "Songs",
            "album" => "Albums",
            "artist" => "Artists",
            "genre" => "Genres",
            "playlist" => "Playlists",
            _ => null,
        };
        if (UiText.Active && category is not null)
        {
            var label = WireText.T(category);
            if (label != category) return $"{label}: {count:N0}";
        }
        return count == 1 ? $"1 {one}" : $"{count:N0} {many ?? one + "s"}";
    }

    public static string Join(params string?[] parts) =>
        string.Join(" · ", parts.Where(part => !string.IsNullOrWhiteSpace(part)));

    public static string Greeting()
    {
        var hour = DateTime.Now.Hour;
        return WireText.T(hour switch
        {
            < 5 => "Good night",
            < 12 => "Good morning",
            < 18 => "Good afternoon",
            _ => "Good evening",
        });
    }
}
