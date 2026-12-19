import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: card
    title: Api.t("marketplace_themes")
    property var catalog: []
    property string failure: ""
    property bool loaded: false

    readonly property var installed: Store.config.customThemes || ({})

    Component.onCompleted: load()
    function load() {
        Api.call("GetCommunityThemes", {}, reply => {
            card.catalog = reply.themes || []
            card.failure = reply.marketplaceError || ""
            card.loaded = true
        }, error => {
            card.failure = error.message
            card.loaded = true
        })
    }

    function localId(theme) {
        return "community-" + theme.id
    }

    function install(theme) {
        const id = localId(theme)
        Api.call("EditConfig", { edits: [{ customThemes: { put: { name: id, theme: { name: theme.name, vars: theme.vars || {} } } } }, { theme: id }] }, report => {
            if (report.view)
                Store.configView = report.view
            Store.raise(theme.name)
        })
    }

    function remove(id) {
        const edits = [{ customThemes: { delete: { name: id } } }]
        if (Store.config.theme === id)
            edits.push({ theme: "default" })
        Api.call("EditConfig", { edits: edits }, report => {
            if (report.view)
                Store.configView = report.view
        })
    }

    SettingRow {
        title: qsTr("Make your own")
        subtitle: qsTr("Start from any theme and change its colors.")
        TextButton {
            kind: "tonal"
            icon: "edit"
            text: qsTr("Open Editor")
            onClicked: editor.start()
        }
    }

    Repeater {
        model: Object.keys(card.installed).filter(id => !id.startsWith("community-"))
        delegate: SettingRow {
            required property string modelData
            title: (card.installed[modelData] || {}).name || modelData
            subtitle: Store.config.theme === modelData ? qsTr("In use") : qsTr("Yours")
            Swatches { vars: (card.installed[modelData] || {}).vars || {} }
            TextButton { kind: "text"; text: Api.t("edit"); onClicked: editor.start(modelData) }
            TextButton { kind: "text"; text: Api.t("remove"); onClicked: card.remove(modelData) }
            TextButton {
                visible: Store.config.theme !== modelData
                kind: "tonal"
                text: Api.t("marketplace_theme_apply")
                onClicked: Store.setConfig("theme", modelData)
            }
        }
    }

    AppText {
        Layout.fillWidth: true
        Layout.margins: 16
        visible: card.failure.length > 0
        text: qsTr("The community themes couldn't be loaded: %1").arg(card.failure)
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        wrapMode: Text.Wrap
    }

    Repeater {
        model: card.catalog
        delegate: SettingRow {
            required property var modelData
            readonly property string localId: card.localId(modelData)
            readonly property bool have: !!card.installed[localId]
            title: modelData.name
            subtitle: [modelData.author ? qsTr("by %1").arg(modelData.author) : "", modelData.description || ""].filter(part => !!part).join(" · ")
            Swatches { vars: modelData.vars || {} }
            TextButton { visible: have; kind: "text"; text: Api.t("remove"); onClicked: card.remove(localId) }
            TextButton {
                visible: Store.config.theme !== localId
                kind: "tonal"
                text: have ? Api.t("marketplace_theme_apply") : qsTr("Try")
                onClicked: card.install(modelData)
            }
        }
    }

    ThemeEditor { id: editor }

    component Swatches: Row {
        property var vars: ({})
        spacing: -6
        Repeater {
            model: ["bg", "raised", "accent", "highlight", "text"]
            delegate: Rectangle {
                required property string modelData
                width: 20
                height: 20
                radius: 10
                color: /^#[0-9a-fA-F]{6}$/.test(vars[modelData] || "") ? vars[modelData] : "transparent"
                border.width: 1
                border.color: Theme.outlineVariant
            }
        }
    }
}
