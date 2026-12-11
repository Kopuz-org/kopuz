import QtQuick
import QtQuick.Layouts

/// A Material 3 segmented button: a pill split into choices, the chosen one filled with the
/// secondary container and a check that grows in.
Rectangle {
    id: group
    property var options: []
    property var value
    signal chosen(var value)

    implicitHeight: 40
    implicitWidth: 320
    radius: height / 2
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
                    anchors.fill: parent
                    anchors.margins: 1
                    color: segment.selected ? Theme.secondaryContainer : "transparent"
                    topLeftRadius: segment.index === 0 ? height / 2 : 0
                    bottomLeftRadius: segment.index === 0 ? height / 2 : 0
                    topRightRadius: segment.index === group.options.length - 1 ? height / 2 : 0
                    bottomRightRadius: segment.index === group.options.length - 1 ? height / 2 : 0
                    Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                    StateLayer {
                        onClicked: group.chosen(segment.modelData.value)
                    }
                }
                Rectangle {
                    visible: segment.index > 0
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
                    Text {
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
