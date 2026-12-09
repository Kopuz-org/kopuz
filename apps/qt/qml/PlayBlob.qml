import QtQuick

/// Play and pause, shaped the way the GPUI Material skin shapes it: a circle while paused that
/// stretches into a 1.25 wide rounded square with 0.30 corners while playing, springing between.
Item {
    id: blob
    property real size: 56
    property color fill: Theme.primary
    property color ink: Theme.m3onPrimary
    property bool disabled: false

    readonly property real wide: Store.playing ? size * 1.25 : size
    readonly property real corner: area.pressed ? size * 0.22 : Store.playing ? size * 0.30 : size / 2

    implicitWidth: size * 1.25
    implicitHeight: size
    opacity: disabled ? 0.38 : 1

    Rectangle {
        id: shape
        anchors.centerIn: parent
        width: blob.wide
        height: blob.size
        radius: blob.corner
        color: blob.fill

        Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

        StateLayer {
            id: area
            radius: shape.radius
            color: blob.ink
            disabled: blob.disabled
            onClicked: Store.toggle()
        }
    }

    Icon {
        anchors.centerIn: parent
        name: Store.playing ? "pause" : "play"
        size: blob.size * 0.46
        color: blob.ink
        scale: area.pressed ? 0.86 : 1
        Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
    }
}
