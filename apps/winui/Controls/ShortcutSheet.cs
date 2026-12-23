using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Kopuz.Controls;

/// <summary>Every shortcut, grouped, each with the key it runs on and a way to change or clear it: GPUI's sheet and editor in one.</summary>
internal static class ShortcutSheet
{
    private static bool _open;

    public static async Task ShowAsync()
    {
        if (_open) return;
        _open = true;
        try
        {
            var intro = new TextBlock
            {
                Text = WireText.T("Choose Change, then press the keys you want. A key another command uses moves here."),
                TextWrapping = TextWrapping.Wrap,
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                Margin = new Thickness(0, 0, 0, 6),
            };
            var body = new StackPanel { Spacing = 2, MinWidth = 460 };
            void Build(string? focusId = null)
            {
                body.Children.Clear();
                Button? toFocus = null;
                foreach (var group in Shortcuts.All.GroupBy(shortcut => shortcut.Group))
                {
                    var heading = new TextBlock
                    {
                        Text = WireText.T(group.Key),
                        Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                        Margin = new Thickness(0, 14, 0, 4),
                    };
                    AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
                    body.Children.Add(heading);
                    foreach (var shortcut in group)
                    {
                        var (row, button) = Row(shortcut, () => Build(shortcut.Id));
                        if (focusId == shortcut.Id) toFocus = button;
                        body.Children.Add(row);
                    }
                }
                toFocus?.Focus(FocusState.Programmatic);
            }
            Build();
            var reset = new HyperlinkButton { Content = WireText.T("Reset all to defaults"), Margin = new Thickness(0, 16, 0, 0) };
            reset.Click += (_, _) =>
            {
                Shortcuts.ResetAll();
                Build();
            };
            var outer = new StackPanel { Children = { intro, body, reset } };
            var dialog = Dialogs.Create("Keyboard shortcuts", new ScrollViewer { Content = outer, MaxHeight = 520, Padding = new Thickness(0, 0, 16, 0) }, "");
            dialog.CloseButtonText = WireText.T("Done");
            await Dialogs.ShowAsync(dialog);
        }
        finally
        {
            _open = false;
        }
    }

    private static (UIElement Row, Button ChangeButton) Row(Shortcut shortcut, Action rebuild)
    {
        var grid = new Grid { ColumnSpacing = 12, Padding = new Thickness(0, 4, 0, 4) };
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var label = WireText.T(shortcut.Label);
        grid.Children.Add(new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center });
        var keyText = shortcut.Key?.ToString() ?? WireText.T("None");
        var keys = new Border
        {
            Padding = new Thickness(8, 3, 8, 3), CornerRadius = new CornerRadius(4), BorderThickness = new Thickness(1), VerticalAlignment = VerticalAlignment.Center,
            BorderBrush = global::Kopuz.Theme.Brush("CardStrokeColorDefaultBrush"), Background = global::Kopuz.Theme.Brush("CardBackgroundFillColorSecondaryBrush"),
            Child = UiText.Skip(new TextBlock { Text = keyText, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] }),
        };
        Grid.SetColumn(keys, 1);
        grid.Children.Add(keys);
        var change = new Button { Content = WireText.T("Change") };
        AutomationProperties.SetName(change, $"Change shortcut for {label}, now {keyText}");
        change.Click += (_, _) => Capture(shortcut, change, rebuild);
        Grid.SetColumn(change, 2);
        grid.Children.Add(change);
        return (grid, change);
    }

    /// <summary>Waits on the button for the next key with a modifier (or a function key); Esc cancels, Backspace clears.</summary>
    private static void Capture(Shortcut shortcut, Button button, Action rebuild)
    {
        button.Content = WireText.T("Press keys…");
        AutomationProperties.SetName(button, WireText.T("Press the new keys. Escape cancels, Backspace removes the shortcut."));
        void Done()
        {
            button.PreviewKeyDown -= OnKey;
            button.LostFocus -= OnLost;
            rebuild();
        }
        void OnLost(object sender, RoutedEventArgs args) => Done();
        void OnKey(object sender, KeyRoutedEventArgs args)
        {
            args.Handled = true;
            var key = args.Key;
            if (key is VirtualKey.Control or VirtualKey.Shift or VirtualKey.Menu or VirtualKey.LeftWindows or VirtualKey.RightWindows
                or VirtualKey.LeftControl or VirtualKey.RightControl or VirtualKey.LeftShift or VirtualKey.RightShift or VirtualKey.LeftMenu or VirtualKey.RightMenu)
                return;
            if (key == VirtualKey.Escape)
            {
                Done();
                return;
            }
            var modifiers = VirtualKeyModifiers.None;
            bool Down(VirtualKey k) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
            if (Down(VirtualKey.Control)) modifiers |= VirtualKeyModifiers.Control;
            if (Down(VirtualKey.Menu)) modifiers |= VirtualKeyModifiers.Menu;
            if (Down(VirtualKey.Shift)) modifiers |= VirtualKeyModifiers.Shift;
            if (key == VirtualKey.Back && (modifiers == VirtualKeyModifiers.None || modifiers == VirtualKeyModifiers.Control))
            {
                Shortcuts.Set(shortcut, null);
                Done();
                return;
            }
            var function = key is >= VirtualKey.F1 and <= VirtualKey.F24;
            if (modifiers is VirtualKeyModifiers.None or VirtualKeyModifiers.Shift && !function)
            {
                button.Content = WireText.T("Add Ctrl or Alt");
                return;
            }
            Shortcuts.Set(shortcut, new KeyChord(key, modifiers));
            Done();
        }
        button.PreviewKeyDown += OnKey;
        button.LostFocus += OnLost;
    }
}
