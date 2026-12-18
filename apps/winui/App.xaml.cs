using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Windows.ApplicationModel.Activation;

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
        AppDomain.CurrentDomain.UnhandledException += (_, args) =>
        {
            if (args.ExceptionObject is Exception error) Log(error);
        };
        UnhandledException += (_, args) => Log(args.Exception);
        InitializeComponent();
    }

    protected override async void OnLaunched(Microsoft.UI.Xaml.LaunchActivatedEventArgs args)
    {
        try
        {
            // One window: a second launch, such as a kopuz:// link opened from a browser, goes to the window already open.
            var main = AppInstance.FindOrRegisterForKey(Channel + "-winui");
            if (!main.IsCurrent)
            {
                await main.RedirectActivationToAsync(AppInstance.GetCurrent().GetActivatedEventArgs());
                Exit();
                return;
            }
            WindowLog.Write($"launch {typeof(App).Assembly.GetName().Version}");
            main.Activated += OnRedirected;
            Extras.QueueListenLink(LinkIn(Environment.GetCommandLineArgs().Skip(1)));
            _window = new MainWindow();
            _window.Activate();
            WindowLog.Write("window ready");
        }
        catch (Exception error)
        {
            Log(error);
            throw;
        }
    }

    private void OnRedirected(object? sender, AppActivationArguments activation)
    {
        var link = activation.Data switch
        {
            IProtocolActivatedEventArgs protocol => protocol.Uri?.ToString(),
            ILaunchActivatedEventArgs launch => LinkIn(launch.Arguments.Split(' ', StringSplitOptions.RemoveEmptyEntries)),
            _ => null,
        };
        if (link is not null) Extras.QueueListenLink(link);
        try
        {
            _window?.DispatcherQueue.TryEnqueue(() =>
            {
                if (_window is MainWindow window) window.BringToFront();
                _ = Extras.DrainListenLinksAsync();
            });
        }
        catch (System.Runtime.InteropServices.COMException)
        {
        }
    }

    private static string? LinkIn(IEnumerable<string> arguments) =>
        arguments.Select(argument => argument.Trim('"')).FirstOrDefault(Extras.IsListenLink);

    /// <summary>Keeps the last crash where it can be found, since an unpackaged app has no other trace of it.</summary>
    private static void Log(Exception error)
    {
        try
        {
            WindowLog.Write($"exception {error.GetType().Name} 0x{error.HResult:X8}");
            var directory = App.SettingsPath;
            Directory.CreateDirectory(directory);
            File.WriteAllText(Path.Combine(directory, "crash.log"), $"{DateTime.Now:O}\n{error}\n");
        }
        catch (Exception logError) when (logError is IOException or UnauthorizedAccessException)
        {
        }
    }
}
