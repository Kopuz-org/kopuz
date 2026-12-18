using System.Runtime.InteropServices;

namespace Kopuz;

/// <summary>
/// The taskbar button's own player: previous, play or pause, and next in its thumbnail, and the song's progress
/// drawn on the button, the way Windows media apps do. Clicks arrive through a subclass of the window procedure.
/// </summary>
internal sealed class Taskbar : IDisposable
{
    private const int WmCommand = 0x0111;
    private const int ThbnClicked = 0x1800;
    private const uint Previous = 1;
    private const uint Toggle = 2;
    private const uint Next = 3;

    private readonly IntPtr _window;
    private readonly SubclassProc _proc;
    private readonly uint _created = RegisterWindowMessage("TaskbarButtonCreated");
    private readonly Action<uint> _clicked;
    private ITaskbarList3? _list;
    private readonly IntPtr _previousIcon = Glyph(Shape.Previous);
    private readonly IntPtr _playIcon = Glyph(Shape.Play);
    private readonly IntPtr _pauseIcon = Glyph(Shape.Pause);
    private readonly IntPtr _nextIcon = Glyph(Shape.Next);
    private bool _added;
    private bool _playing;
    private bool _enabled = true;

    public Taskbar(IntPtr window, Action previous, Action toggle, Action next)
    {
        _window = window;
        _clicked = id =>
        {
            if (id == Previous) previous();
            else if (id == Toggle) toggle();
            else if (id == Next) next();
        };
        _proc = WndProc;
        SetWindowSubclass(window, _proc, 0x4B4F, 0);
        Create();
    }

    private void Create()
    {
        try
        {
            _list ??= (ITaskbarList3)new TaskbarList();
            _list.HrInit();
            if (_added) return;
            var buttons = Buttons();
            if (_list.ThumbBarAddButtons(_window, (uint)buttons.Length, buttons) == 0) _added = true;
        }
        catch (COMException)
        {
        }
    }

    private THUMBBUTTON[] Buttons() =>
    [
        Button(Previous, _previousIcon, "Previous"),
        Button(Toggle, _playing ? _pauseIcon : _playIcon, _playing ? "Pause" : "Play"),
        Button(Next, _nextIcon, "Next"),
    ];

    private THUMBBUTTON Button(uint id, IntPtr icon, string tip) => new()
    {
        dwMask = 0x2 | 0x4 | 0x8, iId = id, hIcon = icon, szTip = tip, dwFlags = _enabled ? 0u : 0x1u,
    };

    /// <summary>Shows play or pause, and greys the buttons while nothing can play.</summary>
    public void Update(bool playing, bool enabled)
    {
        if (playing == _playing && enabled == _enabled && _added) return;
        _playing = playing;
        _enabled = enabled;
        if (!_added || _list is null) return;
        try
        {
            var buttons = Buttons();
            _list.ThumbBarUpdateButtons(_window, (uint)buttons.Length, buttons);
        }
        catch (COMException)
        {
        }
    }

    /// <summary>The song's progress on the taskbar button; paused draws it amber, nothing playing clears it.</summary>
    public void Progress(ulong position, ulong duration, bool playing)
    {
        if (_list is null) return;
        try
        {
            if (duration == 0)
            {
                _list.SetProgressState(_window, 0);
                return;
            }
            _list.SetProgressState(_window, playing ? 0x2 : 0x8);
            _list.SetProgressValue(_window, Math.Min(position, duration), duration);
        }
        catch (COMException)
        {
        }
    }

