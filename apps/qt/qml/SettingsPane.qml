import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: pane
    default property alias cards: column.data
    gap: 0

    function matches(query, section) {
        const found = []
        for (const card of column.children) {
            if (!card.visible || !card.rows)
                continue
            for (const target of [card, ...Array.from(card.rows)]) {
                if (!target || !target.visible || !target.title)
                    continue
                const labels = (target.options || []).map(option => option.label)
                if ([target.title, ...labels].some(label => label && label.toLowerCase().includes(query)))
                    found.push({ section, label: target.title, target })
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
        Layout.fillWidth: true
        Layout.maximumWidth: 760
        Layout.leftMargin: 12
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.preferredWidth: 760
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 8
        spacing: 28
    }
}
