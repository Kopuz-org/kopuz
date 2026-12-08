using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private enum Appearance { Windows, Kopuz }
    private enum SetupStep { Welcome, Music, Appearance }

    private static readonly string AppearancePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kopuz", "WinUI", "appearance");

    private Appearance _appearance;
    private bool _firstLaunch;
    private SetupStep _setupStep;

    private static Appearance? ReadAppearance()
    {
        try
        {
            return File.ReadAllText(AppearancePath).Trim() switch
            {
                "windows" => Appearance.Windows,
                "kopuz" => Appearance.Kopuz,
                _ => null,
            };
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    private void OpenSetup(bool firstLaunch)
    {
        _firstLaunch = firstLaunch;
        AppearanceChoices.SelectedIndex = (int)_appearance;
        ShellContent.Visibility = Visibility.Collapsed;
        SetupScreen.Visibility = Visibility.Visible;
        ShowSetupStep(firstLaunch ? SetupStep.Welcome : SetupStep.Appearance);
    }

    private void OnAppearance(object sender, RoutedEventArgs args)
    {
        if (_appearance == Appearance.Windows) Navigate(NavigationRoute("Settings"));
        else OpenSetup(firstLaunch: false);
    }

    private void OnChangeLayout(object sender, RoutedEventArgs args) => OpenSetup(firstLaunch: false);

    private void ShowSetupStep(SetupStep step)
    {
        _setupStep = step;
        SetupWelcome.Visibility = step == SetupStep.Welcome ? Visibility.Visible : Visibility.Collapsed;
        SetupMusic.Visibility = step == SetupStep.Music ? Visibility.Visible : Visibility.Collapsed;
        SetupAppearance.Visibility = step == SetupStep.Appearance ? Visibility.Visible : Visibility.Collapsed;
        SetupBackButton.Visibility = step == SetupStep.Welcome ? Visibility.Collapsed : Visibility.Visible;
        SetupBackButton.Content = _firstLaunch ? "Back" : "Cancel";
        SetupContinueButton.Content = !_firstLaunch ? "Apply" :
            step == SetupStep.Music && _source is null ? "Skip for now" : "Continue";
        SetupScreen.ChangeView(null, 0, null);
        if (step == SetupStep.Appearance && AppearanceChoices.SelectedItem is Control selected)
        {
            selected.Focus(FocusState.Programmatic);
        }
    }

    private void OnSetupBack(object sender, RoutedEventArgs args)
    {
        if (_firstLaunch)
        {
            ShowSetupStep(_setupStep == SetupStep.Appearance ? SetupStep.Music : SetupStep.Welcome);
        }
        else
        {
            CloseSetup();
        }
    }

    private void OnSetupContinue(object sender, RoutedEventArgs args)
    {
        if (_setupStep != SetupStep.Appearance)
        {
            ShowSetupStep(_setupStep == SetupStep.Welcome ? SetupStep.Music : SetupStep.Appearance);
            return;
        }

        var selected = AppearanceChoices.SelectedIndex == (int)Appearance.Kopuz ? Appearance.Kopuz : Appearance.Windows;
        if (selected != _appearance) ApplyAppearance(selected);
        SaveAppearance(selected);
        CloseSetup();
    }

    private void UpdateSetupMusic()
    {
        SetupConfigureSource.Visibility = _source is null ? Visibility.Collapsed : Visibility.Visible;
        SetupAddSource.IsEnabled = Daemon.Connected;
        SetupAddFolder.IsEnabled = Daemon.Connected;
        SetupAddFolder.Visibility = _appearance == Appearance.Windows ? Visibility.Visible : Visibility.Collapsed;
        SetupMusicStatus.Text = _source is { } source ? $"Current source: {source.Name}" :
            Daemon.Connected ? "Add a music folder or connect a service." : "Kopuz is waiting for its music service. You can add music later.";
        if (_setupStep == SetupStep.Music) SetupContinueButton.Content = _source is null ? "Skip for now" : "Continue";
    }

    private async void OnSetupAddSource(object sender, RoutedEventArgs args) => await AddSourceAsync(selectAfterSaving: true);

    private async void OnSetupConfigureSource(object sender, RoutedEventArgs args)
    {
        if (_source is { } source) await ShowSourceAsync(source);
    }

    private void CloseSetup()
    {
        SetupScreen.Visibility = Visibility.Collapsed;
        ShellContent.Visibility = Visibility.Visible;
        SearchBox.Focus(FocusState.Programmatic);
    }

    private void SaveAppearance(Appearance appearance)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(AppearancePath)!);
            File.WriteAllText(AppearancePath, appearance == Appearance.Windows ? "windows" : "kopuz");
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            PlaybackError.Message = "Kopuz could not save your appearance choice.";
            PlaybackError.IsOpen = true;
        }
    }

    private void ApplyAppearance(Appearance appearance)
    {
        _appearance = appearance;
        var windows = appearance == Appearance.Windows;
        NativeNavigation.Visibility = windows ? Visibility.Visible : Visibility.Collapsed;
        TopNavigation.Visibility = windows ? Visibility.Collapsed : Visibility.Visible;
        MiniPlayerButton.Visibility = windows ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(AppearanceButton, windows ? "Settings" : "Appearance");
        ToolTipService.SetToolTip(AppearanceButton, windows ? "Settings" : "Appearance");
        Shell.RequestedTheme = windows ? _windowsTheme : ElementTheme.Dark;
        PlaylistsToggle.IsChecked = !windows;
        Shell.Background = windows ? null : Brush("KopuzBackground");
        foreach (var pane in new[] { PlaylistsPane, QueuePane, PlayerBar })
        {
            if (windows)
            {
                pane.ClearValue(Panel.BackgroundProperty);
            }
            else
            {
                pane.Background = Brush("KopuzPane");
            }
        }
        if (AppWindowTitleBar.IsCustomizationSupported())
        {
            var titleBar = AppWindow.TitleBar;
            if (windows)
            {
                titleBar.ResetToDefault();
            }
            else
            {
                titleBar.BackgroundColor = titleBar.ButtonBackgroundColor = Colors.Black;
                titleBar.ForegroundColor = titleBar.ButtonForegroundColor = Colors.White;
            }
        }
        UpdateNativePalette();
        if (!windows && _route.Name == "Settings")
        {
            _route = AvailableRoute(_route);
            UpdateNavigation();
            _ = LoadPageAsync();
        }
        ApplyWidth(Shell.ActualWidth);
    }

    private Route AvailableRoute(Route route) =>
        route.Name == "Settings" && _appearance == Appearance.Kopuz ? new Route("Home") : route;
}
