using Kopuz.Controls;
using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Windows.System;

namespace Kopuz;

public sealed partial class MainWindow
{
    private const VirtualKeyModifiers Ctrl = VirtualKeyModifiers.Control;
    private const VirtualKeyModifiers CtrlShift = VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift;

    /// <summary>Every command a key can run, with GPUI's defaults where it has one.</summary>
    private void InstallShortcuts()
    {
        void Transport(Action run) { if (Daemon.CanTransport) run(); }
        Shortcuts.Install(Root,
        [
            new("toggle", "Playback", "Play or pause", new(VirtualKey.P, Ctrl), () => Transport(Daemon.Toggle)),
            new("next", "Playback", "Next song", new(VirtualKey.F, Ctrl), () => Transport(Daemon.Next)),
            new("previous", "Playback", "Previous song", new(VirtualKey.B, Ctrl), () => Transport(Daemon.Previous)),
            new("forward", "Playback", "Skip ahead 10 seconds", new(VirtualKey.Right, CtrlShift), () => Transport(() => Daemon.Seek(Daemon.PositionMs + 10_000))),
            new("back10", "Playback", "Skip back 10 seconds", new(VirtualKey.Left, CtrlShift), () => Transport(() => Daemon.Seek(Daemon.PositionMs > 10_000 ? Daemon.PositionMs - 10_000 : 0))),
            new("volume-up", "Playback", "Volume up", new(VirtualKey.Up, Ctrl), () => Volume(+.05f)),
            new("volume-down", "Playback", "Volume down", new(VirtualKey.Down, Ctrl), () => Volume(-.05f)),
            new("mute", "Playback", "Mute", new(VirtualKey.M, CtrlShift), () => Daemon.SetMuted(Daemon.State?.Muted != true)),
            new("shuffle", "Playback", "Shuffle", new(VirtualKey.S, Ctrl), () => Daemon.SetMode(new SetMode { Shuffle = Daemon.State?.Queue?.Shuffle != true })),
            new("repeat", "Playback", "Repeat", new(VirtualKey.R, Ctrl), () => Daemon.SetMode(new SetMode
            {
                Loop = Daemon.State?.Queue?.Loop switch { LoopMode.Queue => LoopMode.Track, LoopMode.Track => LoopMode.None, _ => LoopMode.Queue },
            })),
            new("like", "Playback", "Add the song to favorites", new(VirtualKey.L, Ctrl), () =>
            {
                if (Daemon.Track is { } track && Session.FavoritesKnown) Session.SetFavorite(track.Key, !Session.IsFavorite(track.Key));
            }),
            new("palette", "Go to", "Search and commands", new(VirtualKey.K, Ctrl), TogglePalette),
            new("search", "Go to", "Search box", new(VirtualKey.E, Ctrl), () => { _palette?.Close(restoreFocus: false); FocusSearch(); }),
            new("back", "Go to", "Back", new(VirtualKey.Left, VirtualKeyModifiers.Menu), GoBack),
            new("now-playing", "Go to", "Now playing", new(VirtualKey.N, CtrlShift), () => ShowNowPlaying(NowPlayingHost.Visibility != Visibility.Visible)),
            new("lyrics", "Go to", "Lyrics", new(VirtualKey.L, CtrlShift), () => SetPane(_pane == SidePane.Lyrics ? SidePane.None : SidePane.Lyrics)),
            new("queue", "Go to", "Up next", new(VirtualKey.Q, CtrlShift), () => SetPane(_pane == SidePane.Queue ? SidePane.None : SidePane.Queue)),
            new("settings", "Go to", "Settings", new((VirtualKey)0xBC, Ctrl), () => Navigate(typeof(SettingsPage))),
            new("mini", "Window", "Mini player", new(VirtualKey.M, Ctrl), () =>
            {
                if (MiniPlayer.Visibility == Visibility.Visible) AppWindow.SetPresenter(AppWindowPresenterKind.Default);
                else EnterMiniPlayer();
            }),
            new("shortcuts", "Window", "Keyboard shortcuts", new((VirtualKey)0xBF, Ctrl), () => _ = ShortcutSheet.ShowAsync()),
            new("debug", "Window", "Debug overlay", new(VirtualKey.D, CtrlShift), ToggleDebugOverlay),
        ]);
    }

    private void Volume(float step)
    {
        if (Daemon.State is not { } state) return;
        Daemon.SetVolume(Math.Clamp(state.Volume + step, 0, 1));
    }
}
