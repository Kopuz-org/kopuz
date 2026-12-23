namespace Kopuz;

/// <summary>Keep the last window events on disk even if a native failure bypasses managed exception handlers.</summary>
internal static class WindowLog
{
    private static readonly object Gate = new();
    private static readonly string DirectoryPath = Path.Combine(App.DataPath, "logs");
    private static readonly string FilePath = Path.Combine(DirectoryPath, "winui.log");
    private static readonly bool Enabled = Environment.GetEnvironmentVariable("KOPUZ_WINDOW_LOG") switch
    {
        "1" => true,
        "0" => false,
        _ => App.Channel == "kopuz-nightly",
    };

    public static bool IsEnabled => Enabled;

    public static void Write(string message)
    {
        if (!Enabled) return;
        try
        {
            lock (Gate)
            {
                Directory.CreateDirectory(DirectoryPath);
                if (new FileInfo(FilePath) is { Exists: true, Length: >= 512 * 1024 })
                    File.Move(FilePath, Path.Combine(DirectoryPath, "winui.previous.log"), overwrite: true);
                File.AppendAllText(FilePath,
                    $"{DateTime.UtcNow:O} pid={Environment.ProcessId} tid={Environment.CurrentManagedThreadId} {message}{Environment.NewLine}");
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            System.Diagnostics.Debug.WriteLine(error);
        }
    }
}
