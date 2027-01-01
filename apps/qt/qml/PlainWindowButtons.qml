import QtQuick
import QtQuick.Layouts

// The window buttons where no desktop's own set is drawn.
RowLayout {
    id: group
    required property var host
    visible: host.customTitle && !Desktop.gnome && !Desktop.plasma
    Layout.rightMargin: 8
    spacing: 4
    IconButton { icon: "remove"; size: 32; tip: Api.t("minimize"); onClicked: group.host.showMinimized() }
    IconButton {
        icon: "open_full"
        size: 32
        tip: group.host.visibility === Window.Maximized ? Api.t("restore_window") : Api.t("maximize")
        onClicked: group.host.toggleMaximized()
    }
    IconButton {
        icon: "close"
        kind: "filled"
        filledColor: containsMouse ? Theme.errorFill : Theme.secondaryContainer
        iconColor: containsMouse ? Theme.m3onError : Theme.m3onSecondaryContainer
        size: 32
        tip: Api.t("close")
        onClicked: group.host.close()
    }
}
