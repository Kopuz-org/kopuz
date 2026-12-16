import QtQuick
import Kopuz

// Hyprland only: global shortcuts and the colors export.
// Nothing here runs unless Hyprland.available.
QtObject {
    id: hypr
    required property var window

    readonly property var shortcuts: HyprlandShortcuts.list
    // A string, so an unrelated preference changing does not bind them all again.
    readonly property string bound: Hyprland.available && UiPrefs.values.hyprShortcuts ? JSON.stringify(shortcuts) : "[]"
    onBoundChanged: rebind.restart()
    property Timer rebind: Timer {
        interval: 500
        onTriggered: Hyprland.bindShortcuts(hypr.bound)
    }
    Component.onCompleted: if (Hyprland.available) rebind.restart()

    function toggleWindow() {
        if (!window.visible) {
            window.show()
            window.raise()
            window.requestActivate()
        } else if (window.active) {
            window.hide()
        } else {
            window.raise()
            window.requestActivate()
        }
    }

    property Connections pressed: Connections {
        target: Hyprland.available ? Hyprland : null
        function onShortcut(id) {
            if (id === "app.window")
                hypr.toggleWindow()
            else if (id === "hyprland.lyrics")
                UiPrefs.set("hyprLyrics", !UiPrefs.values.hyprLyrics)
            else
                Commands.run(id)
        }
    }

    readonly property var exported: Hyprland.available && UiPrefs.values.hyprExport ? ({
        primary: Theme.primary, onPrimary: Theme.m3onPrimary,
        primaryContainer: Theme.primaryContainer, onPrimaryContainer: Theme.m3onPrimaryContainer,
        secondary: Theme.secondary, secondaryContainer: Theme.secondaryContainer,
        tertiary: Theme.tertiary, error: Theme.error,
        surface: Theme.surface, surfaceContainer: Theme.surfaceContainer,
        surfaceContainerHigh: Theme.surfaceContainerHigh,
        onSurface: Theme.m3onSurface, onSurfaceVariant: Theme.m3onSurfaceVariant,
        outline: Theme.outline, outlineVariant: Theme.outlineVariant
    }) : null
    function hex(value) {
        const color = Qt.color(value)
        const part = channel => Math.round(channel * 255).toString(16).padStart(2, "0")
        return "#" + part(color.r) + part(color.g) + part(color.b)
    }
    onExportedChanged: if (exported) settle.restart()
    // Colors ease from one cover to the next; write once they have arrived.
    property Timer settle: Timer {
        interval: 900
        onTriggered: {
            if (!hypr.exported)
                return
            const colors = {}
            for (const role of Object.keys(hypr.exported))
                colors[role] = hypr.hex(hypr.exported[role])
            const error = Hyprland.exportColors(JSON.stringify(colors))
            if (error)
                console.warn("could not export colors:", error)
        }
    }
}
