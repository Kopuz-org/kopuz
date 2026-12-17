using Kopuz.Controls;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private bool _firstRunChecked;
    private FirstRun? _firstRun;

    /// <summary>Once per launch, after kopuzd answers: setup over the window if it was never done for this app.</summary>
    private async Task CheckFirstRunAsync()
    {
        if (_firstRunChecked) return;
        _firstRunChecked = true;
        if (Extras.PendingLink is { } link)
        {
            Extras.PendingLink = null;
            _ = Extras.OpenListenLinkAsync(link);
        }
        if (await FirstRun.NeededAsync()) ShowFirstRun();
    }

    /// <summary>Shows the window from the tray or the taskbar and puts it in front, for a second launch.</summary>
    internal void BringToFront()
    {
        if (_closed) return;
        AppWindow.Show();
        if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter { State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized } presenter) presenter.Restore();
        Activate();
    }

    /// <summary>Opens setup from its first step; Settings uses it to run it again.</summary>
    internal void ShowFirstRun()
    {
        if (_closed || _firstRun is not null) return;
        _firstRun = new FirstRun(() =>
        {
            Root.Children.Remove(_firstRun);
            _firstRun = null;
            _ = Session.RefreshAsync();
            Navigate(typeof(Pages.HomePage));
        });
        Grid.SetRowSpan(_firstRun, Math.Max(1, Root.RowDefinitions.Count));
        Grid.SetColumnSpan(_firstRun, Math.Max(1, Root.ColumnDefinitions.Count));
        Root.Children.Add(_firstRun);
    }
}
