import QtQuick

Item {
    id: control
    property bool compact: false
    visible: Store.offline
    implicitWidth: compact ? button.implicitWidth : label.implicitWidth
    implicitHeight: compact ? button.implicitHeight : label.implicitHeight
    function show() {
        Nav.menu([
            { label: Api.t("offline_mode_on"), disabled: true },
            { label: Api.t("offline_mode"), checked: true, action: () => Store.toggleOffline() }
        ], control, 0, height + Theme.unit)
    }
    IconButton {
        id: button
        visible: control.compact
        kind: Theme.material ? "tonal" : "standard"
        size: Theme.toolbarButton
        icon: "wifi_off"
        tip: Api.t("offline_mode")
        iconColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryIndicator
        onClicked: control.show()
    }
    Chip {
        id: label
        visible: !control.compact
        selected: Theme.material
        icon: "wifi_off"
        text: Api.t("offline_mode")
        onClicked: control.show()
    }
}
