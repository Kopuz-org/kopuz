using System.Windows.Input;
using H.NotifyIcon;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Kopuz;

/// <summary>The notification-area icon that keeps Kopuz playing after its window closes, when the settings ask for it.</summary>
internal sealed class Tray : IDisposable
{
#if KOPUZ_NIGHTLY
    private static readonly Guid ChannelGuid = new("D3B8D4F5-5C8C-4F0F-96E1-6C7F9C1B0202");
#else
    private static readonly Guid ChannelGuid = new("D3B8D4F5-5C8C-4F0F-96E1-6C7F9C1B0101");
#endif

    private static Tray? _active;
    private readonly TaskbarIcon _icon;
    private readonly MenuFlyout _menu;
    private readonly MenuFlyoutItem _showItem;
    private readonly MenuFlyoutItem _prevItem;
    private readonly MenuFlyoutItem _toggleItem;
    private readonly MenuFlyoutItem _nextItem;
    private readonly MenuFlyoutItem _quitItem;
    private bool _disposed;

    public Tray(Action show, Action previous, Action toggle, Action next, Action quit)
    {
        _menu = new MenuFlyout();
        _showItem = new MenuFlyoutItem { Text = WireText.T("Show Kopuz"), Command = new Command(show) };
        _prevItem = new MenuFlyoutItem { Text = WireText.T("Previous song"), Command = new Command(previous) };
        _toggleItem = new MenuFlyoutItem { Text = WireText.T("Play"), Command = new Command(toggle) };
        _nextItem = new MenuFlyoutItem { Text = WireText.T("Next song"), Command = new Command(next) };
        _quitItem = new MenuFlyoutItem { Text = WireText.T("Quit Kopuz"), Command = new Command(quit) };

        _menu.Items.Add(_showItem);
        _menu.Items.Add(new MenuFlyoutSeparator());
        _menu.Items.Add(_prevItem);
        _menu.Items.Add(_toggleItem);
        _menu.Items.Add(_nextItem);
        _menu.Items.Add(new MenuFlyoutSeparator());
        _menu.Items.Add(_quitItem);

        _icon = new TaskbarIcon
        {
            Id = ChannelGuid,
            ToolTipText = App.AppTitleName,
            IconSource = new BitmapImage(new Uri(Path.Combine(AppContext.BaseDirectory, "Kopuz.ico"))),
            ContextMenuMode = ContextMenuMode.PopupMenu,
            ContextFlyout = _menu,
            LeftClickCommand = new Command(show),
            NoLeftClickDelay = true,
        };
        // Keep efficiency mode off so playback timers and pipe events are not throttled when minimized to tray.
        _icon.ForceCreate(enablesEfficiencyMode: false);
        _active = this;
    }

    public void Refresh(bool playing, bool canTransport, string? trackSummary, ElementTheme theme)
    {
        if (_disposed) return;
        _showItem.Text = WireText.T("Show Kopuz");
        _prevItem.Text = WireText.T("Previous song");
        _toggleItem.Text = WireText.T(playing ? "Pause" : "Play");
        _nextItem.Text = WireText.T("Next song");
        _quitItem.Text = WireText.T("Quit Kopuz");
        _prevItem.IsEnabled = _toggleItem.IsEnabled = _nextItem.IsEnabled = canTransport;
        var tip = string.IsNullOrWhiteSpace(trackSummary) ? App.AppTitleName : $"{App.AppTitleName} — {trackSummary}";
        _icon.ToolTipText = tip.Length > 120 ? tip[..119] + "…" : tip;
        if (_menu.MenuFlyoutPresenterStyle is null)
        {
            // Apply current window theme to popup menu items where supported.
            foreach (var item in _menu.Items)
                if (item is FrameworkElement fe) fe.RequestedTheme = theme;
        }
    }

    public static void CleanupBestEffort()
    {
        try
        {
            Interlocked.Exchange(ref _active, null)?.Dispose();
        }
        catch
        {
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        if (ReferenceEquals(_active, this)) _active = null;
        _icon.Dispose();
    }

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
