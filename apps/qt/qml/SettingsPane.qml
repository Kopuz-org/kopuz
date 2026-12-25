import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: pane
    default property alias cards: column.data
    gap: 0
    topPadding: parent?.tight ? 0 : Theme.spacing.extraLarge
    scrollEdges.sideInset: Math.max(0, (width - column.width) / 2)
    readonly property bool searching: !!parent?.filtering

    function matches(query, section) {
        const found = []
        const scanCard = card => {
            if (!card || !card.visible) return
            if (!card.rows) {
                for (const child of card.children)
                    scanCard(child)
                return
            }
            const cardLabel = card.title || (card.integration ? Api.text(card.integration.name) : "")
            if (cardLabel && cardLabel.toLowerCase().includes(query))
                found.push({ section, label: cardLabel, target: card, card })
            for (const target of Array.from(card.rows)) {
                if (!target || !target.visible)
                    continue
                const label = target.title || target.label || ""
                if (!label) continue
                const subtitle = target.subtitle || target.help || ""
                const labels = (target.options || []).map(option => option.label ? (typeof option.label === "string" ? option.label : Api.text(option.label)) : "")
                if ([label, subtitle, ...labels].some(text => text && text.toLowerCase().includes(query)))
                    found.push({ section, label, target, card })
            }
        }
        for (const child of column.children)
            scanCard(child)
        return found
    }

    function positionHighlight() {
        if (!flash.parent || !highlight.running || moving) return
        const y = flash.parent.mapToItem(contentItem, 0, 0).y
        contentY = Math.max(0, Math.min(contentHeight - height, y - Theme.spacing.extraLarge))
    }
    function reveal(target) {
        flash.parent = target.headingItem || target
        highlight.restart()
        Qt.callLater(positionHighlight)
    }
    // A row can wrap during the first layout pass after a category change.
    onBodyHeightChanged: if (highlight.running) Qt.callLater(positionHighlight)
    onMovementStarted: {
        highlight.stop()
        flash.opacity = 0
    }

    property Rectangle flash: Rectangle {
        anchors.fill: parent
        radius: Theme.rounding.large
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
        Layout.maximumWidth: Theme.material ? 840 : 760
        Layout.leftMargin: Theme.spacing.normal
        Layout.rightMargin: Theme.spacing.normal
        Layout.preferredWidth: Theme.material ? 840 : 760
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 8
        spacing: Theme.spacing.large
    }
}
