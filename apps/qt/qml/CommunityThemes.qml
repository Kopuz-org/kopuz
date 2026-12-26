pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: card
    property var catalog: null
    property string failure: ""
    property bool loading: false
    property int serial: 0

    function load() {
        const request = ++serial
        loading = true
        failure = ""
        Api.call("GetCommunityThemes", {}, reply => {
            if (!card || request !== card.serial) return
            card.catalog = reply
            card.loading = false
        }, error => {
            if (!card || request !== card.serial) return
            card.failure = error.message || Api.t("settings_read_failed")
            card.loading = false
        })
    }

    SettingRow {
        title: Api.t("marketplace_themes")
        subtitle: Api.t("marketplace_themes_description")
        TextButton {
            kind: "tonal"
            icon: "edit"
            text: Api.t("marketplace_theme_open_editor")
            onClicked: ThemeLibrary.editRequested("")
        }
        IconButton {
            icon: "refresh"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("refresh")
            disabled: card.loading
            onClicked: card.load()
        }
    }
    Loading { Layout.alignment: Qt.AlignHCenter; visible: card.loading }
    AppText {
        Layout.fillWidth: true
        Layout.margins: Theme.spacing.large
        visible: !!card.catalog?.marketplaceError && !!card.catalog.themes?.length
        text: visible ? Api.t("marketplace_themes_unreachable", {error:card.catalog.marketplaceError}) : ""
        color: Theme.warning
        wrapMode: Text.Wrap
    }
    EmptyState {
        objectName: "themeStatus"
        Layout.alignment: Qt.AlignHCenter
        Layout.margins: Theme.spacing.large
        visible: !card.loading && (!!card.failure || !card.catalog?.themes?.length)
        readonly property string unreachable: card.catalog?.marketplaceError
            ? Api.t("marketplace_themes_unreachable", { error: card.catalog.marketplaceError }) : ""
        error: !!(card.failure || unreachable)
        icon: "edit"
        title: Api.t(error ? "settings_read_failed" : "marketplace_themes_empty")
        detail: card.failure || unreachable
        onAction: card.load()
    }

    Repeater {
        model: card.catalog?.themes || []
        delegate: SettingRow {
            id: row
            required property var modelData
            readonly property string localId: "community-" + modelData.id
            readonly property bool have: !!ThemeLibrary.saved[localId]
            readonly property bool active: have && Theme.source === "palette" && Store.config.theme === localId
            selected: Theme.material && active
            title: modelData.name
            subtitle: [modelData.author ? Api.t("plugin_by", {author:modelData.author}) : "", modelData.description || ""].filter(Boolean).join(" · ")
            disabled: ThemeLibrary.busy
            lockKey: Store.lockFor("customThemes") ? "customThemes" : "theme"
            preferenceLock: Theme.source === "palette" ? "" : "themeSource"

            Row {
                spacing: -Theme.unit
                Repeater {
                    model: ["bg","raised","accent","highlight","text"]
                    delegate: Rectangle {
                        required property string modelData
                        readonly property string hex: row.modelData.vars?.[modelData] || ""
                        width: Theme.spacing.large
                        height: width
                        radius: width / 2
                        color: /^#[0-9a-fA-F]{6}$/.test(hex) ? hex : Theme.surface
                        border.width: 1
                        border.color: Theme.outlineVariant
                    }
                }
            }
            Rectangle {
                visible: row.active
                color: Theme.material ? Theme.primaryContainer : "transparent"
                radius: Theme.material ? Theme.corner(height / 2) : 0
                implicitWidth: activeLabel.implicitWidth + (Theme.material ? 16 : 0)
                implicitHeight: activeLabel.implicitHeight + (Theme.material ? 6 : 0)
                AppText {
                    id: activeLabel
                    objectName: "activeTheme." + row.localId
                    anchors.centerIn: parent
                    text: Api.t("marketplace_theme_active")
                    color: Theme.material ? Theme.m3onPrimaryContainer : Theme.primaryText
                    font.weight: Font.DemiBold
                }
            }
            TextButton {
                objectName: "applyTheme." + row.localId
                visible: !row.active
                kind: Theme.material && !row.have ? "filled" : "tonal"
                text: Api.t(row.have ? "marketplace_theme_apply" : "plugin_install")
                onClicked: {
                    if (row.have) ThemeLibrary.apply(row.localId)
                    else ThemeLibrary.save(row.localId, row.modelData.name, row.modelData.vars || {})
                }
            }
            IconButton {
                objectName: "removeTheme." + row.localId
                visible: row.have
                icon: "delete"
                kind: Theme.material ? "tonal" : "standard"
                tip: Api.t("remove")
                onClicked: ThemeLibrary.remove(row.localId)
            }
        }
    }
}
