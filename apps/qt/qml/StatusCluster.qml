pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

GridLayout {
    id: cluster
    property bool vertical: false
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
        implicitHeight: number.implicitHeight + Theme.unit / 2
        implicitWidth: Math.max(implicitHeight, number.implicitWidth + Theme.unit)
        radius: height / 2
        color: alert ? Theme.error : Theme.primary
        anchors.right: parent.right
        anchors.top: alert ? undefined : parent.top
        anchors.bottom: alert ? parent.bottom : undefined
        AppText {
            id: number
            anchors.centerIn: parent
            color: badge.alert ? Theme.m3onError : Theme.m3onPrimary
            font.pixelSize: Theme.font.small
            font.weight: Font.DemiBold
            text: badge.alert ? "!" : badge.count > 9 ? "9+" : String(badge.count)
        }
    }
    IconButton {
        id: jobs
        objectName: "openActivity"
        size: Theme.toolbarButton
        icon: "sync"
        tip: Api.t("activity") + (cluster.running ? " (" + cluster.running + ")" : "")
        onClicked: activity.show(jobs)
        Count { count: cluster.running }
    }
    IconButton {
        objectName: "openDownloads"
        size: Theme.toolbarButton
        icon: "download"
        toggle: true
        checked: Nav.section === "downloads"
        tip: cluster.pending || cluster.failed
            ? Api.t("downloads_status", { pending: cluster.pending, failed: cluster.failed }) : Api.t("downloads")
        onClicked: Nav.go("downloads")
        Count { count: cluster.pending }
        Count { count: cluster.failed; alert: true }
    }
    IconButton {
        id: bell
        objectName: "openNotifications"
        size: Theme.toolbarButton
        icon: "notifications"
        tip: Api.t("notifications") + (Store.unreadNotices ? " (" + Store.unreadNotices + ")" : "")
        onClicked: Nav.menu(Nav.noticesMenu(), bell, 0, bell.height + Theme.unit)
        Count { count: Store.unreadNotices }
    }
    JobsTray { id: activity }
}
