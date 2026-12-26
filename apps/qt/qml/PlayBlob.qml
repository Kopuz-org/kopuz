pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: blob
    property real size: 56
    property bool large: false
    property color fill: Theme.material || Theme.system ? Theme.primary : Theme.m3onSurface
    property color ink: Theme.material || Theme.system ? Theme.m3onPrimary : Theme.surface
    property bool disabled: false

    readonly property real baseWidth: Theme.material ? Math.round(size * (large ? 1.35 : 1.25)) : size
    readonly property real wide: Theme.material && Theme.spatial && area.pressed ? Math.round(baseWidth + size * 0.06) : baseWidth
    readonly property real corner: !Theme.material ? size / 2 : area.pressed ? size * 0.22 : Store.playing ? size * 0.30 : size / 2

    implicitWidth: baseWidth
    implicitHeight: size
    opacity: disabled ? 0.38 : 1

    Rectangle {
        id: shape
        anchors.centerIn: parent
        width: blob.wide
        height: blob.size
        radius: blob.corner
        scale: Theme.material && Theme.spatial && area.pressed ? 0.96 : 1
        color: blob.fill

        Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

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
            size: blob.size * (Theme.material ? (blob.large ? 0.48 : 0.46) : 0.5)
            color: blob.ink
            opacity: Store.playing === (modelData === "pause") ? 1 : 0
            scale: Theme.spatial && area.pressed ? 0.96 : 1
            Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
            Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
        }
    }
}
