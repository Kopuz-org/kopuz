import QtQuick
import QtQuick.Layouts

GridLayout {
    id: history
    property bool vertical: false
    property bool refresh: true
    columns: vertical ? 1 : 3
    rowSpacing: Theme.unit
    columnSpacing: Theme.unit
    IconButton {
        objectName: "historyBack"
        icon: "back"
        size: Theme.toolbarButton
        disabled: !Nav.canGoBack
        tip: Commands.tip("nav.back", Api.t("go_back"))
        onClicked: Nav.back()
    }
    IconButton {
        objectName: "historyForward"
        icon: "chevron_right"
        size: Theme.toolbarButton
        disabled: !Nav.canGoForward
        tip: Commands.tip("nav.forward", Api.t("go_forward"))
        onClicked: Nav.forward()
    }
    IconButton {
        visible: history.refresh
        objectName: "refreshPages"
        icon: "refresh"
        size: Theme.toolbarButton
        tip: Api.t("refresh")
        onClicked: Store.refreshPages()
    }
}
