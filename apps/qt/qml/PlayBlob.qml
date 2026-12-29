pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: blob
    property real size: 56
    property bool large: false
    property color fill: Theme.material || Theme.system ? Theme.primary : Theme.m3onSurface
    property color ink: Theme.material || Theme.system ? Theme.m3onPrimary : Theme.surface
    property bool disabled: false

    readonly property real baseWidth: Theme.material ? Math.round(size * (size >= 96 ? 1.33 : 1.3)) : size
    readonly property real wide: Theme.material && Theme.spatial && area.pressed ? Math.round(baseWidth * 1.15) : baseWidth
    readonly property real corner: !Theme.material ? size / 2 : area.pressed ? Theme.pressedCorner(size) : Store.playing ? Theme.selectedCorner(size) : size / 2

    implicitWidth: baseWidth
    implicitHeight: size
    opacity: disabled ? 0.38 : 1

    Rectangle {
        id: shape
        anchors.centerIn: parent
        width: blob.wide
        height: blob.size
        radius: blob.corner
        color: Theme.material && blob.disabled ? Theme.alpha(Theme.m3onSurface, 0.26) : blob.fill

        Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

        StateLayer {
            id: area
            radius: shape.radius
            color: blob.ink
            disabled: blob.disabled
            label: Store.playing ? Api.t("pause") : Api.t("play")
            onActivated: Store.toggle()
        }
    }

    Tooltip { shown: area.containsMouse || area.activeFocus; text: Commands.tip("player.toggle", area.label) }
    Repeater {
        model: ["play", "pause"]
        delegate: Icon {
            required property string modelData
            anchors.centerIn: parent
            name: modelData
            size: !Theme.material ? blob.size * 0.5 : blob.size >= 96 ? 32 : 24
            color: Theme.material && blob.disabled ? Theme.m3onSurface : blob.ink
            opacity: Store.playing === (modelData === "pause") ? 1 : 0
            scale: !Theme.material && Theme.spatial && area.pressed ? 0.96 : 1
            Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
            Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        }
    }
}
