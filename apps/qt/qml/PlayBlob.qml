import QtQuick

/// Play and pause. Under Material it is shaped the way the GPUI Material skin shapes it: a circle
/// while paused that stretches into a 1.25 wide rounded square with 0.30 corners while playing,
/// springing between. The Kopuz look keeps it a plain circle in the text color.
Item {
    id: blob
    property real size: 56
    property color fill: Theme.material ? Theme.primary : Theme.m3onSurface
    property color ink: Theme.material ? Theme.m3onPrimary : Theme.surface
    property bool disabled: false

    readonly property real wide: Store.playing && Theme.material ? size * 1.25 : size
    readonly property real corner: !Theme.material ? size / 2 : area.pressed ? size * 0.22 : Store.playing ? size * 0.30 : size / 2

    implicitWidth: Theme.material ? size * 1.25 : size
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
