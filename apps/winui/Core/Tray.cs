using System.Windows.Input;
using H.NotifyIcon;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Kopuz;

/// <summary>The notification-area icon that keeps Kopuz playing after its window closes, when the settings ask for it.</summary>
internal sealed class Tray : IDisposable
{
    private readonly TaskbarIcon _icon;

    public Tray(Action show, Action toggle, Action next, Action quit)
    {
        var menu = new MenuFlyout();
        void Add(string text, Action run)
        {
            var item = new MenuFlyoutItem { Text = text, Command = new Command(run) };
            menu.Items.Add(item);
        }
        Add("Show Kopuz", show);
        Add("Play or pause", toggle);
        Add("Next", next);
        menu.Items.Add(new MenuFlyoutSeparator());
        Add("Quit Kopuz", quit);
        _icon = new TaskbarIcon
        {
            ToolTipText = "Kopuz",
            IconSource = new BitmapImage(new Uri(Path.Combine(AppContext.BaseDirectory, "Kopuz.ico"))),
            ContextMenuMode = ContextMenuMode.PopupMenu,
            ContextFlyout = menu,
            LeftClickCommand = new Command(show),
            NoLeftClickDelay = true,
        };
        _icon.ForceCreate();
    }

    public void Dispose() => _icon.Dispose();

    private sealed class Command(Action run) : ICommand
    {
        public event EventHandler? CanExecuteChanged
        {
            add { }
            remove { }
        }

        public bool CanExecute(object? parameter) => true;

        public void Execute(object? parameter) => run();
    }
}
