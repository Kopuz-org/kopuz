import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

/// A Material menu: a rounded surface of entries that grows open from its corner. Each entry is
/// `{ label, icon?, checked?, submenu?, action }`, or `{ divider: true }`.
Popup {
    id: menu
    property var entries: []

    width: 248
    padding: 8
    modal: false
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    transformOrigin: Popup.TopLeft

    enter: Transition {
        NumberAnimation { property: "scale"; from: 0.85; to: 1; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial }
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.effects }
    }
    exit: Transition {
        NumberAnimation { property: "scale"; to: 0.92; duration: Theme.anim.small; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standardAccel }
        NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.small }
    }

    background: Rectangle {
        radius: Theme.rounding.normal
        color: Theme.surfaceContainer
        border.width: 1
        border.color: Theme.alpha(Theme.outlineVariant, 0.6)
    }

    contentItem: ColumnLayout {
        spacing: 0

        Repeater {
            model: menu.entries
            delegate: Loader {
                required property var modelData
                Layout.fillWidth: true
                sourceComponent: modelData.divider ? divider : entry
                property var option: modelData
            }
        }
    }

    Component {
        id: divider
        Item {
            implicitHeight: 9
            Rectangle {
                anchors.centerIn: parent
                width: parent.width - 8
                height: 1
                color: Theme.outlineVariant
            }
        }
    }

    Component {
        id: entry
        Item {
            implicitHeight: 42
            Rectangle {
                anchors.fill: parent
                radius: Theme.rounding.small
                color: option.checked ? Theme.secondaryContainer : "transparent"
                StateLayer {
                    radius: parent.radius
                    onClicked: {
                        const run = option.action
                        menu.close()
                        if (run)
                            Qt.callLater(run)
                    }
                }
            }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 12
                Icon {
                    visible: !!option.icon
                    name: option.icon || ""
                    size: 20
                    color: option.checked ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                }
                Text {
                    Layout.fillWidth: true
                    text: option.label || ""
                    color: option.checked ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    font.pixelSize: Theme.font.normal
                    elide: Text.ElideRight
                }
                Icon {
                    visible: !!option.submenu
                    name: "chevron_right"
                    size: 18
                    color: Theme.m3onSurfaceVariant
                }
                Icon {
                    visible: !!option.checked
                    name: "check"
                    size: 18
                    color: Theme.m3onSecondaryContainer
                }
            }
        }
    }
}
