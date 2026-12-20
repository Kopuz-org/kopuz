pragma Singleton
import QtQuick
import Kopuz

Item {
    id: theme
    visible: false

    readonly property bool material: forced ? forced === "material" : Store.config.uiStyle === "UI_STYLE_MATERIAL3"
    readonly property bool backdrop: !material && (!!Store.config.coverArtBackground || !!Store.config.customBackgroundPath)
    property string forced: ""
    readonly property string materialFont: {
        const families = Qt.fontFamilies()
        return ["Roboto Flex", "Roboto", "Noto Sans", "Segoe UI", "Helvetica Neue", "DejaVu Sans"]
            .find(name => families.includes(name)) || Qt.application.font.family
    }
    readonly property string interfaceFont: material ? materialFont : UiPrefs.values.font || loadedFont.name || Qt.application.font.family

    FontLoader {
        id: loadedFont
        source: theme.material ? "" : Api.fileUrl(Store.config.customFontPath)
        onStatusChanged: if (status === FontLoader.Error) Store.raise(Api.t("interface_font_load_failed"), "NOTICE_LEVEL_ERROR")
    }

    readonly property string themeName: material ? "" : Store.config.theme || "default"
    readonly property bool followsCover: material
        ? UiPrefs.values.accent === "on" || (UiPrefs.values.accent === "sheet" && Nav.nowPlaying)
        : themeName === "album-art" || themeName === "system"
    property var liveColors: null
    Timer {
        interval: 1500
        repeat: true
        triggeredOnStart: true
        running: theme.themeName === "live"
        onTriggered: {
            const json = Daemon.livePalette(Store.config.liveThemePath || "")
            if (json) {
                try {
                    theme.liveColors = JSON.parse(json)
                } catch (ignored) {
                }
            }
        }
    }

    property bool easing: false
    readonly property bool still: !!Store.config.reduceAnimations || UiPrefs.values.motion === "off"
    readonly property bool reduced: UiPrefs.values.motion === "reduced"
    Component.onCompleted: settle.start()
    Timer {
        id: settle
        interval: 1500
        onTriggered: theme.easing = true
    }

    readonly property var artwork: followsCover && Store.track ? Store.track.artwork || null : null
    property var coverScheme: null
    // An empty scheme uses the Material role defaults below, including while artwork loads.
    readonly property var scheme: coverScheme || (material ? ({}) : kopuzScheme(kopuzColors()))
    onArtworkChanged: {
        coverScheme = null
        paletteDelay.restart()
    }
    Timer {
        id: paletteDelay
        interval: 150
        onTriggered: {
            const ref = theme.artwork
            if (ref)
                Api.palette(ref, palette => {
                    if (theme.artwork === ref)
                        theme.coverScheme = theme.legible(palette.dark) ? palette.dark : null
                })
        }
    }

    function kopuzColors() {
        if (themeName === "live" && liveColors)
            return Object.assign({}, Palettes.named["default"], liveColors)
        const custom = (Store.config.customThemes || {})[themeName]
        if (custom && custom.vars && custom.vars.bg)
            return Object.assign({}, Palettes.named["default"], custom.vars)
        return Palettes.named[themeName] || Palettes.named["default"]
    }

    function contrast(a, b) {
        const linear = x => x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4)
        const light = c => 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
        const x = light(Qt.color(a))
        const y = light(Qt.color(b))
        return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
    }

    function legible(colors) {
        if (!colors)
            return false
        const pairs = [
            ["onSurface", "surface"], ["onSurface", "surfaceContainer"],
            ["onSurfaceVariant", "surfaceContainerLow"], ["onSurfaceVariant", "surfaceContainer"],
            ["onPrimary", "primary"], ["onPrimaryContainer", "primaryContainer"],
            ["onSecondaryContainer", "secondaryContainer"], ["primary", "surface"]
        ]
        return pairs.every(([ink, fill]) => colors[ink] && colors[fill]
            && contrast(colors[ink], colors[fill]) >= 4.5)
    }

    function luminance(color) {
        const c = Qt.color(color)
        return 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    function mix(from, to, amount) {
        const a = Qt.color(from)
        const b = Qt.color(to)
        return Qt.rgba(a.r + (b.r - a.r) * amount, a.g + (b.g - a.g) * amount, a.b + (b.b - a.b) * amount, 1)
    }

    function inkOn(fill, colors) {
        return luminance(fill) > 0.55 ? (luminance(colors.bg) < 0.5 ? colors.bg : "#111111") : "#ffffff"
    }

    function kopuzScheme(c) {
        const bg = c.bg
        const raised = c.raised
        const text = c.text
        return {
            primary: c.accent, onPrimary: inkOn(c.accent, c),
            primaryContainer: c["accent-deep"], onPrimaryContainer: c["accent-soft"],
            secondary: c["text-muted"], onSecondary: bg,
            secondaryContainer: material ? mix(raised, c.accent, Qt.color(bg).hslLightness < 0.5 ? 0.24 : 0.16) : mix(raised, text, 0.1), onSecondaryContainer: text,
            tertiary: c.highlight, onTertiary: inkOn(c.highlight, c),
            tertiaryContainer: c["highlight-dark"], onTertiaryContainer: text,
            error: c.danger, onError: inkOn(c.danger, c),
            errorContainer: mix(bg, c.danger, 0.3), onErrorContainer: text,
            surface: bg, surfaceDim: bg, surfaceBright: mix(raised, text, 0.14),
            onSurface: text, onSurfaceVariant: c["text-muted"],
            surfaceContainerLowest: bg, surfaceContainerLow: raised, surfaceContainer: mix(bg, raised, 0.6),
            surfaceContainerHigh: mix(raised, text, 0.06), surfaceContainerHighest: mix(raised, text, 0.1),
            outline: c.surface, outlineVariant: mix(bg, text, 0.12),
            inverseSurface: text, inverseOnSurface: bg, inversePrimary: c["accent-alt"]
        }
    }

    // Hyprland only: its active border color stands in for the accent when asked to.
    readonly property string hyprAccent: Hyprland.available && UiPrefs.values.hyprAccent ? Hyprland.accent : ""
    property color primary: hyprAccent || scheme.primary || "#d0bcff"
    property color m3onPrimary: hyprAccent ? (luminance(hyprAccent) > 0.55 ? "#111111" : "#ffffff") : scheme.onPrimary || "#381e72"
    property color primaryContainer: scheme.primaryContainer || "#4f378b"
    property color m3onPrimaryContainer: scheme.onPrimaryContainer || "#eaddff"
    property color secondary: scheme.secondary || "#ccc2dc"
    property color m3onSecondary: scheme.onSecondary || "#332d41"
    property color secondaryContainer: scheme.secondaryContainer || "#4a4458"
    property color m3onSecondaryContainer: scheme.onSecondaryContainer || "#e8def8"
    property color tertiary: scheme.tertiary || "#efb8c8"
    property color m3onTertiary: scheme.onTertiary || "#492532"
    property color tertiaryContainer: scheme.tertiaryContainer || "#633b48"
    property color m3onTertiaryContainer: scheme.onTertiaryContainer || "#ffd8e4"
    readonly property color success: surface.hslLightness > 0.5 ? "#2e7d32" : "#7fd37f"
    property color error: scheme.error || "#f2b8b5"
    property color m3onError: scheme.onError || "#601410"
    property color errorContainer: scheme.errorContainer || "#8c1d18"
    property color m3onErrorContainer: scheme.onErrorContainer || "#f9dedc"
    property color surface: scheme.surface || "#141218"
    property color surfaceDim: scheme.surfaceDim || "#141218"
    property color surfaceBright: scheme.surfaceBright || "#3b383e"
    property color m3onSurface: scheme.onSurface || "#e6e0e9"
    property color m3onSurfaceVariant: scheme.onSurfaceVariant || "#cac4d0"
    property color surfaceContainerLowest: scheme.surfaceContainerLowest || "#0f0d13"
    property color surfaceContainerLow: scheme.surfaceContainerLow || "#1d1b20"
    property color surfaceContainer: scheme.surfaceContainer || "#211f26"
    property color surfaceContainerHigh: scheme.surfaceContainerHigh || "#2b2930"
    property color surfaceContainerHighest: scheme.surfaceContainerHighest || "#36343b"
    property color outline: scheme.outline || "#938f99"
    property color outlineVariant: scheme.outlineVariant || "#49454f"
    property color inverseSurface: scheme.inverseSurface || "#e6e0e9"
    property color inverseOnSurface: scheme.inverseOnSurface || "#322f35"
    property color inversePrimary: scheme.inversePrimary || "#6750a4"
    property color scrim: "#000000"
    property color shadow: "#000000"

    function alpha(color, opacity) {
        return Qt.rgba(color.r, color.g, color.b, opacity)
    }

    function tint(base, over, opacity) {
        return Qt.tint(base, alpha(over, opacity))
    }

    Behavior on primary { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onPrimary { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on primaryContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onPrimaryContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on secondary { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on secondaryContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSecondaryContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on tertiary { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on tertiaryContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onTertiaryContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surface { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceBright { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSurface { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSurfaceVariant { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerLowest { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerLow { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainer { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerHigh { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerHighest { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on outline { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on outlineVariant { enabled: theme.easing && !theme.still; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }

    // Hyprland only: its window rounding becomes the normal radius and the others scale with it.
    readonly property real hyprRounding: Hyprland.available && UiPrefs.values.hyprRounding ? Hyprland.rounding : -1
    // A container's own radius, or Hyprland's when matching it; flat containers stay flat.
    function corner(fallback) {
        return fallback > 0 && hyprRounding >= 0 ? hyprRounding : fallback
    }
    readonly property QtObject rounding: QtObject {
        readonly property real small: theme.hyprRounding >= 0 ? Math.round(theme.hyprRounding * 0.6) : theme.material ? 12 : 6
        readonly property real normal: theme.hyprRounding >= 0 ? theme.hyprRounding : theme.material ? 17 : 8
        readonly property real large: theme.hyprRounding >= 0 ? Math.round(theme.hyprRounding * 1.5) : theme.material ? 25 : 12
        readonly property real extraLarge: theme.hyprRounding >= 0 ? theme.hyprRounding * 2 : theme.material ? 32 : 16
        readonly property real full: 1000
    }

    readonly property QtObject spacing: QtObject {
        readonly property real small: 7
        readonly property real smaller: 10
        readonly property real normal: 12
        readonly property real larger: 15
        readonly property real large: 20
        readonly property real extraLarge: 28
    }

    readonly property QtObject font: QtObject {
        readonly property real small: 11
        readonly property real smaller: 12
        readonly property real normal: 13
        readonly property real larger: 15
        readonly property real large: 18
        readonly property real title: 22
        readonly property real headline: 30
        readonly property real display: 44
    }

    readonly property QtObject anim: QtObject {
        readonly property int small: theme.still ? 0 : theme.reduced ? 100 : theme.material ? 200 : 150
        readonly property int normal: theme.still ? 0 : theme.reduced ? 100 : theme.material ? 400 : 250
        readonly property int large: theme.still ? 0 : theme.reduced ? 100 : theme.material ? 600 : 400
        readonly property int extraLarge: theme.still ? 0 : theme.reduced ? 100 : 1000
        readonly property int fastSpatial: theme.still ? 0 : theme.reduced ? 0 : theme.material ? 350 : 180
        readonly property int defaultSpatial: theme.still ? 0 : theme.reduced ? 0 : theme.material ? 500 : 280
        readonly property int effects: theme.still ? 0 : theme.reduced ? 100 : 200
    }

    readonly property QtObject curve: QtObject {
        readonly property var emphasized: [0.05, 0, 2 / 15, 0.06, 1 / 6, 0.4, 5 / 24, 0.82, 0.25, 1, 1, 1]
        readonly property var emphasizedAccel: [0.3, 0, 0.8, 0.15, 1, 1]
        readonly property var emphasizedDecel: [0.05, 0.7, 0.1, 1, 1, 1]
        readonly property var standard: [0.2, 0, 0, 1, 1, 1]
        readonly property var standardAccel: [0.3, 0, 1, 1, 1, 1]
        readonly property var standardDecel: [0, 0, 0, 1, 1, 1]
        readonly property var fastSpatial: theme.material ? [0.42, 1.67, 0.21, 0.9, 1, 1] : [0.2, 0, 0, 1, 1, 1]
        readonly property var defaultSpatial: theme.material ? [0.38, 1.21, 0.22, 1, 1, 1] : [0.2, 0, 0, 1, 1, 1]
        readonly property var effects: [0.34, 0.8, 0.34, 1, 1, 1]
    }
}
