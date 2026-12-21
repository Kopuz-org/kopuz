using Kopuz.Controls;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml;

namespace Kopuz;

public sealed partial class MainWindow
{
    private bool _firstRunChecked;
    private bool _firstRunChecking;
    private FirstRun? _firstRun;

    /// <summary>Once per launch, after kopuzd answers: setup over the window if it was never done for this app.</summary>
    private async Task CheckFirstRunAsync()
    {
        if (_firstRunChecked || _firstRunChecking) return;
        _firstRunChecking = true;
        try
        {
            _ = Extras.DrainListenLinksAsync();
            await Session.RefreshAsync();
            var needed = await FirstRun.NeededAsync();
            if (needed is null) return;
            _firstRunChecked = true;
            if (needed.Value) ShowFirstRun();
        }
        finally
        {
            _firstRunChecking = false;
        }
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
        // Below the title bar, which keeps the app's name and the caption buttons; search and the source picker wait.
        var hidden = new (UIElement Element, Visibility Was)[] { (SearchBox, SearchBox.Visibility) };
        foreach (var (element, _) in hidden) element.Visibility = Visibility.Collapsed;
        SourceButton.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Collapsed;
        _firstRun = new FirstRun(() =>
        {
            Root.Children.Remove(_firstRun);
            _firstRun = null;
            foreach (var (element, was) in hidden) element.Visibility = was;
            ApplyShell();
            BackButton.Visibility = _look == Look.Kopuz ? Visibility.Collapsed : Visibility.Visible;
            ApplyLayout();
            _ = Session.RefreshAsync();
            Navigate(typeof(Pages.HomePage));
        });
        Grid.SetRow(_firstRun, 1);
        Grid.SetRowSpan(_firstRun, Math.Max(1, Root.RowDefinitions.Count - 1));
        Grid.SetColumnSpan(_firstRun, Math.Max(1, Root.ColumnDefinitions.Count));
        Root.Children.Add(_firstRun);
    }
}
