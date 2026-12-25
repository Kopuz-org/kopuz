import QtQuick
import QtQuick.Layouts

// Reserve the pane width in one layout pass so opening or closing never reflows
// the main page every frame. Child surfaces handle their own GPU slide motion.
Item {
    id: slot
    required property bool open
    required property real span
    property bool resizing: false
    readonly property real extent: open ? span : 0
    visible: extent > 0
    clip: true
    Layout.preferredWidth: extent
    Layout.minimumWidth: 0
    Layout.minimumHeight: 0
    Layout.fillHeight: true
}
