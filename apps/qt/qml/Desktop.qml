pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: desktop
    property bool keyboardNavigation: false
    property bool touchNavigation: false
    property var hints: ({})
    property real uiScale: 1
    readonly property SystemPalette colors: SystemPalette { colorGroup: SystemPalette.Active }
    readonly property var portal: JSON.parse(Daemon.portal || "{}")
    readonly property bool gnome: frame === "custom"
    readonly property bool plasma: (hints.session || "").toLowerCase().split(":").includes("kde")
    readonly property var gnomeFont: gnome && /^(.+?)\s+(\d+(?:\.\d+)?)$/.exec(portal["font-name"] || "")
    readonly property real scale: portal["text-scaling-factor"] > 0 ? portal["text-scaling-factor"] : 1
    property int colorScheme: !plasma && portal["color-scheme"] === 1 ? Qt.ColorScheme.Dark
        : !plasma && portal["color-scheme"] === 2 ? Qt.ColorScheme.Light
        : Qt.styleHints.colorScheme
    readonly property bool dark: isDark(colorScheme, colors.window)
    readonly property bool compact: spacing < 6
    readonly property bool reducedMotion: hints.animations === false || portal["reduced-motion"] === 1
        || (gnome && portal["enable-animations"] === false)
    readonly property bool persistentScrollbars: gnome && portal["overlay-scrolling"] !== undefined
        ? !portal["overlay-scrolling"] : !!hints.alwaysShowScrollbars
    readonly property string family: gnomeFont ? gnomeFont[1].replace(/(?:\s+(?:(?:ultra|extra|semi|demi)?(?:bold|light|condensed|expanded)|regular|normal|medium|thin|heavy|black|italic|oblique))+$|,$/i, "") : hints.family || Qt.application.font.family
    readonly property real pixels: gnomeFont && Number(gnomeFont[2]) > 0
        ? Math.round(Number(gnomeFont[2]) * scale * (hints.dpi > 0 ? hints.dpi : 96) / 72)
        : hints.pixels > 0 ? hints.pixels : 14
    readonly property real spacing: hints.spacing > 0 ? Math.max(4, Math.min(10, hints.spacing)) : 6

    // Items stay visible inside a hidden or minimized window.
    function showing(host) {
        return !host || host.visible && host.visibility !== Window.Minimized
    }

    function accent(palette) {
        if (plasma && hints.kdeAccent)
            return Qt.color(hints.kdeAccent)
        const rgb = portal["accent-color"]
        if (!plasma && rgb)
            return Qt.rgba(rgb[0], rgb[1], rgb[2], 1)
        if (gnome) {
            // libadwaita's AdwAccentColor values.
            const named = { blue: "#3584e4", teal: "#2190a4", green: "#3a944a", yellow: "#c88800",
                orange: "#ed5b00", red: "#e62d42", pink: "#d56199", purple: "#9141ac", slate: "#6f8396" }
            const color = named[portal["gnome-accent"]]
            if (typeof color === "string")
                return Qt.color(color)
        }
        // The gtk3 platform theme can return opaque black for an unset Accent.
        return !gnome && palette.accent?.a ? palette.accent : palette.highlight
    }

    function isDark(scheme, windowColor) {
        return scheme === Qt.ColorScheme.Unknown ? windowColor.hslLightness < 0.5
                                                : scheme === Qt.ColorScheme.Dark
    }

    function windowButtons(layout, side) {
        const parts = (layout || "").split(":")
        const group = parts.length === 2 ? parts[side] : side === 1 ? "close" : ""
        if (plasma) {
            const names = { M: "menu", I: "minimize", A: "maximize", X: "close", _: "spacer" }
            return group.split("").map(code => names[code]).filter(Boolean)
        }
        return group.split(",").filter(name => ["close", "minimize", "maximize"].includes(name))
    }
    readonly property string buttonLayout: plasma ? hints.kdeButtons || "MS:HIAX"
        : portal["button-layout"] || "appmenu:close"
    readonly property string doubleClick: gnome ? portal["action-double-click-titlebar"] || "toggle-maximize" : "toggle-maximize"

    readonly property string rightClick: mac ? "none" : gnome ? portal["action-right-click-titlebar"] || "menu" : "menu"
    readonly property string middleClick: gnome ? portal["action-middle-click-titlebar"] || "none" : "none"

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
    readonly property bool mac: Qt.platform.pluginName === "cocoa" || !!hints.macTitlebar
    readonly property string titlebar: mac ? "system" : automatic ? frame
        : Store.config.titlebarMode === "TITLEBAR_MODE_SYSTEM" ? "system"
        : Store.config.titlebarMode === "TITLEBAR_MODE_OFF" ? "off" : "custom"

    function shadowMargin(custom, visibility, tiled, compactWindow) {
        return custom && hints.waylandFrame && !tiled && !compactWindow && visibility === Window.Windowed ? 24 : 0
    }

    // Qt has no generic corner-radius metric. Use a desktop convention unless Hyprland supplies one.
    readonly property int windowRadius: gnome ? 15 : radius
    readonly property int radius: gnome ? 12 : plasma ? 5 : -1
}
