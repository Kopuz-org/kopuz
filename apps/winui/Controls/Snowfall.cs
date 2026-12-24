using System.Diagnostics;
using System.Numerics;
using Microsoft.UI.Composition;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.UI.ViewManagement;
using Color = Windows.UI.Color;

namespace Kopuz.Controls;

/// <summary>The layer the launch's snow falls in. It takes no input, and asks for frames only until the snow is over.</summary>
internal sealed class Snowfall : Grid
{
    /// <summary>How much wider than its disc a flake is drawn, for a soft edge or a glow.</summary>
    private const float Edge = 1.25f, Halo = 2.5f;

    private static readonly UISettings SystemSettings = new();

    private readonly Snow _snow = new();
    private readonly AppWindow _window;
    private readonly UIElement _stirred;
    private readonly Action _over;
    private readonly PointerEventHandler _moved;
    private readonly PointerEventHandler _left;
    private readonly ContainerVisual _layer;
    private readonly List<SpriteVisual> _discs = [];
    private CompositionBrush _plain = null!;
    private CompositionBrush _glowing = null!;
    private float _strength;
    private Vector2? _pointer;
    private long _last = Stopwatch.GetTimestamp();

    /// <param name="window">The window whose movement swings the snow.</param>
    /// <param name="stirred">The element the pointer is followed over, since this one lets it through.</param>
    /// <param name="over">Called once, when there is nothing left to show.</param>
    public Snowfall(AppWindow window, UIElement stirred, Action over)
    {
        (_window, _stirred, _over) = (window, stirred, over);
        IsHitTestVisible = false;
        // Flakes are placed from the left, in right-to-left languages too.
        FlowDirection = FlowDirection.LeftToRight;
        var compositor = ElementCompositionPreview.GetElementVisual(this).Compositor;
        _layer = compositor.CreateContainerVisual();
        _layer.RelativeSizeAdjustment = Vector2.One;
        _layer.Clip = compositor.CreateInsetClip();
        ElementCompositionPreview.SetElementChildVisual(this, _layer);
        _moved = (_, args) => _pointer = args.GetCurrentPoint(this).Position.ToVector2();
        _left = (_, _) => _pointer = null;
        Loaded += (_, _) =>
        {
            Tint();
            _stirred.AddHandler(PointerMovedEvent, _moved, true);
            // A touch that turns into a scroll is taken away without ever exiting.
            _stirred.AddHandler(PointerExitedEvent, _left, true);
            _stirred.AddHandler(PointerCanceledEvent, _left, true);
            _stirred.AddHandler(PointerCaptureLostEvent, _left, true);
            global::Kopuz.Theme.Changed += Tint;
            CompositionTarget.Rendering += OnFrame;
        };
        Unloaded += (_, _) =>
        {
            CompositionTarget.Rendering -= OnFrame;
            global::Kopuz.Theme.Changed -= Tint;
            _stirred.RemoveHandler(PointerMovedEvent, _moved);
            _stirred.RemoveHandler(PointerExitedEvent, _left);
            _stirred.RemoveHandler(PointerCanceledEvent, _left);
            _stirred.RemoveHandler(PointerCaptureLostEvent, _left);
        };
    }

    public static bool Wanted => ChristmasSnow.Enabled && !global::Kopuz.Theme.ReduceAnimations && SystemSettings.AnimationsEnabled;

    private void Tint()
    {
        // Snow in a light theme's own text color is soot, so there it takes the muted one, thinned.
        var dark = ActualTheme == ElementTheme.Dark;
        _strength = dark ? 1 : 0.55f;
        var color = global::Kopuz.Theme.Brush(dark ? "TextFillColorPrimaryBrush" : "TextFillColorSecondaryBrush", dark) is SolidColorBrush brush
            ? brush.Color
            : Color.FromArgb(255, 255, 255, 255);
        _plain = Disc(color, (0.7f, 1), (1, 0));
        _glowing = Disc(color, (0.36f, 1), (0.44f, 0.5f), (0.65f, 0.18f), (1, 0));
    }

    private CompositionBrush Disc(Color color, params (float Offset, float Opacity)[] stops)
    {
        var brush = _layer.Compositor.CreateRadialGradientBrush();
        foreach (var (offset, opacity) in stops)
            brush.ColorStops.Add(_layer.Compositor.CreateColorGradientStop(offset, Color.FromArgb((byte)(color.A * opacity), color.R, color.G, color.B)));
        return brush;
    }

    private void OnFrame(object? sender, object args)
    {
        // Closing the window does not unload what is in it.
        if (Session.WindowClosed)
        {
            CompositionTarget.Rendering -= OnFrame;
            return;
        }
        var now = Stopwatch.GetTimestamp();
        var dt = (float)Stopwatch.GetElapsedTime(_last, now).TotalSeconds;
        _last = now;
        _snow.Leaving |= !Wanted;
        var scale = (float)(XamlRoot?.RasterizationScale ?? 1);
        _snow.Step(dt, ActualSize, _pointer,
            new Vector2(_window.Position.X, _window.Position.Y) / scale, new Vector2(_window.Size.Width, _window.Size.Height) / scale);
        if (_snow.Over)
        {
            CompositionTarget.Rendering -= OnFrame;
            _over();
            return;
        }
        while (_discs.Count > _snow.Flakes.Count)
        {
            _layer.Children.Remove(_discs[^1]);
            _discs.RemoveAt(_discs.Count - 1);
        }
        while (_discs.Count < _snow.Flakes.Count)
        {
            var disc = _layer.Compositor.CreateSpriteVisual();
            disc.AnchorPoint = new Vector2(0.5f);
            _discs.Add(disc);
            _layer.Children.InsertAtTop(disc);
        }
        for (var i = 0; i < _discs.Count; i++)
        {
            var (flake, disc) = (_snow.Flakes[i], _discs[i]);
            var glows = flake.Depth > 0.3f;
            disc.Brush = glows ? _glowing : _plain;
            disc.Size = new Vector2(2 * flake.Radius * (glows ? Halo : Edge));
            disc.Offset = new Vector3(flake.At, 0);
            disc.Opacity = (0.35f + 0.5f * flake.Depth) * _strength * Math.Clamp(_snow.Fade, 0, 1);
        }
    }
}
