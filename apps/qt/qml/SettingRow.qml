import QtQuick
import QtQuick.Layouts

Item {
    id: row
    property string title
    property string subtitle
    property string preference
    property string setting
    property string lockKey: setting
    property bool disabled: false
    default property alias control: end.data

    readonly property string lock: lockKey ? Store.lockFor(lockKey) : ""
    readonly property bool inactive: disabled || lock.length > 0
    readonly property var siblings: parent ? Array.from(parent.visibleChildren) : []
    readonly property int siblingIndex: siblings.indexOf(row)
    readonly property bool firstRow: siblingIndex <= 0
    readonly property bool lastRow: siblingIndex < 0 || siblingIndex === siblings.length - 1

    Layout.fillWidth: true
    implicitHeight: Math.max(56, text.implicitHeight + 24)
    HoverHandler { id: hover }
    Rectangle {
        anchors.fill: parent
        readonly property real outer: Theme.rounding.large
        readonly property real inner: 4
        radius: Theme.material ? inner : Theme.rounding.normal
        topLeftRadius: Theme.material ? (row.firstRow ? outer : inner) : radius
        topRightRadius: topLeftRadius
        bottomLeftRadius: Theme.material ? (row.lastRow ? outer : inner) : radius
        bottomRightRadius: bottomLeftRadius
        color: Theme.material
            ? (hover.hovered ? Theme.surfaceContainer : Theme.surfaceContainerLow)
            : Theme.alpha(Theme.m3onSurface, hover.hovered ? 0.06 : 0)
        Behavior on color { ColorAnimation { duration: Theme.anim.small } }
    }

    ColumnLayout {
        id: text
        anchors.left: parent.left
        anchors.right: end.left
        anchors.leftMargin: 20
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        opacity: row.inactive ? 0.5 : 1

        AppText {
            Layout.fillWidth: true
            text: row.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        AppText {
            Layout.fillWidth: true
            visible: row.subtitle.length > 0
            text: row.subtitle
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
        }
        RowLayout {
            visible: row.lock.length > 0
            spacing: 6
            Icon {
                name: "lock"
                size: 14
                color: Theme.m3onSurfaceVariant
            }
            AppText {
                Layout.fillWidth: true
                text: row.lock
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                wrapMode: Text.Wrap
            }
        }
    }

    RowLayout {
        id: end
        anchors.right: parent.right
        anchors.rightMargin: 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8
        enabled: !row.inactive
        opacity: row.inactive ? 0.38 : 1
    }
}
