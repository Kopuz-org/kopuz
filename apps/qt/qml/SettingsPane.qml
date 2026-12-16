import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: pane
    default property alias cards: column.data
    gap: 0
    readonly property bool searching: !!parent?.filtering

    function matches(query, section) {
        const found = []
        for (const card of column.children) {
            if (!card.visible || !card.rows)
                continue
            for (const target of [card, ...Array.from(card.rows)]) {
                if (!target || !target.visible || !target.title)
                    continue
                const labels = (target.options || []).map(option => option.label)
                if ([target.title, target.subtitle, ...labels].some(label => label && label.toLowerCase().includes(query)))
                    found.push({ section, label: target.title, target, card })
            }
        }
        return found
    }

    function reveal(target) {
        const y = target.mapToItem(contentItem, 0, 0).y
        contentY = Math.max(0, Math.min(contentHeight - height, y - 28))
        flash.parent = target
        highlight.restart()
    }

    property Rectangle flash: Rectangle {
        anchors.fill: parent
        radius: 16
        color: Theme.primary
        opacity: 0
        z: 2
        SequentialAnimation on opacity {
            id: highlight
            running: false
            PropertyAction { value: 0.18 }
            PauseAnimation { duration: 700 }
            NumberAnimation { to: 0; duration: Theme.anim.normal }
        }
    }

    ColumnLayout {
        id: column
        readonly property bool searching: pane.searching
        Layout.fillWidth: true
        Layout.maximumWidth: 760
        Layout.leftMargin: Theme.spacing.normal
        Layout.rightMargin: Theme.spacing.normal
        Layout.preferredWidth: 760
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 8
        spacing: Theme.spacing.large
    }
}
