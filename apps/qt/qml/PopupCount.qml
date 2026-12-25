import QtQuick

// Counts an open popup so pages and tooltips behind it stay still.
QtObject {
    required property bool shown
    onShownChanged: Nav.openPopups += shown ? 1 : -1
    Component.onDestruction: shown = false
}
