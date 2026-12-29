import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: card
    readonly property alias headingItem: headingRow
    property string title
    property bool resettable: false
    property bool collapsed: false
    readonly property bool searching: !!parent?.searching
    readonly property bool expanded: !collapsed || searching
    function requestReset() {
        Nav.prompt({title: Api.t("reset_section", {section:title}), text: Api.t("reset_section_confirm", {section:title}),
            icon:"refresh", confirm:Api.t("reset_home"), done:() => card.reset()})
    }
    signal reset()
    property string footer
    default property alias rows: body.data

    Layout.fillWidth: true
    spacing: 8

    Item {
        id: headingRow
        Layout.fillWidth: true
        implicitHeight: Math.max(Theme.toolbarButton, heading.implicitHeight)
        visible: card.title.length > 0
        StateLayer {
            objectName: "sectionToggle"
            radius: Theme.material ? Theme.corner(12) : Theme.rounding.small
            label: card.title
            Accessible.checkable: true
            Accessible.checked: card.expanded
            onActivated: if (!card.searching) card.collapsed = !card.collapsed
        }
        RowLayout {
            id: heading
            anchors.fill: parent
            anchors.leftMargin: Theme.spacing.small
            anchors.rightMargin: Theme.spacing.small
            AppText {
                Layout.fillWidth: true
                text: card.title
                color: Theme.primaryText
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                wrapMode: Text.Wrap
            }
            Icon {
                name: card.expanded ? "expand_more" : "chevron_right"
                size: Theme.font.larger
                color: Theme.m3onSurfaceVariant
            }
        }
    }
    Rectangle {
        Layout.fillWidth: true
        visible: card.expanded
        implicitHeight: body.implicitHeight + (Theme.material ? 0 : Theme.spacing.small)
        radius: Theme.material ? 0 : Theme.rounding.large
        color: Theme.material ? "transparent" : Theme.surfaceContainerLow
        ColumnLayout {
            id: body
            x: 0
            y: Theme.material ? 0 : 4
            width: parent.width
            spacing: Theme.material ? 2 : 0
        }
    }
    AppText {
        Layout.fillWidth: true
        Layout.leftMargin: 4
        visible: card.expanded && card.footer.length > 0
        text: card.footer
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        wrapMode: Text.Wrap
    }
    TextButton {
        objectName: "resetSection"
        Layout.alignment: Qt.AlignRight
        visible: card.resettable && card.expanded && !card.searching
        text: Api.t("reset_section", {section:card.title})
        kind: "text"
        onClicked: card.requestReset()
    }
}
