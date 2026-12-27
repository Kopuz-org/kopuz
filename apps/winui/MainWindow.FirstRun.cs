using System.Runtime.InteropServices;
using Grpc.Core;
using Kopuz.Controls;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private bool _firstRunChecked;
    private bool _firstRunChecking;
    private bool _logConsentChecked;
    private bool _logConsentChecking;
    private FirstRun? _firstRun;
    private bool _snowPending;
    private Snowfall? _snowfall;

    /// <summary>Once per launch, after kopuzd answers: setup over the window if it was never done for this app.</summary>
    private async Task CheckFirstRunAsync()
    {
        if (_firstRunChecked)
        {
            await CheckLogCollectionConsentAsync();
            return;
        }
        if (_firstRunChecking) return;
        _firstRunChecking = true;
        try
        {
            await Session.RefreshAsync();
            var needed = await FirstRun.NeededAsync();
            if (needed is null) return;
            _firstRunChecked = true;
            if (needed.Value) ShowFirstRun(revisit: false);
            else
            {
                LetItSnow();
                await CheckLogCollectionConsentAsync();
            }
        }
        catch (Exception error) when (error is OperationCanceledException or ObjectDisposedException)
        {
        }
        finally
        {
            _firstRunChecking = false;
        }
    }

    /// <summary>Once per launch, after any setup: snow over the page and the player, under dialogs and notices.</summary>
    private void LetItSnow()
    {
        // The first settings can arrive after setup is out of the way; OnSessionConfigChanged asks again then.
        _snowPending = Session.Config is null;
        if (_closed || _snowPending || !ChristmasSnow.Festive(DateTime.Now) || !Snowfall.Wanted) return;
        _snowfall = new Snowfall(AppWindow, Root, EndSnow);
        Grid.SetRowSpan(_snowfall, Root.RowDefinitions.Count);
        Canvas.SetZIndex(_snowfall, 4);
        Root.Children.Add(_snowfall);
    }

    private void EndSnow()
    {
        if (_snowfall is null) return;
        Root.Children.Remove(_snowfall);
        _snowfall = null;
    }

    /// <summary>Once per launch after onboarding: prompt for optional log collection if no choice has been saved yet.</summary>
    private async Task CheckLogCollectionConsentAsync()
    {
        if (_closed || _firstRun is not null || _logConsentChecked || _logConsentChecking) return;
        if (Root.XamlRoot is null) return;
        _logConsentChecking = true;
        try
        {
            var view = await Session.Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: Session.Lifetime);
            if (_closed || _firstRun is not null || view.Config is not { } cfg) return;
            if (cfg.HasLogCollectionEnabled || view.Locks.Any(entry => entry.Key == SettingKey.LogCollectionEnabled))
            {
                _logConsentChecked = true;
                return;
            }
            var body = new TextBlock { Text = WireText.Key("log_collection_prompt_body"), TextWrapping = TextWrapping.Wrap };
            var dialog = Dialogs.Create(WireText.Key("log_collection_prompt_title"), body, WireText.Key("log_collection_enable"), "");
            dialog.SecondaryButtonText = WireText.Key("log_collection_keep_disabled");
            dialog.DefaultButton = ContentDialogButton.Secondary;
            var result = await Dialogs.ShowAsync(dialog);
            if (result == ContentDialogResult.Primary)
            {
                _logConsentChecked = true;
                await Session.Edit(new ConfigEdit { LogCollectionEnabled = new OptionalBool { Value = true } });
            }
            else if (result == ContentDialogResult.Secondary)
            {
                _logConsentChecked = true;
                await Session.Edit(new ConfigEdit { LogCollectionEnabled = new OptionalBool { Value = false } });
            }
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException or COMException)
        {
        }
        finally
        {
            _logConsentChecking = false;
        }
    }

    /// <summary>Shows the window from the tray or the taskbar and puts it in front, for a second launch.</summary>
    internal void BringToFront()
    {
        if (_closed) return;
        AppWindow.Show();
        if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter { State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized } presenter)
            presenter.Restore();
        try { SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)); }
        catch { }
        Activate();
    }

    /// <summary>Opens setup from its first step; Settings uses it to run it again.</summary>
    internal void ShowFirstRun(bool revisit = true)
    {
        if (_closed || _firstRun is not null) return;
        EndSnow();
        var hidden = new (UIElement Element, Visibility Was)[] { (SearchBox, SearchBox.Visibility) };
        foreach (var (element, _) in hidden) element.Visibility = Visibility.Collapsed;
        SourceButton.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Collapsed;
        Nav.IsEnabled = false;
        Player.IsEnabled = false;
        _firstRun = new FirstRun(() =>
        {
            Root.Children.Remove(_firstRun);
            _firstRun = null;
            Nav.IsEnabled = true;
            Player.IsEnabled = true;
            foreach (var (element, was) in hidden) element.Visibility = was;
            ApplyShell();
            BackButton.Visibility = _look == Look.Kopuz ? Visibility.Collapsed : Visibility.Visible;
            ApplyLayout();
            UpdateDragRegions();
            _ = Session.RefreshAsync();
            if (!revisit)
            {
                Navigate(typeof(Pages.HomePage));
                LetItSnow();
            }
            // Do not immediately re-prompt log collection right after the user saw or skipped Privacy step.
            _logConsentChecked = true;
            Nav.Focus(FocusState.Programmatic);
        }, revisit);
        Grid.SetRow(_firstRun, 1);
        Grid.SetRowSpan(_firstRun, Math.Max(1, Root.RowDefinitions.Count - 1));
        Grid.SetColumnSpan(_firstRun, Math.Max(1, Root.ColumnDefinitions.Count));
        Root.Children.Add(_firstRun);
        UpdateDragRegions();
    }
}
