using System.Runtime.InteropServices;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI.ViewManagement;
using Color = Windows.UI.Color;

namespace Kopuz;

public sealed partial class MainWindow
{
    private readonly UISettings _windowsColors = new();
    private ElementTheme _windowsTheme = ElementTheme.Default;
    private bool _updatingTheme;

    private static string WindowsThemePath => Path.Combine(Path.GetDirectoryName(AppearancePath)!, "windows-theme");

    private void InitializeNativeChrome()
    {
        try
        {
            _windowsTheme = File.ReadAllText(WindowsThemePath).Trim() switch
            {
                "light" => ElementTheme.Light,
                "dark" => ElementTheme.Dark,
                _ => ElementTheme.Default,
            };
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
        }
        _updatingTheme = true;
        WindowsThemePicker.SelectedIndex = (int)_windowsTheme;
        _updatingTheme = false;
        Shell.ActualThemeChanged += (_, _) => UpdateNativePalette();
        _windowsColors.ColorValuesChanged += OnWindowsColorsChanged;
        AppWindow.Changed += OnWindowsPresenterChanged;
    }

    private void DisposeNativeChrome()
    {
        _windowsColors.ColorValuesChanged -= OnWindowsColorsChanged;
        AppWindow.Changed -= OnWindowsPresenterChanged;
    }

    private void OnWindowsThemeChanged(object sender, SelectionChangedEventArgs args)
    {
        if (!_ready || _updatingTheme || WindowsThemePicker.SelectedIndex < 0) return;
        _windowsTheme = (ElementTheme)WindowsThemePicker.SelectedIndex;
        if (_appearance == Appearance.Windows) Shell.RequestedTheme = _windowsTheme;
        UpdateNativePalette();
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(WindowsThemePath)!);
            File.WriteAllText(WindowsThemePath, _windowsTheme.ToString().ToLowerInvariant());
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            ShowNotice("Kopuz could not save the Windows theme choice.", InfoBarSeverity.Error);
        }
    }

    private void OnWindowsColorsChanged(UISettings sender, object args) =>
        DispatcherQueue.TryEnqueue(UpdateNativePalette);

    private void UpdateNativePalette()
    {
        var windows = _appearance == Appearance.Windows;
        var light = Shell.ActualTheme == ElementTheme.Light;
        var contrast = windows && UsesHighContrast();
        var accent = windows ? _windowsColors.GetColorValue(UIColorType.Accent) : Color.FromArgb(255, 217, 132, 47);
        var text = contrast ? _windowsColors.GetColorValue(UIColorType.Foreground) : light && windows
            ? Color.FromArgb(255, 66, 76, 90) : Color.FromArgb(255, 148, 163, 184);
        var panel = contrast ? _windowsColors.GetColorValue(UIColorType.Background) : light && windows
            ? Color.FromArgb(255, 229, 233, 238) : Color.FromArgb(255, 23, 23, 23);
        var outline = contrast ? text : light && windows
            ? Color.FromArgb(255, 203, 209, 217) : Color.FromArgb(255, 41, 41, 41);
        var accentText = windows
            ? (299 * accent.R + 587 * accent.G + 114 * accent.B >= 140000 ? Colors.Black : Colors.White)
            : Colors.Black;
        var checkedBackground = windows ? Color.FromArgb(contrast ? (byte)255 : (byte)60, accent.R, accent.G, accent.B)
            : Color.FromArgb(255, 58, 36, 16);
        var checkedText = windows ? (contrast ? accentText : text) : Color.FromArgb(255, 232, 168, 102);

        SetBrush("Accent", accent);
        SetBrush("AccentForeground", accentText);
        SetBrush("MutedText", text);
        SetBrush("Outline", outline);
        SetBrush("Raised", panel);
        SetBrush("ToggleButtonBackgroundChecked", checkedBackground);
        SetBrush("ToggleButtonBackgroundCheckedPointerOver", windows ? checkedBackground : Color.FromArgb(255, 82, 51, 22));
        SetBrush("ToggleButtonBackgroundCheckedPressed", checkedBackground);
        SetBrush("ToggleButtonForegroundChecked", checkedText);
        SetBrush("ToggleButtonForegroundCheckedPointerOver", checkedText);
        SetBrush("ToggleButtonForegroundCheckedPressed", checkedText);

        if (windows && AppWindowTitleBar.IsCustomizationSupported())
        {
            var caption = AppWindow.TitleBar;
            var captionBackground = contrast ? panel : light
                ? Color.FromArgb(255, 243, 243, 243) : Color.FromArgb(255, 32, 32, 32);
            var captionText = contrast ? text : light ? Colors.Black : Colors.White;
            caption.BackgroundColor = caption.ButtonBackgroundColor =
                caption.InactiveBackgroundColor = caption.ButtonInactiveBackgroundColor = captionBackground;
            caption.ForegroundColor = caption.ButtonForegroundColor = captionText;
            caption.InactiveForegroundColor = caption.ButtonInactiveForegroundColor = text;
        }
    }

    private void SetBrush(string key, Color color) => ((SolidColorBrush)Shell.Resources[key]).Color = color;

    private static bool UsesHighContrast()
    {
        const uint getHighContrast = 0x0042;
        const uint highContrastOn = 1;
        var contrast = new HighContrastSettings { Size = (uint)Marshal.SizeOf<HighContrastSettings>() };
        return SystemParametersInfoW(getHighContrast, contrast.Size, ref contrast, 0) &&
            (contrast.Flags & highContrastOn) != 0;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct HighContrastSettings
    {
        public uint Size;
        public uint Flags;
        public nint ColorScheme;
    }

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SystemParametersInfoW(uint action, uint size, ref HighContrastSettings settings, uint flags);

    private void OnEnterMiniPlayer(object sender, RoutedEventArgs args) =>
        SetWindowsPresenter(AppWindowPresenterKind.CompactOverlay);

    private void OnLeaveMiniPlayer(object sender, RoutedEventArgs args) =>
        SetWindowsPresenter(AppWindowPresenterKind.Default);

    private void SetWindowsPresenter(AppWindowPresenterKind kind)
    {
        try
        {
            if (kind == AppWindowPresenterKind.CompactOverlay)
            {
                var presenter = CompactOverlayPresenter.Create();
                presenter.InitialSize = CompactOverlaySize.Small;
                AppWindow.SetPresenter(presenter);
            }
            else
            {
                AppWindow.SetPresenter(kind);
            }
        }
        catch (System.Runtime.InteropServices.COMException)
        {
            ShowNotice("This Windows session could not change the player window.", InfoBarSeverity.Error);
        }
    }

    private void OnWindowsPresenterChanged(AppWindow sender, AppWindowChangedEventArgs args)
    {
        if (!args.DidPresenterChange) return;
        var compact = sender.Presenter.Kind == AppWindowPresenterKind.CompactOverlay;
        MiniPlayer.Visibility = compact ? Visibility.Visible : Visibility.Collapsed;
        if (SetupScreen.Visibility != Visibility.Visible)
            ShellContent.Visibility = compact ? Visibility.Collapsed : Visibility.Visible;
    }
}
