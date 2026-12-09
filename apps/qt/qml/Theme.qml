pragma Singleton
import QtQuick

/// Material 3 tokens. The colors start from the baseline dark scheme and follow the playing
/// song's cover, easing from one palette to the next the way a Material You wallpaper does.
Item {
    id: theme
    visible: false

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

    Behavior on primary { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onPrimary { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on primaryContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onPrimaryContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on secondary { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on secondaryContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSecondaryContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on tertiary { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on tertiaryContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onTertiaryContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surface { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceBright { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSurface { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on m3onSurfaceVariant { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerLowest { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerLow { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainer { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerHigh { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on surfaceContainerHighest { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on outline { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }
    Behavior on outlineVariant { ColorAnimation { duration: theme.anim.large; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard } }

    readonly property QtObject rounding: QtObject {
        readonly property real small: 12
        readonly property real normal: 17
        readonly property real large: 25
        readonly property real extraLarge: 32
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
        readonly property int small: 200
        readonly property int normal: 400
        readonly property int large: 600
        readonly property int extraLarge: 1000
        readonly property int fastSpatial: 350
        readonly property int defaultSpatial: 500
        readonly property int effects: 200
    }

    /// Easing curves for `Easing.BezierSpline`. The spatial ones overshoot a little, which is
    /// what makes Expressive motion feel springy.
    readonly property QtObject curve: QtObject {
        readonly property var emphasized: [0.05, 0, 2 / 15, 0.06, 1 / 6, 0.4, 5 / 24, 0.82, 0.25, 1, 1, 1]
        readonly property var emphasizedAccel: [0.3, 0, 0.8, 0.15, 1, 1]
        readonly property var emphasizedDecel: [0.05, 0.7, 0.1, 1, 1, 1]
        readonly property var standard: [0.2, 0, 0, 1, 1, 1]
        readonly property var standardAccel: [0.3, 0, 1, 1, 1, 1]
        readonly property var standardDecel: [0, 0, 0, 1, 1, 1]
        readonly property var fastSpatial: [0.42, 1.67, 0.21, 0.9, 1, 1]
        readonly property var defaultSpatial: [0.38, 1.21, 0.22, 1, 1, 1]
        readonly property var effects: [0.34, 0.8, 0.34, 1, 1, 1]
    }
}
