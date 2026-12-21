import QtQuick
import QtQuick.Layouts

Rectangle {
    id: group
    property var options: []
    property var value
    signal chosen(var value)

    implicitHeight: Math.max(40, Theme.font.normal + 20)
    implicitWidth: Math.max(180, Math.min(360, options.length * Math.max(96, Theme.font.normal * 7)))
    opacity: enabled ? 1 : 0.38
    radius: Theme.corner(Math.max(0, height / 2))
    color: "transparent"
    border.width: 1
    border.color: Theme.outline

    RowLayout {
        anchors.fill: parent
        spacing: 0
        Repeater {
            id: segments
            model: group.options
            delegate: Item {
                id: segment
                required property var modelData
                required property int index
                readonly property bool selected: modelData.value === group.value
                property alias target: target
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
                        id: target
                        label: segment.modelData.label
                        focusable: segment.selected || (!segment.index && !group.options.some(item => item.value === group.value))
                        Accessible.checked: segment.selected
                        Keys.onShortcutOverride: event => event.accepted = isPress(event) || Nav.boundary(event)
                            || (event.modifiers === Qt.NoModifier && [Qt.Key_Left, Qt.Key_Right].includes(event.key))
                        Keys.onPressed: event => {
                            if (event.modifiers !== Qt.NoModifier) return
                            let next = segment.index
                            const direction = LayoutMirroring.enabled ? -1 : 1
                            if (event.key === Qt.Key_Left) next -= direction
                            else if (event.key === Qt.Key_Right) next += direction
                            else if (event.key === Qt.Key_Home) next = 0
                            else if (event.key === Qt.Key_End) next = segments.count - 1
                            else return
                            event.accepted = true
                            const row = segments.itemAt(Math.max(0, Math.min(next, segments.count - 1)))
                            if (row) row.target.forceActiveFocus(Qt.TabFocusReason)
                        }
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
                    width: Math.min(implicitWidth, Math.max(0, segment.width - 12))
                    spacing: 6
                    Icon {
                        name: "check"
                        size: segment.selected ? 18 : 0
                        visible: size > 0
                        color: Theme.m3onSecondaryContainer
                        Behavior on size { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                    }
                    AppText {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignHCenter
                        text: segment.modelData.label
                        color: segment.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                        font.pixelSize: Theme.font.normal
                        font.weight: Font.Medium
                    }
                }
            }
        }
    }
}
