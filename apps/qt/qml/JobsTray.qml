pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Controls.Popup {
    id: tray
    objectName: "activityPopup"
    focus: true
    // Its own button closes it, instead of closing and reopening it.
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
    readonly property Item area: Controls.Overlay.overlay
    margins: Theme.spacing.normal + (parent?.Window.window?.shadowMargin || 0)
    x: parent && !Api.rtl ? parent.width - width : 0
    property bool above: false
    y: !parent ? 0 : above ? -height - Theme.unit : parent.height + Theme.unit
    padding: Theme.spacing.larger
    width: Math.min(Theme.minimumPageWidth * 0.8, Math.max(0, ((area?.width || 0) - 2 * margins) / Desktop.uiScale))
    height: Math.min(implicitHeight, Math.max(0, ((area?.height || 0) - 2 * margins) / Desktop.uiScale))
    scale: Desktop.uiScale
    transformOrigin: Controls.Popup.TopLeft
    readonly property var running: Object.values(Store.jobs)
    readonly property var entries: running.concat(Store.recentJobs)
    readonly property bool scanning: running.some(job => job.kind === "JOB_KIND_SCAN")
    function show(anchor) {
        parent = anchor
        above = anchor.mapToItem(area, 0, 0).y > area.height / 2
        open()
    }
    onAboutToShow: Nav.openPopups += 1
    onClosed: Nav.openPopups = Math.max(0, Nav.openPopups - 1)
    Component.onDestruction: if (visible) Nav.openPopups = Math.max(0, Nav.openPopups - 1)
    background: Rectangle { radius: Theme.rounding.large; color: Theme.surfaceContainerHigh }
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
                font.weight: Font.DemiBold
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
                spacing: Theme.spacing.larger
                Repeater {
                    model: tray.visible ? tray.entries.length : 0
                    delegate: ColumnLayout {
                        id: job
                        required property int index
                        readonly property var modelData: tray.entries[index] || {}
                        readonly property bool finished: !!modelData.expires
                        readonly property bool stopping: Store.stopping.has(modelData.id)
                        Layout.fillWidth: true
                        spacing: Theme.unit
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: Theme.spacing.small
                            Icon {
                                visible: job.finished
                                name: job.modelData.ok ? "check" : "error"
                                size: Theme.font.normal
                                color: job.modelData.ok ? Theme.primaryIndicator : Theme.error
                            }
                            AppText {
                                Layout.fillWidth: true
                                color: Theme.m3onSurface
                                font.weight: Font.DemiBold
                                text: Store.jobName(job.modelData.kind)
                                elide: Text.ElideRight
                            }
                            AppText {
                                visible: !!job.modelData.automatic
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.small
                                text: Api.t("job_scheduled")
                            }
                            TextButton {
                                visible: !job.finished
                                disabled: job.stopping
                                kind: "text"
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
        Chip {
            visible: !tray.scanning && !!Store.capabilities.scanFolders
            Layout.alignment: Qt.AlignRight
            text: Api.t("rescan_library")
            icon: "refresh"
            onClicked: Store.startJob("JOB_KIND_SCAN")
        }
    }
}
