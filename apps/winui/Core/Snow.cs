using System.Numerics;

namespace Kopuz;

/// <summary>Whether it snows at launch on Christmas Eve and Christmas Day; on unless it was turned off.</summary>
internal static class ChristmasSnow
{
    private static readonly string FlagPath = Path.Combine(App.SettingsPath, "christmas-snow");
    private static bool? _enabled;

    private static bool ReadFlag()
    {
        try { return File.ReadAllText(FlagPath).Trim() != "off"; }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return true; }
    }

    public static bool Enabled
    {
        get => _enabled ??= ReadFlag();
        set
        {
            _enabled = value;
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FlagPath)!);
                File.WriteAllText(FlagPath, value ? "on" : "off");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
            }
        }
    }

    public static bool Festive(DateTime date) => date is { Month: 12, Day: 24 or 25 };
}

internal sealed class Flake
{
    public const float Fastest = 700;

    public Vector2 At;
    public Vector2 Velocity;
    /// <summary>From 0, far off, to 1, right behind the glass.</summary>
    public required float Depth { get; init; }
    public required float Phase { get; init; }

    public float Radius => 1.2f + 2.3f * Depth;
    public float Fall => 60 + 80 * Depth;

    public Vector2 Resting(float age) => new(MathF.Sin(age * (0.6f + 0.5f * Depth) + Phase) * (12 + 14 * Depth), Fall);
    public void Push(Vector2 by) => Velocity = Snow.AtMost(Velocity + by, Fastest);
}

/// <summary>One launch's snow, in effective pixels and seconds.</summary>
internal sealed class Snow
{
    /// <summary>Seconds that new flakes keep arriving, thickening and thinning at either end.</summary>
    private const float Snowfall = 16, Thicken = 3, Thin = 5;
    /// <summary>When whatever is still in the air fades out.</summary>
    private const float Life = 32, FadeTime = 0.6f;
    /// <summary>A stalled frame counts as this much, so the snow resumes where it was.</summary>
    private const float LongestStep = 0.05f;
    /// <summary>The window area one flake has to itself, and the most a large window gets.</summary>
    private const float Room = 8000, Most = 220;
    /// <summary>Seconds a flake takes to give in to the air around it, near and far.</summary>
    private const float SettleNear = 0.6f, SettleFar = 0.35f;
    private const float Reach = 130, FastestPointer = 2000;
    /// <summary>How long the window's speed is averaged over, since its position arrives in uneven jumps.</summary>
    private const float WindowSmoothing = 0.06f, FastestWindow = 1500;
    /// <summary>A jump this far in one frame is the window being placed, not dragged.</summary>
    private const float Placed = 400;

    private readonly Random _random = new();
    private float _age;
    /// <summary>The part of the next flake that has already built up.</summary>
    private float _owed;
    private Vector2? _pointer;
    private (Vector2 At, Vector2 Size)? _window;
    private Vector2 _windowVelocity;

    public List<Flake> Flakes { get; } = [];
    public float Fade { get; private set; } = 1;
    public bool Leaving { get; set; }
    public bool Over => Fade <= 0 || (_age >= Snowfall && Flakes.Count == 0);

    public static Vector2 AtMost(Vector2 vector, float longest)
    {
        var length = vector.Length();
        return length > longest ? vector * (longest / length) : vector;
    }

    /// <summary>Flakes per second for a window of this size: what keeps it evenly filled, less at either end.</summary>
    private float Rate(Vector2 area)
    {
        var filled = MathF.Min(area.X * area.Y / Room, Most);
        var crossing = MathF.Max(area.Y, 1) / 100;
        return filled / crossing * Math.Clamp(MathF.Min(_age / Thicken, (Snowfall - _age) / Thin), 0, 1);
    }

    public void Step(float dt, Vector2 area, Vector2? pointer, Vector2 windowAt, Vector2 windowSize)
    {
        dt = MathF.Min(dt, LongestStep);
        if (dt <= 0 || area.X <= 0 || area.Y <= 0) return;
        _age += dt;
        Leaving |= _age >= Life;
        if (Leaving) Fade -= dt / FadeTime;
        for (_owed += Rate(area) * dt; _owed >= 1; _owed--)
        {
            // Squared, so most of the snow is far off and small.
            var flake = new Flake { Depth = MathF.Pow(_random.NextSingle(), 2), Phase = _random.NextSingle() * MathF.Tau };
            flake.At = new Vector2(_random.NextSingle() * area.X, -flake.Radius);
            flake.Velocity = new Vector2(0, flake.Fall);
            Flakes.Add(flake);
        }
        var swing = WindowChange(dt, windowAt, windowSize);
        var pointerVelocity = pointer is { } at && _pointer is { } last ? AtMost((at - last) / dt, FastestPointer) : Vector2.Zero;
        _pointer = pointer;
        foreach (var flake in Flakes)
        {
            // The window changed speed and the air in it did not, yet.
            flake.Push(swing * -(0.5f + 0.4f * flake.Depth));
            var settle = SettleFar + (SettleNear - SettleFar) * flake.Depth;
            flake.Push((flake.Resting(_age) - flake.Velocity) * (1 - MathF.Exp(-dt / settle)));
            if (pointer is { } stirring) flake.Push(Stir(flake.At, stirring, pointerVelocity) * dt);
            flake.At += flake.Velocity * dt;
            // Blown out of one side, back in at the other.
            var across = area.X + 2 * flake.Radius;
            var x = (flake.At.X + flake.Radius) % across;
            flake.At.X = (x < 0 ? x + across : x) - flake.Radius;
        }
        Flakes.RemoveAll(flake => flake.At.Y >= area.Y + flake.Radius);
    }

    /// <summary>The acceleration the pointer gives a flake: aside, along with it, and round behind it.</summary>
    private static Vector2 Stir(Vector2 at, Vector2 pointer, Vector2 velocity)
    {
        var offset = at - pointer;
        var distance = offset.Length();
        if (distance is >= Reach or <= 0.001f) return Vector2.Zero;
        var near = MathF.Pow(1 - distance / Reach, 2);
        var away = offset / distance;
        var speed = velocity.Length();
        var side = MathF.Sign(velocity.X * away.Y - velocity.Y * away.X);
        var round = new Vector2(away.Y, -away.X) * side;
        return (away * (50 + 1.2f * speed) + velocity * 2.5f + round * (1.5f * speed)) * near;
    }

    /// <summary>How much the window's own speed changed over this frame.</summary>
    private Vector2 WindowChange(float dt, Vector2 at, Vector2 size)
    {
        // Resizing from the top or the left moves the corner while the window stays put.
        var moved = _window is { } last && last.Size == size ? at - last.At : Vector2.Zero;
        _window = (at, size);
        if (moved.Length() >= Placed) moved = Vector2.Zero;
        var change = (AtMost(moved / dt, FastestWindow) - _windowVelocity) * (1 - MathF.Exp(-dt / WindowSmoothing));
        _windowVelocity += change;
        return change;
    }
}
