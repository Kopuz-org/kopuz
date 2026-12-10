pragma Singleton
import QtQuick

/// The window's tokens, named by Material 3's roles. Two styles fill them: Kopuz, the original
/// look, from the chosen Kopuz theme's thirteen colors with tight corners and plain motion; and
/// Material 3 Expressive, whose colors follow the playing song's cover the way a Material You
/// wallpaper does. `ui_style` picks between them and Kopuz is the default.
Item {
    id: theme
    visible: false

    /// Whether the window is drawn in Material 3 Expressive rather than the original Kopuz look.
    readonly property bool material: forced ? forced === "material" : Store.config.uiStyle === "UI_STYLE_MATERIAL3"
    /// A style the `--page style:<name>` test route pins, whatever the setting says.
    property string forced: ""
    readonly property string themeName: Store.config.theme || "default"
    /// Whether the colors come from the playing song's cover rather than a fixed palette.
    readonly property bool followsCover: material || themeName === "album-art"
    readonly property string paletteKey: material + "|" + themeName + "|" + JSON.stringify((Store.config.customThemes || {})[themeName] || null)
    onPaletteKeyChanged: restyle.restart()
    /// Colors ease from one palette to the next, but not into the first.
    property bool easing: false
    Component.onCompleted: {
        applyKopuz(kopuzColors())
        settle.start()
    }
    Timer {
        id: settle
        interval: 1500
        onTriggered: theme.easing = true
    }

    Timer {
        id: restyle
        interval: 0
        onTriggered: {
            if (theme.followsCover)
                Store.recolor()
            else
                theme.applyKopuz(theme.kopuzColors())
        }
    }

    /// The thirteen colors of the chosen Kopuz theme: a custom one, a built-in one, or the default.
    function kopuzColors() {
        const custom = (Store.config.customThemes || {})[themeName]
        if (custom && custom.vars && custom.vars.bg)
            return Object.assign({}, Palettes.named["default"], custom.vars)
        return Palettes.named[themeName] || Palettes.named["default"]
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

    /// The text that reads on `fill`: the palette's dark ground on a light fill, white otherwise.
    function inkOn(fill, colors) {
        return luminance(fill) > 0.55 ? (luminance(colors.bg) < 0.5 ? colors.bg : "#111111") : "#ffffff"
    }

    /// Spread a Kopuz theme's colors over the roles every component draws with.
    function applyKopuz(c) {
        const bg = c.bg
        const raised = c.raised
        const text = c.text
        apply({
            primary: c.accent, onPrimary: inkOn(c.accent, c),
            primaryContainer: c["accent-deep"], onPrimaryContainer: c["accent-soft"],
            secondary: c["text-muted"], onSecondary: bg,
            secondaryContainer: mix(raised, text, 0.1), onSecondaryContainer: text,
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
        })
    }

    property color primary: "#d0bcff"
    property color m3onPrimary: "#381e72"
    property color primaryContainer: "#4f378b"
    property color m3onPrimaryContainer: "#eaddff"
    property color secondary: "#ccc2dc"
    property color m3onSecondary: "#332d41"
    property color secondaryContainer: "#4a4458"
    property color m3onSecondaryContainer: "#e8def8"
    property color tertiary: "#efb8c8"
    property color m3onTertiary: "#492532"
    property color tertiaryContainer: "#633b48"
    property color m3onTertiaryContainer: "#ffd8e4"
    property color error: "#f2b8b5"
    property color m3onError: "#601410"
    property color errorContainer: "#8c1d18"
    property color m3onErrorContainer: "#f9dedc"
    property color surface: "#141218"
    property color surfaceDim: "#141218"
    property color surfaceBright: "#3b383e"
    property color m3onSurface: "#e6e0e9"
    property color m3onSurfaceVariant: "#cac4d0"
    property color surfaceContainerLowest: "#0f0d13"
    property color surfaceContainerLow: "#1d1b20"
    property color surfaceContainer: "#211f26"
    property color surfaceContainerHigh: "#2b2930"
    property color surfaceContainerHighest: "#36343b"
    property color outline: "#938f99"
    property color outlineVariant: "#49454f"
    property color inverseSurface: "#e6e0e9"
    property color inverseOnSurface: "#322f35"
    property color inversePrimary: "#6750a4"
    property color scrim: "#000000"
    property color shadow: "#000000"

    readonly property var colorNames: [
        "primary", "onPrimary", "primaryContainer", "onPrimaryContainer",
        "secondary", "onSecondary", "secondaryContainer", "onSecondaryContainer",
        "tertiary", "onTertiary", "tertiaryContainer", "onTertiaryContainer",
        "error", "onError", "errorContainer", "onErrorContainer",
        "surface", "surfaceDim", "surfaceBright", "onSurface", "onSurfaceVariant",
        "surfaceContainerLowest", "surfaceContainerLow", "surfaceContainer",
        "surfaceContainerHigh", "surfaceContainerHighest", "outline", "outlineVariant",
        "inverseSurface", "inverseOnSurface", "inversePrimary"
    ]

    /// Take every color a scheme names; the behaviors below ease each one over.
    function apply(scheme) {
        if (!scheme)
            return
        for (const name of colorNames) {
            if (scheme[name])
                theme[name.startsWith("on") ? "m3" + name : name] = scheme[name]
        }
    }

    function alpha(color, opacity) {
        return Qt.rgba(color.r, color.g, color.b, opacity)
    }

    /// A state layer over `base`: hover 8%, focus and press 10%, as Material specifies.
    function tint(base, over, opacity) {
        return Qt.tint(base, alpha(over, opacity))
    }

    Behavior on primary { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onPrimary { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on primaryContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onPrimaryContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on secondary { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on secondaryContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSecondaryContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on tertiary { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on tertiaryContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onTertiaryContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surface { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceBright { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSurface { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSurfaceVariant { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerLowest { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerLow { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainer { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerHigh { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerHighest { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on outline { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on outlineVariant { enabled: theme.easing; ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }

    readonly property QtObject rounding: QtObject {
        readonly property real small: theme.material ? 12 : 6
        readonly property real normal: theme.material ? 17 : 8
        readonly property real large: theme.material ? 25 : 12
        readonly property real extraLarge: theme.material ? 32 : 16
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

    /// Durations in milliseconds, Material 3 Expressive's.
    readonly property QtObject anim: QtObject {
        readonly property int small: theme.material ? 200 : 150
        readonly property int normal: theme.material ? 400 : 250
        readonly property int large: theme.material ? 600 : 400
        readonly property int extraLarge: 1000
        readonly property int fastSpatial: theme.material ? 350 : 180
        readonly property int defaultSpatial: theme.material ? 500 : 280
        readonly property int effects: 200
    }

    /// Easing curves for `Easing.BezierSpline`. Under Material the spatial ones overshoot a little,
    /// which is what makes Expressive motion feel springy; the Kopuz look settles without it.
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
