using Kopuz.Controls;
using Kopuz.Pages;
using Kopuz.V1;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Kopuz;

public sealed partial class MainWindow
{
    private const VirtualKeyModifiers Ctrl = VirtualKeyModifiers.Control;
    private const VirtualKeyModifiers CtrlShift = VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift;

    private bool CanRunShortcut(Shortcut shortcut)
    {
        if (_firstRun is not null || Dialogs.IsOpen) return false;
        if (_palette?.IsOpen == true) return shortcut.Id == "palette";
        if (MiniPlayer.Visibility == Visibility.Visible)
            return shortcut.Id is "mini" or "toggle" or "next" or "previous" or "volume-up" or "volume-down" or "mute" or "like";

        // Do not hijack text-editing chords while a text box has keyboard focus.
        if (IsTextInputFocused() && shortcut.Key is { } chord && IsTextEditingChord(chord))
            return false;

        return true;
    }

    private bool IsTextInputFocused()
    {
        if (Content?.XamlRoot is not { } root) return false;
        return FocusManager.GetFocusedElement(root) is TextBox or PasswordBox or RichEditBox or AutoSuggestBox or NumberBox;
    }

    private static bool IsTextEditingChord(KeyChord chord)
    {
        if (chord.Modifiers == VirtualKeyModifiers.None || chord.Modifiers == VirtualKeyModifiers.Shift)
            return chord.Key is < VirtualKey.F1 or > VirtualKey.F24;
        if (chord.Modifiers == Ctrl)
            return chord.Key is VirtualKey.A or VirtualKey.C or VirtualKey.V or VirtualKey.X or VirtualKey.Z or VirtualKey.Y
                or VirtualKey.Left or VirtualKey.Right or VirtualKey.Back or VirtualKey.Delete or VirtualKey.Home or VirtualKey.End;
        if (chord.Modifiers == CtrlShift)
            return chord.Key is VirtualKey.Left or VirtualKey.Right or VirtualKey.Home or VirtualKey.End;
        return false;
    }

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
            new("go-forward", "Go to", "Forward", new(VirtualKey.Right, VirtualKeyModifiers.Menu), GoForward),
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
        ], CanRunShortcut);
    }

    private void Volume(float step)
    {
        if (Daemon.State is not { } state) return;
        Daemon.SetVolume(Math.Clamp(state.Volume + step, 0, 1));
    }
}
