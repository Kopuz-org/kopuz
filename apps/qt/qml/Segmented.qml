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
    border.width: Theme.material ? 0 : 1
    border.color: Theme.outline

    RowLayout {
        anchors.fill: parent
        spacing: Theme.material ? 2 : 0
        Repeater {
            id: segments
            model: group.options
            delegate: Item {
                id: segment
                required property var modelData
                required property int index
                readonly property bool selected: modelData.value === group.value
                readonly property color ink: Theme.material ? (selected ? Theme.m3onSecondary : Theme.m3onSecondaryContainer)
                    : selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                property alias target: target
                Layout.fillWidth: true
                Layout.fillHeight: true

                Rectangle {
                    id: bg
                    objectName: "segmentBackground." + segment.index
                    anchors.fill: parent
                    anchors.margins: Theme.material ? 0 : 1
                    color: Theme.material ? (segment.selected ? Theme.secondary : Theme.secondaryContainer) : segment.selected ? Theme.secondaryContainer : "transparent"
                    radius: Math.max(0, Theme.material ? group.radius : group.radius - 1)
                    readonly property int position: LayoutMirroring.enabled ? group.options.length - 1 - segment.index : segment.index
                    readonly property real inner: !Theme.material ? 0 : target.pressed ? Math.min(4, radius) : segment.selected ? radius : Math.min(8, radius)
                    topLeftRadius: position === 0 ? radius : inner
                    bottomLeftRadius: topLeftRadius
                    topRightRadius: position === group.options.length - 1 ? radius : inner
                    bottomRightRadius: topRightRadius
                    Behavior on color {
                        ColorAnimation {
                            duration: Theme.anim.effects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.effects
                        }
                    }
                    Behavior on topLeftRadius {
                        NumberAnimation {
                            duration: Theme.anim.fastSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastSpatial
                        }
                    }
                    Behavior on topRightRadius {
                        NumberAnimation {
                            duration: Theme.anim.fastSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastSpatial
                        }
                    }
                    StateLayer {
                        id: target
                        label: segment.modelData.label
                        color: segment.ink
                        focusable: segment.selected || (!segment.index && !group.options.some(item => item.value === group.value))
                        Accessible.checked: segment.selected
                        Keys.onShortcutOverride: event => event.accepted = isPress(event) || Nav.boundary(event)
                            || (Nav.plain(event) && [Qt.Key_Left, Qt.Key_Right].includes(event.key))
                        Keys.onPressed: event => {
                            if (!Nav.plain(event)) return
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
                    visible: !Theme.material && segment.index > 0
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
                        size: segment.selected ? (Theme.material ? 20 : 18) : 0
                        visible: size > 0
                        color: segment.ink
                        Behavior on size { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                    }
                    AppText {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignHCenter
                        text: segment.modelData.label
                        color: segment.ink
                        font.pixelSize: Theme.font.normal
                        font.weight: Font.Medium
                    }
                }
            }
        }
    }
}
