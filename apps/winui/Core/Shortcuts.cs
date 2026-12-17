using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Kopuz;

/// <summary>One key combination: a key and its modifiers, written the way Windows menus write them.</summary>
internal readonly record struct KeyChord(VirtualKey Key, VirtualKeyModifiers Modifiers)
{
    public override string ToString()
    {
        var parts = new List<string>();
        if (Modifiers.HasFlag(VirtualKeyModifiers.Control)) parts.Add("Ctrl");
        if (Modifiers.HasFlag(VirtualKeyModifiers.Menu)) parts.Add("Alt");
        if (Modifiers.HasFlag(VirtualKeyModifiers.Shift)) parts.Add("Shift");
        if (Modifiers.HasFlag(VirtualKeyModifiers.Windows)) parts.Add("Win");
        parts.Add(KeyName(Key));
        return string.Join("+", parts);
    }

    public static string KeyName(VirtualKey key) => key switch
    {
        VirtualKey.Left => "Left", VirtualKey.Right => "Right", VirtualKey.Up => "Up", VirtualKey.Down => "Down",
        VirtualKey.Space => "Space", VirtualKey.Enter => "Enter", VirtualKey.Escape => "Esc",
        (VirtualKey)0xBF => "/", (VirtualKey)0xBC => ",", (VirtualKey)0xBE => ".", (VirtualKey)0xBB => "=", (VirtualKey)0xBD => "-",
        >= VirtualKey.Number0 and <= VirtualKey.Number9 => ((int)key - (int)VirtualKey.Number0).ToString(),
        _ => key.ToString(),
    };

    public string Save() => $"{(int)Modifiers}:{(int)Key}";

    public static KeyChord? Parse(string? saved)
    {
        var parts = saved?.Split(':');
        return parts is { Length: 2 } && int.TryParse(parts[0], out var modifiers) && int.TryParse(parts[1], out var key)
            ? new KeyChord((VirtualKey)key, (VirtualKeyModifiers)modifiers) : null;
    }
}

/// <summary>A command a key can run: GPUI's shortcut registry, which both the sheet and the window's accelerators read.</summary>
internal sealed record Shortcut(string Id, string Group, string Label, KeyChord Default, Action Run)
{
    public KeyChord? Key { get; set; } = Default;
}

/// <summary>
/// The window's keyboard shortcuts. Each command has a default; changes are saved on this PC and applied as keyboard
/// accelerators on the window, so they work from anywhere that does not use the key itself.
/// </summary>
internal static class Shortcuts
{
    private static readonly string StorePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kopuz", "WinUI", "shortcuts.json");

    private static readonly List<Shortcut> Registered = [];
    private static UIElement? _host;

    public static IReadOnlyList<Shortcut> All => Registered;

    public static event Action? Changed;

    /// <summary>Registers the commands and puts their accelerators on <paramref name="host"/>.</summary>
    public static void Install(UIElement host, IEnumerable<Shortcut> shortcuts)
    {
        _host = host;
        Registered.Clear();
        Registered.AddRange(shortcuts);
        var saved = Load();
        foreach (var shortcut in Registered)
            if (saved.TryGetValue(shortcut.Id, out var value))
                shortcut.Key = value.Length == 0 ? null : KeyChord.Parse(value) ?? shortcut.Default;
        Apply();
    }

    /// <summary>The command already on <paramref name="chord"/>, other than <paramref name="except"/>.</summary>
    public static Shortcut? Using(KeyChord chord, Shortcut? except = null) =>
        Registered.FirstOrDefault(shortcut => shortcut != except && shortcut.Key == chord);

    public static void Set(Shortcut shortcut, KeyChord? chord)
    {
        if (chord is { } taken && Using(taken, shortcut) is { } other) other.Key = null;
        shortcut.Key = chord;
        Save();
        Apply();
    }

    public static void ResetAll()
    {
        foreach (var shortcut in Registered) shortcut.Key = shortcut.Default;
        Save();
        Apply();
    }

    public static string? Text(string id) => Registered.FirstOrDefault(shortcut => shortcut.Id == id)?.Key?.ToString();

    private static void Apply()
    {
        if (_host is null) return;
        _host.KeyboardAccelerators.Clear();
        foreach (var shortcut in Registered)
        {
            if (shortcut.Key is not { } chord) continue;
            var accelerator = new KeyboardAccelerator { Key = chord.Key, Modifiers = chord.Modifiers };
            var run = shortcut.Run;
            accelerator.Invoked += (_, args) =>
            {
                args.Handled = true;
                run();
            };
            _host.KeyboardAccelerators.Add(accelerator);
        }
        Changed?.Invoke();
    }

    private static Dictionary<string, string> Load()
    {
        try { return JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllText(StorePath)) ?? new(); }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException) { return new(); }
    }

    private static void Save()
    {
        // Only what differs from the defaults, so a later default change reaches anyone who never touched that key.
        var changed = Registered.Where(shortcut => shortcut.Key != shortcut.Default)
            .ToDictionary(shortcut => shortcut.Id, shortcut => shortcut.Key?.Save() ?? "");
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(StorePath)!);
            File.WriteAllText(StorePath, JsonSerializer.Serialize(changed));
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Session.Notify("Couldn't save the shortcut on this PC.");
        }
    }
}
