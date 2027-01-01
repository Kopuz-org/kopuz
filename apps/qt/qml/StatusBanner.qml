pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Item {
    id: banners
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    property real room: Infinity
    readonly property var active: [updateRow, networkRow, scanRow, playbackRow].filter(row => row.offered)
    readonly property bool compact: active.length > 1 && active.length * (Theme.toolbarButton + Theme.spacing.larger) > room
    implicitHeight: !active.length ? 0 : compact ? summary.implicitHeight : rows.implicitHeight
    onCompactChanged: if (!compact) details.close()
    property string dismissedUpdate: ""
    Connections {
        target: Nav
        function onManualUpdateCheckChanged() { banners.dismissedUpdate = "" }
    }
    property bool dismissedNetwork: false
    readonly property string networkKey: Store.network.internetDown ? "down" : Store.network.leftSource || Store.network.offlineMode || ""
    onNetworkKeyChanged: dismissedNetwork = false
    readonly property var offer: Store.update.failed || Store.update.available || null
    readonly property var scan: Object.values(Store.jobs).find(job => job.kind === "JOB_KIND_SCAN") || null
    readonly property string source: Store.sources.find(item => item.id === Store.network.leftSource)?.name || Store.network.leftSource || ""
    readonly property bool downloading: !!Store.update.downloading
    readonly property bool ready: Store.update.ready !== undefined
    readonly property bool installing: downloading || ready
    readonly property bool manualOffline: Store.network.offlineMode === "OFFLINE_MODE_REQUESTED"
    readonly property bool down: !!Store.network.internetDown

    component Strip: Rectangle {
        id: strip
        property string glyph
        property string message
        property string action
        property bool danger: false
        property bool dismissible: false
        property bool progress: false
        property real fraction: -1
        property string url
        property bool busy: false
        signal run()
        signal dismissed()
        readonly property color ink: danger ? Theme.m3onErrorContainer : Theme.m3onSecondaryContainer
        property bool offered: true
        visible: offered
        width: parent.width
        implicitHeight: row.implicitHeight + (Theme.material ? Theme.spacing.normal : Theme.unit * 2)
        radius: Theme.material ? Theme.corner(16) : Theme.rounding.normal
        color: danger ? Theme.errorContainer : Theme.secondaryContainer
        Accessible.role: Accessible.AlertMessage
        Accessible.name: message
        RowLayout {
            id: row
            anchors.centerIn: parent
            width: parent.width - Theme.spacing.normal * 2
            spacing: Theme.material ? Theme.spacing.normal : Theme.spacing.small
            Rectangle {
                implicitWidth: Theme.material ? 32 : Theme.font.large
                implicitHeight: implicitWidth
                radius: width / 2
                color: Theme.material ? Theme.alpha(strip.ink, 0.12) : "transparent"
                Icon {
                    anchors.centerIn: parent
                    name: strip.glyph
                    size: Theme.font.large
                    color: strip.ink
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.unit
                AppText {
                    Layout.fillWidth: true
                    color: strip.ink
                    text: strip.message
                    font.pixelSize: Theme.font.normal
                    font.weight: Theme.material ? Font.Medium : Font.Normal
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                }
                LinearProgress { Layout.fillWidth: true; visible: strip.progress; value: strip.fraction }
            }
            TextButton {
                visible: !!strip.action
                disabled: strip.busy
                kind: Theme.material ? "filled" : "text"
                filledColor: strip.danger ? Theme.error : Theme.primary
                textColor: Theme.material ? (strip.danger ? Theme.m3onError : Theme.m3onPrimary) : strip.ink
                height_: Theme.material ? 34 : 36
                text: strip.action
                onClicked: strip.run()
            }
            TextButton {
                visible: !!strip.url
                kind: "text"
                textColor: strip.ink
                text: Api.t("view_release")
                onClicked: Qt.openUrlExternally(strip.url)
            }
            IconButton {
                visible: strip.dismissible
                icon: "close"
                size: Theme.toolbarButton
                iconColor: strip.ink
                tip: Api.t("close")
                onClicked: strip.dismissed()
            }
        }
    }

    Strip {
        id: summary
        objectName: "summaryStrip"
        offered: banners.compact
        readonly property var first: playbackRow.offered ? playbackRow : banners.active[0]
        glyph: first?.glyph || "info"
        danger: !!first?.danger
        message: first?.message || ""
        action: Api.t("notifications") + " (" + banners.active.length + ")"
        onRun: details.open()
    }
    Dialog {
        id: details
        objectName: "statusDetails"
        title: Api.t("notifications")
        Item {
            id: sheet
            Layout.fillWidth: true
            implicitHeight: rows.implicitHeight
        }
        actions: TextButton { text: Api.t("close"); onClicked: details.close() }
    }
    Column {
        id: rows
        parent: banners.compact ? sheet : banners
        width: parent.width
        spacing: Theme.unit
        Strip {
            id: updateRow
            objectName: "updateStrip"
            offered: Qt.platform.os !== "android" && (banners.installing || ((!!Store.config.autoCheckUpdates
                || (!!banners.offer && banners.offer.version === Nav.manualUpdateVersion))
                && !!banners.offer && banners.offer.version !== banners.dismissedUpdate))
            glyph: banners.ready ? "refresh" : "download"
            message: banners.ready ? Api.t("update_restarting")
                : banners.downloading ? Api.t("update_downloading", { version: Store.update.downloading.version })
                : banners.offer ? Api.t(Store.update.failed ? "update_failed" : "update_banner_message", { version: banners.offer.version }) : ""
            action: banners.offer?.installable ? Api.t(Store.update.failed ? "update_retry" : "update_install") : ""
            busy: Store.updateRequested
            url: banners.offer?.releaseUrl || ""
            dismissible: !!banners.offer
            onRun: Store.installUpdate()
            onDismissed: banners.dismissedUpdate = banners.offer.version
        }
        Strip {
            id: networkRow
            objectName: "networkStrip"
            offered: !banners.dismissedNetwork && (banners.down || (!!banners.source && !banners.manualOffline))
            glyph: banners.down ? "wifi_off" : "cloud"
            message: banners.down ? Api.t("error_network_down") : Api.t("back_online_switch_to", { source: banners.source })
            action: banners.down ? "" : Api.t("switch_to_server")
            dismissible: !banners.down
            onRun: Store.selectSource(Store.network.leftSource)
            onDismissed: banners.dismissedNetwork = true
        }
        Strip {
            id: scanRow
            objectName: "scanStrip"
            offered: !!banners.scan
            glyph: "album"
            message: banners.scan ? [Api.t("scanning_library"), banners.scan.message || banners.scan.phase,
                banners.scan.total ? (banners.scan.current || 0) + " / " + banners.scan.total : ""].filter(Boolean).join(" · ") : ""
            progress: true
            fraction: banners.scan?.total ? (banners.scan.current || 0) / banners.scan.total : -1
            busy: !!banners.scan && Store.stopping.has(banners.scan.id)
            action: Api.t(busy ? "stopping" : "stop")
            onRun: Store.stopJob(banners.scan.id)
        }
        Strip {
            id: playbackRow
            objectName: "playbackStrip"
            offered: !!message
            glyph: "error"
            danger: true
            message: Store.playbackError
            dismissible: true
            onDismissed: Store.playbackError = ""
        }
    }
}
