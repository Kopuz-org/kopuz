using System.Runtime.CompilerServices;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Windows.UI.Core;

namespace Kopuz;

/// <summary>
/// A row that scrolls sideways inside a page that scrolls down. Touchpad swipes pan the row natively; a plain mouse
/// wheel temporarily yields the row so the outer page's ScrollViewer handles it through native DirectManipulation
/// inertia, while Shift+wheel or a tilt wheel scrolls the row horizontally.
/// </summary>
internal static class SideScroll
{
    private static readonly ConditionalWeakTable<ScrollViewer, object> Attached = new();
    private static readonly ConditionalWeakTable<UIElement, object> HookedContent = new();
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
        var restorePending = false;

        // On the content, so this runs before the row's own ScrollViewer turns a plain wheel into sideways scrolling.
        content.PointerWheelChanged += (_, args) =>
        {
            var point = args.GetCurrentPoint(content);
            if (point.PointerDeviceType != PointerDeviceType.Mouse) return;
            var delta = point.Properties.MouseWheelDelta;
            if (delta == 0) return;
            var shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            var rtl = row.FlowDirection == FlowDirection.RightToLeft;

            if (point.Properties.IsHorizontalMouseWheel || shift)
            {
                var step = (point.Properties.IsHorizontalMouseWheel ? delta : -delta) * 1.15;
                if (rtl) step = -step;
                var immediate = Theme.ReduceAnimations || Math.Abs(delta) < 60;
                var target = NextTarget(row, row.HorizontalOffset, row.ScrollableWidth, step);
                row.ChangeView(target, null, null, immediate);
                args.Handled = true;
                return;
            }

            // Yield the inner horizontal ScrollViewer for this wheel dispatch so the outer page ScrollViewer handles
            // vertical wheel natively via compositor DirectManipulation instead of fighting ChangeView animations.
            if (row.HorizontalScrollMode != ScrollMode.Disabled)
            {
                row.HorizontalScrollMode = ScrollMode.Disabled;
                if (!restorePending)
                {
                    restorePending = true;
                    row.DispatcherQueue.TryEnqueue(() =>
                    {
                        restorePending = false;
                        row.HorizontalScrollMode = ScrollMode.Enabled;
                    });
                }
            }
        };
    }

    private static double NextTarget(ScrollViewer scroller, double currentOffset, double maxOffset, double step)
    {
        var state = HorizontalState.GetOrCreateValue(scroller);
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
}
