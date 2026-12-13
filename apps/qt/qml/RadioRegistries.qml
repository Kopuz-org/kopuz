import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: card
    title: qsTr("Radio station lists")

    readonly property var registries: Store.config.radioRegistries || []
    property var pending: ({})
    property string error: ""

    function edit(op) {
        Api.call("EditConfig", { edits: [{ radioRegistries: op }] }, report => {
            if (report.view)
                Store.configView = report.view
        })
    }

    function setPending(url, on) {
        const next = Object.assign({}, pending)
        if (on)
            next[url] = true
        else
            delete next[url]
        pending = next
    }

    function validate(url, done) {
        error = ""
        setPending(url, true)
        Api.call("ValidateRadioRegistry", { url: url }, reply => {
            card.setPending(url, false)
            done(reply.stations || 0)
        }, failure => {
            card.setPending(url, false)
            card.error = qsTr("%1 didn't answer as a station list: %2").arg(url).arg(failure.message)
        })
    }

    function setEnabled(entry, on) {
        if (!on) {
            edit({ put: { url: entry.url, enabled: false, isDefault: !!entry.isDefault } })
            return
        }
        validate(entry.url, stations => {
            card.edit({ put: { url: entry.url, enabled: true, isDefault: !!entry.isDefault } })
            Store.raise(qsTr("Using %1 (%2 stations)").arg(entry.url).arg(stations))
        })
    }

    function add() {
        Nav.prompt({
            title: qsTr("Add a station list"),
            icon: "radio",
            placeholder: Api.t("radio_registry_url_placeholder"),
            confirm: Api.t("add"),
            input: true,
            done: text => {
                const url = text.trim()
                if (!url)
                    return
                card.validate(url, stations => {
                    if (!card.registries.some(entry => entry.url === url))
                        card.edit({ put: { url: url, enabled: true, isDefault: false } })
                    Store.raise(qsTr("Added %1 (%2 stations)").arg(url).arg(stations))
                })
            }
        })
    }

    Repeater {
        model: card.registries
        delegate: SettingRow {
            id: row
            required property var modelData
            title: modelData.url
            subtitle: card.pending[modelData.url] ? qsTr("Checking…") : modelData.isDefault ? qsTr("Built in") : ""
            IconButton {
                visible: !row.modelData.isDefault
                icon: "delete"
                size: 32
                tip: Api.t("remove")
                onClicked: card.edit({ remove: { url: row.modelData.url } })
            }
            Switch {
                checked: !!row.modelData.enabled
                onToggled: value => card.setEnabled(row.modelData, value)
            }
        }
    }

    AppText {
        Layout.fillWidth: true
        Layout.leftMargin: 20
        Layout.rightMargin: 20
        visible: card.error.length > 0
        text: card.error
        color: Theme.error
        font.pixelSize: Theme.font.smaller
        wrapMode: Text.Wrap
    }

    SettingRow {
        title: qsTr("Another list")
        subtitle: qsTr("A URL or a local path to a registry's index.json.")
        TextButton {
            kind: "outlined"
            icon: "add"
            text: qsTr("Add…")
            onClicked: card.add()
        }
    }
}
