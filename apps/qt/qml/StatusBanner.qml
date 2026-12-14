import QtQuick
import QtQuick.Layouts

Rectangle {
    id: banner
    property var dismissed: ({})

    readonly property var source: Store.network.leftSource ? Store.sources.find(item => item.id === Store.network.leftSource) || null : null
    readonly property var message: {
        const network = Store.network || {}
        const update = Store.update || {}
        if (network.internetDown)
            return { key: "down", icon: "wifi_off", text: qsTr("You're offline. Only music on this computer or your local network plays until the connection is back.") }
        if (network.offlineMode === "OFFLINE_MODE_REQUESTED")
            return { key: "offline", icon: "wifi_off", text: Api.t("offline_mode_on"),
                     action: qsTr("Turn Off"), run: () => Api.call("SetOffline", { offline: false }, reply => Store.network = reply) }
        if (network.leftSource)
            return { key: "back:" + network.leftSource, icon: "cloud", text: qsTr("Back online. Switch back to %1?").arg(banner.source ? banner.source.name : network.leftSource),
                     action: Api.t("switch_to_server"), run: () => Store.selectSource(network.leftSource) }
        if (update.ready !== undefined)
            return { key: "ready", icon: "refresh", text: qsTr("An update is ready. Restart Kopuz to finish it."),
                     action: qsTr("Restart"), run: () => Api.call("InstallUpdate", {}) }
        if (update.downloading)
            return { key: "downloading:" + update.downloading.version, icon: "download", text: qsTr("Downloading Kopuz %1…").arg(update.downloading.version) }
        if (update.failed)
            return { key: "failed:" + update.failed.version, icon: "error", error: true, text: qsTr("Couldn't install Kopuz %1.").arg(update.failed.version),
                     action: qsTr("Try Again"), run: () => Api.call("InstallUpdate", {}) }
        if (update.available)
            return { key: "available:" + update.available.version, icon: "download", text: qsTr("Kopuz %1 is available.").arg(update.available.version),
                     action: update.available.installable ? qsTr("Update and Restart") : qsTr("Get It"),
                     run: () => update.available.installable ? Api.call("InstallUpdate", {}) : Qt.openUrlExternally(update.available.releaseUrl) }
        return null
    }
    readonly property bool shown: !!message && !dismissed[message.key]

    implicitHeight: row.implicitHeight + 16
    width: Math.min(parent ? parent.width - 32 : 640, Math.max(360, row.implicitWidth + 32))
    radius: Theme.rounding.normal
    color: message && message.error ? Theme.errorContainer : Theme.secondaryContainer
    opacity: shown ? 1 : 0
    visible: opacity > 0
    enabled: shown
    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
    Accessible.role: Accessible.AlertMessage
    Accessible.name: message ? message.text : ""

    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 6
        spacing: 12
        Icon {
            name: banner.message ? banner.message.icon : "info"
            size: 20
            color: banner.message && banner.message.error ? Theme.m3onErrorContainer : Theme.m3onSecondaryContainer
        }
        AppText {
            Layout.fillWidth: true
            Layout.maximumWidth: 520
            text: banner.message ? banner.message.text : ""
            color: banner.message && banner.message.error ? Theme.m3onErrorContainer : Theme.m3onSecondaryContainer
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
        }
        TextButton {
            visible: !!banner.message && !!banner.message.action
            kind: "text"
            textColor: banner.message && banner.message.error ? Theme.m3onErrorContainer : Theme.m3onSecondaryContainer
            text: banner.message && banner.message.action ? banner.message.action : ""
            onClicked: if (banner.message && banner.message.run) banner.message.run()
        }
        IconButton {
            icon: "close"
            size: 32
            iconColor: banner.message && banner.message.error ? Theme.m3onErrorContainer : Theme.m3onSecondaryContainer
            tip: qsTr("Dismiss")
            onClicked: {
                if (!banner.message)
                    return
                const next = Object.assign({}, banner.dismissed)
                next[banner.message.key] = true
                banner.dismissed = next
            }
        }
    }
}
