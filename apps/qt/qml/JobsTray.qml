pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

AnchoredPopup {
    id: tray
    objectName: "activityPopup"
    padding: Theme.spacing.larger
    wanted: Theme.minimumPageWidth * 0.8
    readonly property var running: Object.values(Store.jobs)
    readonly property var entries: running.concat(Store.recentJobs)
    readonly property bool scanning: running.some(job => job.kind === "JOB_KIND_SCAN")
    contentItem: ColumnLayout {
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        spacing: Theme.spacing.normal
        ScrollHeader {
            Layout.fillWidth: true
            edges: indicator.edges
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurface
                text: Api.t("activity")
                font.pixelSize: Theme.font.large
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.large)
            }
        }
        AppText {
            visible: !tray.entries.length
            Layout.fillWidth: true
            color: Theme.m3onSurfaceVariant
            text: Api.t("activity_idle")
        }
        Flickable {
            id: scroller
            visible: !!tray.entries.length
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: rows.implicitHeight
            contentHeight: rows.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: scroller; inPopup: true }
            Controls.ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surfaceContainerHigh }
            ColumnLayout {
                id: rows
                width: parent.width
                spacing: Theme.material ? 2 : Theme.spacing.larger
                Repeater {
                    model: tray.visible ? tray.entries.length : 0
                    delegate: Rectangle {
                        id: job
                        required property int index
                        readonly property var modelData: tray.entries[index] || {}
                        readonly property bool finished: !!modelData.expires
                        readonly property bool stopping: Store.stopping.has(modelData.id)
                        readonly property bool isFirst: index === 0
                        readonly property bool isLast: index === tray.entries.length - 1
                        Layout.fillWidth: true
                        implicitHeight: jobBody.implicitHeight + (Theme.material ? 24 : 0)
                        readonly property real outer: Theme.corner(16)
                        readonly property real inner: Theme.corner(4)
                        topLeftRadius: Theme.material ? (isFirst ? outer : inner) : 0
                        topRightRadius: topLeftRadius
                        bottomLeftRadius: Theme.material ? (isLast ? outer : inner) : 0
                        bottomRightRadius: bottomLeftRadius
                        color: Theme.material ? Theme.surfaceContainer : "transparent"

                        ColumnLayout {
                            id: jobBody
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.leftMargin: Theme.material ? 14 : 0
                            anchors.rightMargin: Theme.material ? 14 : 0
                            spacing: Theme.unit
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: Theme.spacing.small
                                Rectangle {
                                    visible: job.finished
                                    implicitWidth: Theme.material ? 24 : Theme.font.normal
                                    implicitHeight: implicitWidth
                                    radius: width / 2
                                    color: Theme.material ? (job.modelData.ok ? Theme.secondaryContainer : Theme.errorContainer) : "transparent"
                                    Icon {
                                        anchors.centerIn: parent
                                        name: job.modelData.ok ? "check" : "error"
                                        size: Theme.font.normal
                                        color: job.modelData.ok
                                            ? (Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryIndicator)
                                            : (Theme.material ? Theme.m3onErrorContainer : Theme.error)
                                    }
                                }
                                AppText {
                                    Layout.fillWidth: true
                                    color: Theme.m3onSurface
                                    font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                                    text: Store.jobName(job.modelData.kind)
                                    elide: Text.ElideRight
                                }
                                Rectangle {
                                    visible: !!job.modelData.automatic
                                    implicitWidth: schedText.implicitWidth + (Theme.material ? 12 : 0)
                                    implicitHeight: Theme.material ? Math.max(20, schedText.implicitHeight + 4) : schedText.implicitHeight
                                    radius: Theme.material ? height / 2 : 0
                                    color: Theme.material ? Theme.surfaceContainerHighest : "transparent"
                                    AppText {
                                        id: schedText
                                        anchors.centerIn: parent
                                        color: Theme.m3onSurfaceVariant
                                        font.pixelSize: Theme.font.small
                                        text: Api.t("job_scheduled")
                                    }
                                }
                                TextButton {
                                    visible: !job.finished
                                    disabled: job.stopping
                                    kind: Theme.material ? "tonal" : "text"
                                    height_: Theme.material ? 30 : 36
                                    textColor: Theme.error
                                    text: Api.t(job.stopping ? "stopping" : "stop")
                                    onClicked: Store.stopJob(job.modelData.id)
                                }
                            }
                            AppText {
                                Layout.fillWidth: true
                                visible: !!text
                                text: job.finished ? job.modelData.outcome : [job.modelData.message || job.modelData.phase,
                                    job.modelData.total ? (job.modelData.current || 0) + " / " + job.modelData.total : ""].filter(Boolean).join(" · ")
                                color: Theme.m3onSurfaceVariant
                                wrapMode: Text.Wrap
                            }
                            LinearProgress {
                                visible: !job.finished
                                Layout.fillWidth: true
                                value: job.modelData.total ? (job.modelData.current || 0) / job.modelData.total : -1
                            }
                        }
                    }
                }
            }
        }
        TextButton {
            visible: Theme.material && !tray.scanning && !!Store.capabilities.scanFolders
            Layout.alignment: Qt.AlignRight
            kind: "tonal"
            text: Api.t("rescan_library")
            icon: "refresh"
            onClicked: Store.startJob("JOB_KIND_SCAN")
        }
        Chip {
            visible: !Theme.material && !tray.scanning && !!Store.capabilities.scanFolders
            Layout.alignment: Qt.AlignRight
            text: Api.t("rescan_library")
            icon: "refresh"
            onClicked: Store.startJob("JOB_KIND_SCAN")
        }
    }
}
