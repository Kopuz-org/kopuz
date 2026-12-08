using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private enum Appearance { Windows, Kopuz }

    private static readonly string AppearancePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kopuz", "WinUI", "appearance");

    private Appearance _appearance;
    private bool _firstLaunch;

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
        ShowSetupStep(appearance: !firstLaunch);
    }

    private void OnAppearance(object sender, RoutedEventArgs args) => OpenSetup(firstLaunch: false);

    private void ShowSetupStep(bool appearance)
    {
        SetupWelcome.Visibility = appearance ? Visibility.Collapsed : Visibility.Visible;
        SetupAppearance.Visibility = appearance ? Visibility.Visible : Visibility.Collapsed;
        SetupBackButton.Visibility = appearance ? Visibility.Visible : Visibility.Collapsed;
        SetupBackButton.Content = _firstLaunch ? "Back" : "Cancel";
        SetupContinueButton.Content = _firstLaunch ? "Continue" : "Apply";
        SetupScreen.ChangeView(null, 0, null);
        if (appearance && AppearanceChoices.SelectedItem is Control selected)
        {
            selected.Focus(FocusState.Programmatic);
        }
    }

    private void OnSetupBack(object sender, RoutedEventArgs args)
    {
        if (_firstLaunch)
        {
            ShowSetupStep(appearance: false);
        }
        else
        {
            CloseSetup();
        }
    }

    private void OnSetupContinue(object sender, RoutedEventArgs args)
    {
        if (SetupWelcome.Visibility == Visibility.Visible)
        {
            ShowSetupStep(appearance: true);
            return;
        }

        var selected = AppearanceChoices.SelectedIndex == (int)Appearance.Kopuz ? Appearance.Kopuz : Appearance.Windows;
        if (selected != _appearance) ApplyAppearance(selected);
        SaveAppearance(selected);
        CloseSetup();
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
            var background = windows ? Windows.UI.Color.FromArgb(255, 32, 32, 32) : Colors.Black;
            titleBar.BackgroundColor = titleBar.ButtonBackgroundColor = background;
            titleBar.ForegroundColor = titleBar.ButtonForegroundColor = Colors.White;
        }
        ApplyWidth(Shell.ActualWidth);
    }
}
