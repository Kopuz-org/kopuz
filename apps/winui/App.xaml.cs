using Microsoft.UI.Xaml;

namespace Kopuz;

public partial class App : Application
{
#if KOPUZ_NIGHTLY
    internal const string Channel = "kopuz-nightly";
#else
    internal const string Channel = "kopuz";
#endif
    internal static string DataPath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Channel);
    internal static string SettingsPath => Path.Combine(DataPath, "WinUI");

    private Window? _window;

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, args) => Log(args.Exception);
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            _window = new MainWindow();
            _window.Activate();
        }
        catch (Exception error)
        {
            Log(error);
            throw;
        }
    }

    /// <summary>Keeps the last crash where it can be found, since an unpackaged app has no other trace of it.</summary>
    private static void Log(Exception error)
    {
        try
        {
            var directory = SettingsPath;
            Directory.CreateDirectory(directory);
            File.WriteAllText(Path.Combine(directory, "crash.log"), $"{DateTime.Now:O}\n{error}\n");
        }
        catch (Exception logError) when (logError is IOException or UnauthorizedAccessException)
        {
        }
    }
}
