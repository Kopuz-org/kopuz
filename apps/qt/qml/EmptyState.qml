import QtQuick
import QtQuick.Layouts
import QtQuick.Shapes

ColumnLayout {
    id: empty
    property string icon: "note"
    property string title
    property string detail
    property string actionLabel: error ? Api.t("retry_now") : ""
    property bool error: false
    signal action()

    Accessible.role: error ? Accessible.AlertMessage : Accessible.StaticText
    Accessible.name: [title, detail].filter(Boolean).join(". ")
    spacing: Theme.spacing.smaller
    readonly property real room: Math.max(0, Math.min(420, parent ? parent.width - 32 : 420))
    width: room
    Layout.fillWidth: false
    Layout.preferredWidth: room

    Item {
        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: Theme.material ? 64 : 72
        Layout.preferredHeight: Layout.preferredWidth

        Shape {
            visible: Theme.material
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                fillColor: empty.error ? Theme.errorContainer : Theme.secondaryContainer
                strokeWidth: -1
                PathPolyline {
                    path: {
                        const pts = []
                        const half = 32
                        const steps = 72
                        const radius = 31
                        for (let i = 0; i <= steps; i++) {
                            const angle = i / steps * Math.PI * 2
                            const r = radius * (0.90 + 0.10 * Math.cos(angle * 8))
                            pts.push(Qt.point(half + Math.cos(angle) * r, half + Math.sin(angle) * r))
                        }
                        return pts
                    }
                }
            }
        }

        Rectangle {
            visible: !Theme.material
            anchors.fill: parent
            radius: width / 2
            color: empty.error ? Theme.errorContainer : Theme.surfaceContainerHigh
        }

        Icon {
            anchors.centerIn: parent
            name: empty.error ? "error" : empty.icon
            size: Theme.material ? 28 : 32
            color: empty.error ? Theme.m3onErrorContainer : (Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant)
        }
    }
    AppText {
        Layout.fillWidth: true
        Layout.topMargin: Theme.material ? 10 : 6
        visible: text.length > 0
        text: empty.title
        color: Theme.m3onSurface
        font.pixelSize: Theme.material ? Theme.font.title : Theme.font.large
        font.weight: Theme.weighted(Font.DemiBold, Theme.material ? Theme.font.title : Theme.font.large)
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
    }
    AppText {
        Layout.fillWidth: true
        visible: text.length > 0
        text: empty.detail
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        maximumLineCount: 4
        elide: Text.ElideRight
    }
    TextButton {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: Theme.material ? 10 : 6
        visible: empty.actionLabel.length > 0
        kind: Theme.material ? "filled" : "tonal"
        text: empty.actionLabel
        onClicked: empty.action()
    }
}
