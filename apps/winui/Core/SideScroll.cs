using System.Runtime.CompilerServices;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using Windows.UI.Core;

namespace Kopuz;

/// <summary>
/// A row that scrolls sideways inside a page that scrolls down. Touchpad swipes pan the row natively; the mouse wheel
/// scrolls the page as it would anywhere else, and Shift+wheel or a tilt wheel scrolls the row.
/// </summary>
internal static class SideScroll
{
    private static readonly ConditionalWeakTable<ScrollViewer, object> Attached = new();

    public static void Attach(ScrollViewer row)
    {
        if (Attached.TryGetValue(row, out _)) return;
        Attached.Add(row, new object());
        row.HorizontalScrollMode = ScrollMode.Enabled;
        row.VerticalScrollMode = ScrollMode.Disabled;
        row.IsHorizontalScrollChainingEnabled = true;
        row.IsVerticalScrollChainingEnabled = true;
        if (row.Content is UIElement content) Hook(row, content);
        else row.Loaded += (_, _) => { if (row.Content is UIElement late) Hook(row, late); };
    }

    private static readonly ConditionalWeakTable<UIElement, object> HookedContent = new();

    private static void Hook(ScrollViewer row, UIElement content)
    {
        if (HookedContent.TryGetValue(content, out _)) return;
        HookedContent.Add(content, new object());
        // On the content, so this runs before the row's own ScrollViewer turns a plain wheel into sideways scrolling.
        content.PointerWheelChanged += (_, args) =>
        {
            var point = args.GetCurrentPoint(content);
            if (point.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse) return;
            var delta = point.Properties.MouseWheelDelta;
            var shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            var rtl = row.FlowDirection == FlowDirection.RightToLeft;
            if (point.Properties.IsHorizontalMouseWheel || shift)
            {
                var step = point.Properties.IsHorizontalMouseWheel ? delta : -delta;
                if (rtl) step = -step;
                row.ChangeView(Math.Clamp(row.HorizontalOffset + step, 0, row.ScrollableWidth), null, null, Theme.ReduceAnimations);
            }
            else if (Page(row) is { } page)
            {
                page.ChangeView(null, Math.Clamp(page.VerticalOffset - delta, 0, page.ScrollableHeight), null, Theme.ReduceAnimations);
            }
            args.Handled = true;
        };
    }

    private static ScrollViewer? Page(DependencyObject row)
    {
        for (var parent = VisualTreeHelper.GetParent(row); parent is not null; parent = VisualTreeHelper.GetParent(parent))
            if (parent is ScrollViewer { VerticalScrollMode: not ScrollMode.Disabled } page) return page;
        return null;
    }
}
