using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Microsoft.Windows.AppNotifications;
using Windows.ApplicationModel.Activation;

namespace Kopuz;

public partial class App : Application
{
#if KOPUZ_NIGHTLY
    internal const string Channel = "kopuz-nightly";
    internal const string AppTitleName = "Kopuz Nightly";
    internal const string AppUserModelId = "moe.kopuz.kopuz.winui.nightly";
#else
    internal const string Channel = "kopuz";
    internal const string AppTitleName = "Kopuz";
    internal const string AppUserModelId = "moe.kopuz.kopuz.winui";
#endif
    internal static string DataPath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Channel);
    internal static string SettingsPath => Path.Combine(DataPath, "WinUI");
    internal static string LogsPath => Path.Combine(DataPath, "logs");

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SetCurrentProcessExplicitAppUserModelID(string appID);

    private MainWindow? _window;
    private AppInstance? _mainInstance;

    public App()
    {
        try { _ = SetCurrentProcessExplicitAppUserModelID(AppUserModelId); }
        catch { }

        AppDomain.CurrentDomain.UnhandledException += (_, args) =>
        {
            if (args.ExceptionObject is Exception error) Log(error);
            Tray.CleanupBestEffort();
        };
        AppDomain.CurrentDomain.ProcessExit += (_, _) => Tray.CleanupBestEffort();
        TaskScheduler.UnobservedTaskException += (_, args) =>
        {
            Log(args.Exception);
            args.SetObserved();
        };
        UnhandledException += (_, args) =>
        {
            Log(args.Exception, args.Message);
            Tray.CleanupBestEffort();
        };
        InitializeComponent();
    }

    protected override async void OnLaunched(Microsoft.UI.Xaml.LaunchActivatedEventArgs args)
    {
        try
        {
            var activation = AppInstance.GetCurrent().GetActivatedEventArgs();
            // One window: a second launch, such as a kopuz:// link or toast click, goes to the window already open.
            var main = AppInstance.FindOrRegisterForKey(Channel + "-winui");
            if (!main.IsCurrent)
            {
                await main.RedirectActivationToAsync(activation);
                Exit();
                return;
            }
            _mainInstance = main;
            WindowLog.Write($"launch {typeof(App).Assembly.GetName().Version}");
            main.Activated += OnRedirected;

            var initialLink = ExtractLink(activation) ?? LinkIn(Environment.GetCommandLineArgs().Skip(1));
            if (initialLink is not null) Extras.QueueListenLink(initialLink);

            _window = new MainWindow();
            _window.Closed += (_, _) =>
            {
                if (_mainInstance is not null) _mainInstance.Activated -= OnRedirected;
                _window = null;
            };
            _window.Activate();
            if (activation.Kind == ExtendedActivationKind.AppNotification && activation.Data is AppNotificationActivatedEventArgs toast)
                SongToasts.HandleActivation(toast.Argument);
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
        var link = ExtractLink(activation);
        if (link is not null) Extras.QueueListenLink(link);
        var toastArg = activation.Kind == ExtendedActivationKind.AppNotification && activation.Data is AppNotificationActivatedEventArgs toast
            ? toast.Argument : null;
        try
        {
            var window = _window;
            if (window is null || window.IsClosed) return;
            window.DispatcherQueue.TryEnqueue(() =>
            {
                if (window.IsClosed) return;
                if (toastArg is not null)
                {
                    SongToasts.HandleActivation(toastArg);
                    return;
                }
                if (link is not null) window.ExitMiniPlayerIfOpen();
                window.BringToFront();
                _ = Extras.DrainListenLinksAsync();
            });
        }
        catch (COMException)
        {
        }
    }

    private static string? ExtractLink(AppActivationArguments activation) => activation.Data switch
    {
        IProtocolActivatedEventArgs protocol => protocol.Uri?.ToString(),
        ILaunchActivatedEventArgs launch => LinkIn(SplitArgs(launch.Arguments)),
        _ => null,
    };

    private static IEnumerable<string> SplitArgs(string commandLine)
    {
        var list = new List<string>();
        var current = new System.Text.StringBuilder();
        var inQuotes = false;
        foreach (var ch in commandLine)
        {
            if (ch == '"') { inQuotes = !inQuotes; continue; }
            if (char.IsWhiteSpace(ch) && !inQuotes)
            {
                if (current.Length > 0) { list.Add(current.ToString()); current.Clear(); }
                continue;
            }
            current.Append(ch);
        }
        if (current.Length > 0) list.Add(current.ToString());
        return list;
    }

    private static string? LinkIn(IEnumerable<string> arguments) =>
        arguments.Select(argument => argument.Trim('"')).FirstOrDefault(Extras.IsListenLink);

    /// <summary>Keeps the last crash in the shared logs folder alongside winui.log so "Open folder" includes it.</summary>
    internal static void Log(Exception? error, string? extraMessage = null)
    {
        try
        {
            if (error is not null)
                WindowLog.Write($"exception {error.GetType().Name} 0x{error.HResult:X8}");
            var directory = LogsPath;
            Directory.CreateDirectory(directory);
            var entry = $"{DateTime.UtcNow:O}\n{(string.IsNullOrWhiteSpace(extraMessage) ? "" : extraMessage + "\n")}{error}\n";
            File.WriteAllText(Path.Combine(directory, "crash.log"), entry);
        }
        catch (Exception logError) when (logError is IOException or UnauthorizedAccessException)
        {
        }
    }
}
