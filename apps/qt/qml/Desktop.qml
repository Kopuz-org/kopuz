pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: desktop
    property var hints: ({})
    readonly property SystemPalette colors: SystemPalette { colorGroup: SystemPalette.Active }
    property int colorScheme: Qt.styleHints.colorScheme
    readonly property bool dark: isDark(colorScheme, colors.window)
    readonly property bool compact: spacing < 6
    readonly property bool reducedMotion: hints.animations === false
    readonly property string family: hints.family || Qt.application.font.family
    readonly property real pixels: hints.pixels > 0 ? hints.pixels : 14
    readonly property real spacing: hints.spacing > 0 ? Math.max(4, Math.min(10, hints.spacing)) : 6

    function isDark(scheme, windowColor) {
        return scheme === Qt.ColorScheme.Unknown ? windowColor.hslLightness < 0.5
                                                : scheme === Qt.ColorScheme.Dark
    }

    function decoration(session, hyprland) {
        const names = session.toLowerCase().split(":")
        if (hyprland || names.some(name => ["hyprland", "sway", "i3", "niri", "river", "bspwm", "awesome", "dwl",
            "qtile", "xmonad", "dwm", "herbstluftwm", "leftwm"].includes(name)))
            return "off"
        return names.includes("gnome") ? "custom" : "system"
    }

    readonly property string frame: decoration(hints.session || "", Hyprland.available)
    readonly property bool automatic: UiPrefs.values.automaticFrame && !Store.lockFor("titlebarMode")
        && (!Store.config.titlebarMode || Store.config.titlebarMode === "TITLEBAR_MODE_CUSTOM")
    readonly property string titlebar: automatic ? frame
        : Store.config.titlebarMode === "TITLEBAR_MODE_SYSTEM" ? "system"
        : Store.config.titlebarMode === "TITLEBAR_MODE_OFF" ? "off" : "custom"

    // Qt has no generic corner-radius metric. Use a desktop convention unless Hyprland supplies one.
    readonly property int radius: frame === "off" ? -1 : frame === "custom" ? 10 : 6
}
