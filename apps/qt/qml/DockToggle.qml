import QtQuick

IconButton {
    objectName: "toggleDock"
    kind: Theme.material ? "tonal" : "standard"
    icon: "queue"
    size: Theme.toolbarButton
    toggle: true
    checked: !!Nav.pane
    tip: Api.t(checked ? "hide_side_panel" : "up_next")
    onClicked: {
        if (checked) Nav.pane = ""
        else Nav.openDock("queue")
    }
}
