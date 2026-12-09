import QtQuick
import QtQuick.Layouts

/// One category of settings: its cards in a column no wider than reads well, scrolling as one.
ScrollPage {
    id: pane
    default property alias cards: column.data
    gap: 0

    ColumnLayout {
        id: column
        Layout.fillWidth: true
        Layout.maximumWidth: 760
        Layout.leftMargin: 12
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.topMargin: 52
        spacing: 28
    }
}
