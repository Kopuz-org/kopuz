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
/// scrolls the page with accumulated smooth targets (never restarting mid-animation from the current offset), and
/// Shift+wheel or a tilt wheel scrolls the row.
/// </summary>
internal static class SideScroll
{
    private static readonly ConditionalWeakTable<ScrollViewer, object> Attached = new();
    private static readonly ConditionalWeakTable<UIElement, object> HookedContent = new();
    private static readonly ConditionalWeakTable<ScrollViewer, WheelState> VerticalState = new();
    private static readonly ConditionalWeakTable<ScrollViewer, WheelState> HorizontalState = new();

    private sealed class WheelState
    {
        public double Target;
        public long LastTickMs;
        public int LastDirection;
    }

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

    private static void Hook(ScrollViewer row, UIElement content)
    {
        if (HookedContent.TryGetValue(content, out _)) return;
        HookedContent.Add(content, new object());
        ScrollViewer? cachedPage = null;

        // On the content, so this runs before the row's own ScrollViewer turns a plain wheel into sideways scrolling.
        content.PointerWheelChanged += (_, args) =>
        {
            var point = args.GetCurrentPoint(content);
            if (point.PointerDeviceType != PointerDeviceType.Mouse) return;
            var delta = point.Properties.MouseWheelDelta;
            if (delta == 0) return;
            var shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            var rtl = row.FlowDirection == FlowDirection.RightToLeft;
            // High-resolution / free-spin wheels send small frequent deltas; apply them immediately for 1:1 tracking.
            var immediate = Theme.ReduceAnimations || Math.Abs(delta) < 60;

            if (point.Properties.IsHorizontalMouseWheel || shift)
            {
                var step = (point.Properties.IsHorizontalMouseWheel ? delta : -delta) * 1.15;
                if (rtl) step = -step;
                var target = NextTarget(HorizontalState, row, row.HorizontalOffset, row.ScrollableWidth, step);
                row.ChangeView(target, null, null, immediate);
                args.Handled = true;
                return;
            }

            cachedPage ??= Page(row);
            if (cachedPage is { } page)
            {
                var step = -delta * 1.15;
                var target = NextTarget(VerticalState, page, page.VerticalOffset, page.ScrollableHeight, step);
                page.ChangeView(null, target, null, immediate);
                args.Handled = true;
            }
        };
    }

    private static double NextTarget(ConditionalWeakTable<ScrollViewer, WheelState> table, ScrollViewer scroller,
        double currentOffset, double maxOffset, double step)
    {
        var state = table.GetOrCreateValue(scroller);
        var now = Environment.TickCount64;
        var dir = Math.Sign(step);
        var continuous = now - state.LastTickMs < 280
            && state.LastDirection == dir
            && Math.Abs(state.Target - currentOffset) < Math.Max(480, Math.Abs(step) * 8);
        var baseOffset = continuous ? state.Target : currentOffset;
        var target = Math.Clamp(baseOffset + step, 0, Math.Max(0, maxOffset));
        state.Target = target;
        state.LastTickMs = now;
        state.LastDirection = dir;
        return target;
    }

    private static ScrollViewer? Page(DependencyObject row)
    {
        for (var parent = VisualTreeHelper.GetParent(row); parent is not null; parent = VisualTreeHelper.GetParent(parent))
            if (parent is ScrollViewer { VerticalScrollMode: not ScrollMode.Disabled } page) return page;
        return null;
    }
}
