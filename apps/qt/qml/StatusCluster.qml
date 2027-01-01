pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

GridLayout {
    id: cluster
    property bool vertical: false
    property bool compact: false
    columns: vertical ? 1 : 3
    rowSpacing: Theme.unit
    columnSpacing: Theme.unit
    readonly property int pending: Store.downloading.size
    readonly property int failed: Store.failedDownloads.length
    readonly property int running: Object.keys(Store.jobs).length
    component Count: Rectangle {
        id: badge
        property int count
        property bool alert: false
        visible: count > 0
        implicitHeight: number.implicitHeight + Theme.unit / 4
        implicitWidth: Math.max(implicitHeight, number.implicitWidth + Theme.unit * 0.75)
        radius: height / 2
        color: alert ? Theme.errorFill : Theme.primary
        anchors.right: parent.right
        anchors.top: alert ? undefined : parent.top
        anchors.bottom: alert ? parent.bottom : undefined
        AppText {
            id: number
            anchors.centerIn: parent
            color: badge.alert ? Theme.m3onError : Theme.m3onPrimary
            font.pixelSize: Math.max(9, Theme.font.small - 2)
            font.weight: Theme.weighted(Font.DemiBold, Math.max(9, Theme.font.small - 2))
            text: badge.alert ? "!" : badge.count > 9 ? "9+" : String(badge.count)
        }
    }
    IconButton {
        id: jobs
        visible: !cluster.compact
        objectName: "openActivity"
        size: Theme.toolbarButton
        icon: "sync"
        tip: Api.t("activity") + (cluster.running ? " (" + cluster.running + ")" : "")
        onClicked: activity.visible ? activity.close() : activity.show(jobs)
        Count { count: cluster.running }
    }
    IconButton {
        visible: !cluster.compact && (cluster.pending > 0 || cluster.failed > 0 || UiPrefs.values.hiddenNav.includes("downloads"))
        id: downloads
        objectName: "openDownloads"
        size: Theme.toolbarButton
        icon: "download"
        toggle: true
        checked: Nav.section === "downloads"
        tip: cluster.pending || cluster.failed
            ? Api.t("downloads_status", { pending: cluster.pending, failed: cluster.failed }) : Api.t("downloads")
        onClicked: Nav.go("downloads")
        Count { count: cluster.failed > 0 ? cluster.failed : cluster.pending; alert: cluster.failed > 0 }
    }
    IconButton {
        id: bell
        visible: !cluster.compact
        objectName: "openNotifications"
        size: Theme.toolbarButton
        icon: "notifications"
        tip: Api.t("notifications") + (Store.unreadNotices ? " (" + Store.unreadNotices + ")" : "")
        onClicked: Nav.menu(Nav.noticesMenu(), bell, 0, bell.height + Theme.unit)
        Count { count: Store.unreadNotices }
    }
    IconButton {
        id: primaryMenu
        visible: cluster.compact
        objectName: "primaryMenu"
        icon: Nav.effectivePosition === "left" ? "more" : "menu"
        tip: Api.t("more_options")
        size: Theme.toolbarButton
        Count { count: cluster.failed > 0 ? cluster.failed : Store.unreadNotices + cluster.pending + cluster.running; alert: cluster.failed > 0 }
        onClicked: {
            const entries = [
                { label: jobs.tip, icon: jobs.icon, action: () => activity.show(primaryMenu) },
                { label: downloads.tip, icon: downloads.icon, action: () => Nav.go("downloads") },
                { label: bell.tip, icon: bell.icon, submenu: true, action: () => Nav.submenu(Nav.noticesMenu()) }
            ]
            if (UiPrefs.values.hiddenNav.includes("stats"))
                entries.push({ label: Api.t("mac_listening"), icon: "stats", action: () => Nav.go("stats") })
            entries.push({ divider: true }, { label: Api.t("settings"), icon: "settings", action: () => Nav.go("settings") })
            Nav.menu(entries, primaryMenu, 0, height + Theme.unit)
        }
    }
    JobsTray { id: activity }
}
