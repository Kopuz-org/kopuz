pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: card
    readonly property var registries: Store.config.radioRegistries || []
    readonly property int active: registries.filter(row => row.enabled).length
    title: Api.t("radio_registries") + " · " + Api.t("radio_registries_active",{enabled_count:active,total:registries.length})
    collapsed: true
    property string pending
    property string error
    function apply(entry, on, adding = false) {
        if (pending || Store.lockFor("radioRegistries")) return
        pending = entry.url
        error = ""
        function save(count) {
            if (!card) return
            if (adding && !addDialog.opened) {
                card.pending = ""
                return
            }
            if (adding && card.registries.some(row => row.url === entry.url)) {
                card.pending = ""
                card.error = Api.t("radio_registry_exists")
                return
            }
            Store.editRegistry(Object.assign({},entry,{enabled:on}), false, ok => {
                if (!card) return
                card.pending = ""
                if (ok && adding) {
                    addDialog.close()
                    Store.raise(Api.t("radio_registry_found",{count}))
                } else if (ok && on) Store.raise(Api.t("radio_registry_enabled",{url:entry.url}))
            })
        }
        if (!on) save(0)
        else Api.call("ValidateRadioRegistry", {url:entry.url}, reply => save(reply.stations || 0), failure => {
            if (!card) return
            card.pending = ""
            if (adding && !addDialog.opened) return
            card.error = Api.t(adding ? "radio_registry_import_failed" : "radio_registry_enable_failed",{error:failure.message})
        })
    }
    function add(text) {
        const url = text.trim()
        if (!url) error = Api.t("radio_registry_empty_path")
        else if (registries.some(entry => entry.url === url)) error = Api.t("radio_registry_exists")
        else apply({url,isDefault:false}, true, true)
    }
    Repeater {
        model: card.registries
        delegate: SettingRow {
            id: row
            required property var modelData
            title: modelData.isDefault ? Api.t("radio_default_registry") : modelData.url
            subtitle: modelData.isDefault ? modelData.url : ""
            lockKey: "radioRegistries"
            disabled: !!card.pending
            Loading { visible: card.pending === row.modelData.url; size: Theme.navIcon }
            IconButton {
                visible: !row.modelData.isDefault
                icon: "delete"
                size: Theme.toolbarButton
                tip: Api.t("remove")
                onClicked: Store.editRegistry(row.modelData,true)
            }
            Switch {
                label: row.title
                checked: !!row.modelData.enabled
                onToggled: value => card.apply(row.modelData, value)
            }
        }
    }
    AppText {
        Layout.fillWidth: true
        Layout.margins: Theme.spacing.larger
        visible: !!card.error && !addDialog.visible
        text: card.error
        color: Theme.error
        wrapMode: Text.Wrap
    }
    SettingRow {
        title: Api.t(card.registries.length ? "add_radio_registry" : "radio_registries_empty")
        lockKey: "radioRegistries"
        disabled: !!card.pending
        TextButton {
            kind: "outlined"
            icon: "add"
            text: Api.t("add")
            onClicked: addDialog.open()
        }
        Dialog {
            id: addDialog
            objectName: "addRegistry"
            title: Api.t("add_radio_registry")
            onClosed: card.error = ""
            onOpened: {
                card.error = ""
                address.text = ""
                address.focusInput()
            }
            TextInputField {
                id: address
                Layout.fillWidth: true
                enabled: !card.pending
                placeholder: Api.t("radio_registry_url_placeholder")
                onAccepted: value => card.add(value)
                onEdited: card.error = ""
            }
            AppText {
                Layout.fillWidth: true
                visible: !!text
                text: card.error
                color: Theme.error
                wrapMode: Text.Wrap
            }
            actions: [
                TextButton { text: Api.t("cancel"); kind: "text"; onClicked: addDialog.close() },
                Loading { visible: !!card.pending; size: Theme.navIcon },
                TextButton {
                    text: Api.t("add")
                    disabled: !!card.pending
                    onClicked: card.add(address.text)
                }
            ]
        }
    }
}
