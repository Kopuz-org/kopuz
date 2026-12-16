import QtQuick
import QtQuick.Layouts

Rectangle {
    id: group
    property var options: []
    property var value
    signal chosen(var value)

    implicitHeight: 40
    implicitWidth: 320
    radius: Theme.corner(Math.max(0, height / 2))
    color: "transparent"
    border.width: 1
    border.color: Theme.outline

    RowLayout {
        anchors.fill: parent
        spacing: 0
        Repeater {
            model: group.options
            delegate: Item {
                id: segment
                required property var modelData
                required property int index
                readonly property bool selected: modelData.value === group.value
                Layout.fillWidth: true
                Layout.fillHeight: true

                Rectangle {
                    objectName: "segmentBackground." + segment.index
                    anchors.fill: parent
                    anchors.margins: 1
                    color: segment.selected ? Theme.secondaryContainer : "transparent"
                    radius: Math.max(0, group.radius - 1)
                    readonly property int position: LayoutMirroring.enabled ? group.options.length - 1 - segment.index : segment.index
                    topLeftRadius: position === 0 ? radius : 0
                    bottomLeftRadius: topLeftRadius
                    topRightRadius: position === group.options.length - 1 ? radius : 0
                    bottomRightRadius: topRightRadius
                    Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                    StateLayer {
                        label: segment.modelData.label
                        role: Accessible.RadioButton
                        onActivated: group.chosen(segment.modelData.value)
                    }
                }
                Rectangle {
                    visible: segment.index > 0
                    anchors.left: parent.left
                    width: 1
                    height: parent.height
                    color: Theme.outline
                }
                RowLayout {
                    anchors.centerIn: parent
                    spacing: 6
                    Icon {
                        name: "check"
                        size: segment.selected ? 18 : 0
                        visible: size > 0
                        color: Theme.m3onSecondaryContainer
                        Behavior on size { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                    }
                    AppText {
                        text: segment.modelData.label
                        color: segment.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                        font.pixelSize: 14
                        font.weight: Font.Medium
                    }
                }
            }
        }
    }
}
