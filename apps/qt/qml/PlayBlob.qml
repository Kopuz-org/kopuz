pragma ComponentBehavior: Bound
import QtQuick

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
        border.width: Theme.contrast(blob.fill, Theme.chrome) < 3 ? 1 : 0
        border.color: Theme.primaryIndicator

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
            size: blob.size * 0.46
            color: blob.ink
            opacity: Store.playing === (modelData === "pause") ? 1 : 0
            scale: Theme.spatial && area.pressed ? 0.96 : 1
            Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
            Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        }
    }
}
