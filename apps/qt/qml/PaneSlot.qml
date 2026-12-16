import QtQuick
import QtQuick.Layouts

// Reserve only the revealed width. The contents keep their natural size while sliding.
Item {
    id: slot
    required property bool open
    required property real span
    property bool resizing: false
    property real extent: open ? span : 0
    Behavior on extent {
        enabled: !slot.resizing && Theme.spatial
        NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic }
    }
    visible: extent > 0
    clip: true
    Layout.preferredWidth: extent
    Layout.minimumWidth: 0
    Layout.minimumHeight: 0
    Layout.fillHeight: true
}
