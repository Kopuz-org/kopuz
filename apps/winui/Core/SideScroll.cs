using System.Numerics;
using Microsoft.UI.Composition;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.System;
using Windows.UI.Core;

namespace Kopuz;

/// <summary>Tracks recent scroll frames so rows/tiles passing under a stationary mouse skip hover/tooltip churn.</summary>
internal static class ScrollActivity
{
    private static long _lastTickMs;

    public static void Mark() => Volatile.Write(ref _lastTickMs, Environment.TickCount64);

    public static bool IsScrolling => Environment.TickCount64 - Volatile.Read(ref _lastTickMs) < 120;
}

/// <summary>
/// Clips a horizontally overflowing child without creating a nested ScrollViewer or DirectManipulation viewport,
/// letting vertical mouse wheel and touchpad scrolling flow straight into the outer page's compositor inertia.
/// </summary>
public sealed class HorizontalStripPanel : Panel
{
    private readonly RectangleGeometry _clip = new();

    public HorizontalStripPanel()
    {
        Clip = _clip;
    }

    protected override Size MeasureOverride(Size availableSize)
    {
        if (Children.Count == 0) return new Size(0, 0);
        var child = Children[0];
        child.Measure(new Size(double.PositiveInfinity, availableSize.Height));
        var width = double.IsInfinity(availableSize.Width) ? child.DesiredSize.Width : availableSize.Width;
        return new Size(width, child.DesiredSize.Height);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        _clip.Rect = new Rect(0, 0, finalSize.Width, finalSize.Height);
        if (Children.Count > 0)
        {
            var child = Children[0];
            child.Arrange(new Rect(0, 0, Math.Max(finalSize.Width, child.DesiredSize.Width), finalSize.Height));
        }
        return finalSize;
    }
}

/// <summary>
/// Smooth GPU-translated horizontal scroller for strips inside a vertically scrolling page (shelves and chip bars).
/// Uses zero nested ScrollViewers so outer vertical scrolling stays 100% native DirectManipulation.
/// </summary>
internal sealed class StripScroller
{
    private readonly FrameworkElement _viewport;
    private readonly UIElement _strip;
    private readonly Func<double> _contentWidth;
    private readonly Action<double>? _offsetChanged;
    private double _offset;
    private long _lastWheelMs;
    private int _lastWheelDir;
    private uint? _touchPointerId;
    private Windows.Foundation.Point _touchStart;
    private double _touchLastX;
    private bool _touchPanning;