    private IntPtr WndProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam, IntPtr id, IntPtr data)
    {
        if (message == _created)
        {
            _added = false;
            Create();
        }
        else if (message == WmCommand && ((long)wParam >> 16 & 0xFFFF) == ThbnClicked)
        {
            _clicked((uint)((long)wParam & 0xFFFF));
            return IntPtr.Zero;
        }
        return DefSubclassProc(window, message, wParam, lParam);
    }

    public void Dispose()
    {
        RemoveWindowSubclass(_window, _proc, 0x4B4F);
        foreach (var icon in new[] { _previousIcon, _playIcon, _pauseIcon, _nextIcon }) DestroyIcon(icon);
    }

    private enum Shape { Previous, Play, Pause, Next }

    /// <summary>Draws a 16-pixel white media glyph into an icon, since the thumbnail toolbar takes icons, not font glyphs.</summary>
    private static IntPtr Glyph(Shape shape)
    {
        const int size = 16;
        var pixels = new uint[size * size];
        bool Inside(double x, double y)
        {
            bool Triangle(double left, double right, bool pointsRight)
            {
                if (x < left || x > right) return false;
                var t = pointsRight ? (x - left) / (right - left) : (right - x) / (right - left);
                var half = 6 * (1 - t);
                return Math.Abs(y - 8) <= half;
            }
            return shape switch
            {
                Shape.Play => Triangle(4, 13, true),
                Shape.Pause => y is >= 2 and <= 14 && (x is >= 3.5 and <= 6.5 || x is >= 9.5 and <= 12.5),
                Shape.Next => Triangle(2.5, 10.5, true) || (x is >= 11 and <= 13 && y is >= 2 and <= 14),
                _ => Triangle(5.5, 13.5, false) || (x is >= 3 and <= 5 && y is >= 2 and <= 14),
            };
        }
        for (var y = 0; y < size; y++)
            for (var x = 0; x < size; x++)
            {
                var hits = 0;
                for (var sy = 0; sy < 4; sy++)
                    for (var sx = 0; sx < 4; sx++)
                        if (Inside(x + (sx + .5) / 4, y + (sy + .5) / 4)) hits++;
                var alpha = (uint)(hits * 255 / 16);
                pixels[(size - 1 - y) * size + x] = alpha << 24 | alpha << 16 | alpha << 8 | alpha;
            }
        var header = new BITMAPINFOHEADER { biSize = (uint)Marshal.SizeOf<BITMAPINFOHEADER>(), biWidth = size, biHeight = size, biPlanes = 1, biBitCount = 32 };
        var color = CreateDIBSection(IntPtr.Zero, ref header, 0, out var bits, IntPtr.Zero, 0);
        Marshal.Copy(pixels.Select(value => unchecked((int)value)).ToArray(), 0, bits, pixels.Length);
        var mask = CreateBitmap(size, size, 1, 1, IntPtr.Zero);
        var info = new ICONINFO { fIcon = true, hbmColor = color, hbmMask = mask };
        var icon = CreateIconIndirect(ref info);
        DeleteObject(color);
        DeleteObject(mask);
        return icon;
    }

    private delegate IntPtr SubclassProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam, IntPtr id, IntPtr data);

    [DllImport("comctl32.dll")]
    private static extern bool SetWindowSubclass(IntPtr window, SubclassProc proc, nuint id, nuint data);

    [DllImport("comctl32.dll")]
    private static extern bool RemoveWindowSubclass(IntPtr window, SubclassProc proc, nuint id);

    [DllImport("comctl32.dll")]
    private static extern IntPtr DefSubclassProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern uint RegisterWindowMessage(string name);

    [DllImport("user32.dll")]
    private static extern IntPtr CreateIconIndirect(ref ICONINFO info);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(IntPtr icon);

    [DllImport("gdi32.dll")]
    private static extern IntPtr CreateDIBSection(IntPtr dc, ref BITMAPINFOHEADER header, uint usage, out IntPtr bits, IntPtr section, uint offset);

    [DllImport("gdi32.dll")]
    private static extern IntPtr CreateBitmap(int width, int height, uint planes, uint bitCount, IntPtr bits);

    [DllImport("gdi32.dll")]
    private static extern bool DeleteObject(IntPtr handle);

    [StructLayout(LayoutKind.Sequential)]
    private struct ICONINFO
    {
        public bool fIcon;
        public int xHotspot;
        public int yHotspot;
        public IntPtr hbmMask;
        public IntPtr hbmColor;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BITMAPINFOHEADER
    {
        public uint biSize;
        public int biWidth;
        public int biHeight;
        public ushort biPlanes;
        public ushort biBitCount;
        public uint biCompression;
        public uint biSizeImage;
        public int biXPelsPerMeter;
        public int biYPelsPerMeter;
        public uint biClrUsed;
        public uint biClrImportant;
        public uint bmiColors;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct THUMBBUTTON
    {
        public uint dwMask;
        public uint iId;
        public uint iBitmap;
        public IntPtr hIcon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        public string szTip;
        public uint dwFlags;
    }

    [ComImport, Guid("56FDF344-FD6D-11d0-958A-006097C9A090")]
    private class TaskbarList
    {
    }

    [ComImport, Guid("ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ITaskbarList3
    {
        void HrInit();
        void AddTab(IntPtr window);
        void DeleteTab(IntPtr window);
        void ActivateTab(IntPtr window);
        void SetActiveAlt(IntPtr window);
        void MarkFullscreenWindow(IntPtr window, [MarshalAs(UnmanagedType.Bool)] bool fullscreen);
        void SetProgressValue(IntPtr window, ulong completed, ulong total);
        void SetProgressState(IntPtr window, int flags);
        void RegisterTab(IntPtr tab, IntPtr window);
        void UnregisterTab(IntPtr tab);
        void SetTabOrder(IntPtr tab, IntPtr before);
        void SetTabActive(IntPtr tab, IntPtr window, uint reserved);
        [PreserveSig] int ThumbBarAddButtons(IntPtr window, uint count, [MarshalAs(UnmanagedType.LPArray)] THUMBBUTTON[] buttons);
        [PreserveSig] int ThumbBarUpdateButtons(IntPtr window, uint count, [MarshalAs(UnmanagedType.LPArray)] THUMBBUTTON[] buttons);
    }
}