    public StripScroller(FrameworkElement viewport, UIElement strip, Func<double> contentWidth, Action<double>? offsetChanged = null)
    {
        _viewport = viewport;
        _strip = strip;
        _contentWidth = contentWidth;
        _offsetChanged = offsetChanged;
        ElementCompositionPreview.SetIsTranslationEnabled(_strip, true);
        _viewport.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(OnTouchPressed), true);
        _viewport.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler(OnTouchMoved), true);
        _viewport.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler(OnTouchEnded), true);
        _viewport.AddHandler(UIElement.PointerCanceledEvent, new PointerEventHandler(OnTouchEnded), true);
        _viewport.AddHandler(UIElement.PointerCaptureLostEvent, new PointerEventHandler(OnTouchEnded), true);
        _viewport.PointerWheelChanged += OnWheel;
        _viewport.BringIntoViewRequested += OnBringIntoViewRequested;
    }

    private void OnTouchPressed(object sender, PointerRoutedEventArgs args)
    {
        if (args.Pointer.PointerDeviceType != PointerDeviceType.Touch) return;
        var pos = args.GetCurrentPoint(_viewport).Position;
        _touchPointerId = args.Pointer.PointerId;
        _touchStart = pos;
        _touchLastX = pos.X;
        _touchPanning = false;
    }

    private void OnTouchMoved(object sender, PointerRoutedEventArgs args)
    {
        if (_touchPointerId != args.Pointer.PointerId) return;
        var pos = args.GetCurrentPoint(_viewport).Position;
        if (!_touchPanning)
        {
            var totalDx = Math.Abs(pos.X - _touchStart.X);
            var totalDy = Math.Abs(pos.Y - _touchStart.Y);
            if (totalDx < 8 && totalDy < 8) return;
            if (totalDy >= totalDx)
            {
                _touchPointerId = null;
                return;
            }
            _touchPanning = true;
            _viewport.CapturePointer(args.Pointer);
        }
        var dx = pos.X - _touchLastX;
        _touchLastX = pos.X;
        if (Math.Abs(dx) >= 0.1)
        {
            var rtl = _viewport.FlowDirection == FlowDirection.RightToLeft;
            SetOffset(_offset + (rtl ? dx : -dx), animate: false);
        }
        args.Handled = true;
    }

    private void OnTouchEnded(object sender, PointerRoutedEventArgs args)
    {
        if (_touchPointerId != args.Pointer.PointerId) return;
        if (_touchPanning) _viewport.ReleasePointerCapture(args.Pointer);
        _touchPointerId = null;
        _touchPanning = false;
    }

    private void OnBringIntoViewRequested(UIElement sender, BringIntoViewRequestedEventArgs args)
    {
        if (args.TargetElement is not FrameworkElement target || ReferenceEquals(target, _viewport) || _viewport.ActualWidth <= 0) return;
        try
        {
            var rect = args.TargetRect.Width > 0
                ? args.TargetRect
                : new Rect(0, 0, target.ActualWidth, target.ActualHeight);
            var bounds = target.TransformToVisual(_viewport).TransformBounds(rect);
            var pad = 30.0;
            var rtl = _viewport.FlowDirection == FlowDirection.RightToLeft;
            if (bounds.Left < pad)
                SetOffset(_offset + (rtl ? (pad - bounds.Left) : (bounds.Left - pad)), animate: !Theme.ReduceAnimations);
            else if (bounds.Right > _viewport.ActualWidth - pad)
                SetOffset(_offset + (rtl ? (_viewport.ActualWidth - pad - bounds.Right) : (bounds.Right - (_viewport.ActualWidth - pad))), animate: !Theme.ReduceAnimations);
        }
        catch (ArgumentException)
        {
        }
    }

    public double Offset => _offset;
    public double ViewportWidth => _viewport.ActualWidth;
    public double MaxOffset => Math.Max(0, _contentWidth() - _viewport.ActualWidth);

    public void Clamp() => SetOffset(_offset, animate: false);

    public void Reset() => SetOffset(0, animate: false);

    public void Page(int direction)
    {
        var step = Math.Max(200, _viewport.ActualWidth - 180);
        SetOffset(_offset + direction * step, animate: !Theme.ReduceAnimations);
    }

    public void SetOffset(double target, bool animate)
    {
        var clamped = Math.Clamp(target, 0, MaxOffset);
        var changed = Math.Abs(clamped - _offset) > 0.5;
        _offset = clamped;
        ApplyTranslation(animate);
        if (changed) _offsetChanged?.Invoke(_offset);
    }

    private void OnWheel(object sender, PointerRoutedEventArgs args)
    {
        var point = args.GetCurrentPoint(_viewport);
        var delta = point.Properties.MouseWheelDelta;
        if (delta == 0) return;
        var shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
        if (!point.Properties.IsHorizontalMouseWheel && !shift) return;

        var rtl = _viewport.FlowDirection == FlowDirection.RightToLeft;
        var step = (point.Properties.IsHorizontalMouseWheel ? delta : -delta) * 1.15;
        if (rtl) step = -step;
        var now = Environment.TickCount64;
        var dir = Math.Sign(step);
        var immediate = Theme.ReduceAnimations || Math.Abs(delta) < 60 || (now - _lastWheelMs < 80 && _lastWheelDir == dir);
        _lastWheelMs = now;
        _lastWheelDir = dir;

        SetOffset(_offset + step, animate: !immediate);
        args.Handled = true;
    }

    private void ApplyTranslation(bool animate)
    {
        var visual = ElementCompositionPreview.GetElementVisual(_strip);
        var rtl = _viewport.FlowDirection == FlowDirection.RightToLeft;
        var targetX = (float)(rtl ? _offset : -_offset);
        if (!animate)
        {
            visual.StopAnimation("Translation.X");
            visual.Properties.InsertVector3("Translation", new Vector3(targetX, 0, 0));
            return;
        }
        var compositor = visual.Compositor;
        var anim = compositor.CreateScalarKeyFrameAnimation();
        anim.Duration = TimeSpan.FromMilliseconds(220);
        anim.InsertKeyFrame(1f, targetX, compositor.CreateCubicBezierEasingFunction(new Vector2(0.1f, 0.9f), new Vector2(0.2f, 1.0f)));
        visual.StartAnimation("Translation.X", anim);
    }
}

/// <summary>Keeps standalone horizontal ScrollViewers (such as Settings' tab strip) from stealing vertical mouse wheel.</summary>
internal static class SideScroll
{
    public static void Attach(ScrollViewer row)
    {
        row.HorizontalScrollMode = ScrollMode.Disabled;
        row.VerticalScrollMode = ScrollMode.Disabled;
        row.IsHorizontalScrollChainingEnabled = true;
        row.IsVerticalScrollChainingEnabled = true;
        row.AddHandler(UIElement.PointerEnteredEvent, new PointerEventHandler((_, args) =>
        {
            var want = args.Pointer.PointerDeviceType == PointerDeviceType.Touch ? ScrollMode.Enabled : ScrollMode.Disabled;
            if (row.HorizontalScrollMode != want) row.HorizontalScrollMode = want;
        }), true);
        row.AddHandler(UIElement.PointerWheelChangedEvent, new PointerEventHandler((_, args) =>
        {
            var point = args.GetCurrentPoint(row);
            var delta = point.Properties.MouseWheelDelta;
            if (delta == 0) return;
            var shift = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);
            if (!point.Properties.IsHorizontalMouseWheel && !shift) return;
            var rtl = row.FlowDirection == FlowDirection.RightToLeft;
            var step = (point.Properties.IsHorizontalMouseWheel ? delta : -delta) * 1.15;
            if (rtl) step = -step;
            var target = Math.Clamp(row.HorizontalOffset + step, 0, Math.Max(0, row.ScrollableWidth));
            row.ChangeView(target, null, null, Theme.ReduceAnimations || Math.Abs(delta) < 60);
            args.Handled = true;
        }), false);
    }
}
