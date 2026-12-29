pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    gap: Theme.spacing.small
    property var byKey: ({})
    property var history: []
    property int historyRead: 0
    property int trackRead: 0
    readonly property var job: DownloadBatch.job
    readonly property bool stopping: !!job && Store.stopping.has(job.id)
    readonly property string wanted: JSON.stringify([...new Set(DownloadBatch.rows.map(row => row.key).concat([...Store.downloads]))])
    readonly property var kept: [...Store.downloads].map(key => byKey[key]).filter(Boolean)

    onWantedChanged: Qt.callLater(loadTracks)
    Component.onCompleted: {
        loadHistory()
        Qt.callLater(loadTracks)
    }
    Connections {
        target: Store
        function onPagesRefreshed() { page.loadHistory(); page.loadTracks() }
        function onJobFinished(job) {
            if (job.kind === "JOB_KIND_URL_DOWNLOAD") page.loadHistory()
        }
        function onSourceIdChanged() { page.loadHistory() }
    }
    function loadHistory() {
        const mine = ++historyRead
        Api.call("GetDownloaderHistory", {}, reply => {
            if (page && mine === page.historyRead) page.history = (reply.entries || []).slice()
        })
    }
    function loadTracks() {
        const mine = ++trackRead
        const keys = JSON.parse(wanted)
        if (!keys.length) {
            byKey = {}
            return
        }
        Api.call("GetTracksByKeys", { keys }, reply => {
            if (!page || mine !== page.trackRead) return
            const map = {}
            for (const track of reply.items || []) map[track.key] = track
            page.byKey = map
        })
    }

    PageHeader {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        title: Api.t("downloads")
        TextButton {
            visible: !!page.job || DownloadBatch.rows.length > 0
            kind: Theme.material ? "tonal" : "text"
            text: Api.t(!page.job ? "clear" : page.stopping ? "stopping" : "stop")
            disabled: page.stopping || DownloadBatch.starting
            onClicked: page.job ? Store.stopJob(page.job.id) : DownloadBatch.clear(true)
        }
        TextButton {
            visible: Theme.material
            kind: "filled"
            icon: "add"
            text: Api.t("downloader_add_url")
            onClicked: Nav.downloadUrl()
        }
        Chip {
            visible: !Theme.material
            icon: "add"
            text: Api.t("downloader_add_url")
            onClicked: Nav.downloadUrl()
        }
    }
    LinearProgress {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!page.job
        value: page.job?.total ? (page.job.current || 0) / page.job.total : -1
    }
    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !page.job && DownloadBatch.rows.length > 0
        implicitHeight: statusRow.implicitHeight + (Theme.material ? Theme.spacing.large * 2 : 0)
        radius: Theme.material ? Theme.corner(28) : 0
        color: Theme.material ? Theme.surfaceContainer : "transparent"
        RowLayout {
            id: statusRow
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.large : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.large : 0
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurfaceVariant
                text: DownloadBatch.rows.length ? DownloadBatch.summary : Api.t("downloads_idle")
                wrapMode: Text.Wrap
            }
            TextButton {
                visible: Theme.material && DownloadBatch.failed.length > 0
                kind: "tonal"
                text: Api.t("retry_failed")
                disabled: DownloadBatch.starting
                onClicked: DownloadBatch.retry()
            }
            Chip {
                visible: !Theme.material && DownloadBatch.failed.length > 0
                text: Api.t("retry_failed")
                enabled: !DownloadBatch.starting
                onClicked: DownloadBatch.retry()
            }
        }
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: DownloadBatch.rows.length > 0
        spacing: Theme.material ? 2 : Theme.spacing.small
        Repeater {
            model: DownloadBatch.rows
            delegate: Line {
                required property var modelData
                required property int index
                first: index === 0
                last: index === DownloadBatch.rows.length - 1
                readonly property var track: page.byKey[modelData.key]
                title: track?.title || modelData.key
                subtitle: track?.artist || ""
                busy: modelData.state === "DOWNLOAD_ITEM_DOWNLOADING"
                glyph: modelData.state === "DOWNLOAD_ITEM_FAILED" ? "error" : modelData.state === "done" ? "check" : "timer"
                glyphColor: glyph === "error" ? Theme.error : glyph === "check" ? Theme.primaryIndicator : Theme.m3onSurfaceVariant
            }
        }
    }
    Section {
        visible: page.kept.length > 0
        title: Api.t("offline_downloads")
        TextButton {
            text: Api.t("play")
            icon: "play"
            onClicked: Store.playTracks(page.kept, 0)
        }
    }
    TrackColumn { tracks: page.kept }
    Section {
        visible: page.history.length > 0
        title: Api.t("downloader_history")
        TextButton {
            kind: Theme.material ? "tonal" : "text"
            text: Api.t("downloader_clear_history")
            onClicked: Api.call("ClearDownloaderHistory", {}, () => page.loadHistory())
        }
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: page.history.length > 0
        spacing: Theme.material ? 2 : Theme.spacing.small
        Repeater {
            model: page.history
            delegate: Line {
                id: past
                required property var modelData
                required property int index
                first: index === 0
                last: index === page.history.length - 1
                property bool retrying: false
                readonly property bool failed: modelData.state === "DOWNLOAD_STATE_FAILED"
                readonly property string url: modelData.url || ""
                title: modelData.title || (url.length > 48 ? url.slice(0, 47) + "…" : url)
                subtitle: [(modelData.format || "").toUpperCase(),
                    failed ? modelData.error || Api.t("downloader_status_failed") : Api.t("downloader_status_completed")].filter(Boolean).join(" · ")
                busy: retrying
                glyph: failed ? "error" : "check"
                glyphColor: failed ? Theme.error : Theme.primaryIndicator
                TextButton {
                    objectName: "retryUrlDownload"
                    visible: past.failed
                    disabled: past.retrying
                    kind: Theme.material ? "tonal" : "text"
                    text: Api.t("retry")
                    onClicked: {
                        if (past.retrying) return
                        past.retrying = true
                        Api.call("DownloadUrl", { url: past.url, format: past.modelData.format || "" }, () => {
                            if (past) past.retrying = false
                            if (page) page.loadHistory()
                        }, error => {
                            if (past) past.retrying = false
                            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
                        })
                    }
                }
            }
        }
    }

    component Section: RowLayout {
        id: section
        property string title
        default property alias trailing: end.data
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.topMargin: Theme.spacing.large
        spacing: Theme.spacing.small
        AppText {
            Layout.fillWidth: true
            text: section.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.title)
            wrapMode: Text.Wrap
        }
        RowLayout { id: end }
    }

    component Line: Rectangle {
        id: line
        property string title
        property string subtitle
        property string glyph
        property color glyphColor
        property bool busy: false
        property bool first: true
        property bool last: true
        default property alias actions: end.data
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.topMargin: Theme.material ? 0 : Theme.spacing.small
        Layout.bottomMargin: Theme.material ? 0 : Theme.spacing.small
        implicitHeight: lineRow.implicitHeight + (Theme.material ? Theme.spacing.large * 2 : 0)
        readonly property real outer: Theme.corner(20)
        readonly property real inner: Theme.corner(4)
        topLeftRadius: Theme.material ? (line.first ? outer : inner) : 0
        topRightRadius: topLeftRadius
        bottomLeftRadius: Theme.material ? (line.last ? outer : inner) : 0
        bottomRightRadius: bottomLeftRadius
        color: Theme.material ? Theme.surfaceContainer : "transparent"
        RowLayout {
            id: lineRow
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.large : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.large : 0
            spacing: Theme.spacing.larger
            Rectangle {
                Layout.preferredWidth: Theme.material ? 36 : Theme.spacing.large
                Layout.preferredHeight: Theme.material ? 36 : Theme.spacing.large
                radius: Theme.material ? Theme.corner(12) : 0
                color: !Theme.material ? "transparent"
                    : line.glyph === "error" ? Theme.errorContainer
                    : line.glyph === "check" ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                Icon {
                    anchors.centerIn: parent
                    visible: !line.busy
                    name: line.glyph
                    size: Theme.spacing.large
                    color: !Theme.material ? line.glyphColor
                        : line.glyph === "error" ? Theme.m3onErrorContainer
                        : line.glyph === "check" ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                    Accessible.role: Accessible.Indicator
                    Accessible.name: Api.t(line.glyph === "error" ? "downloader_status_failed" :
                        line.glyph === "check" ? "downloader_status_completed" : "downloader_status_waiting")
                }
                Loading { anchors.centerIn: parent; visible: line.busy; size: Theme.spacing.large }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.unit
                AppText {
                    Layout.fillWidth: true
                    text: line.title
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Theme.material ? Font.Medium : Font.Normal
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    visible: !!text
                    text: line.subtitle
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    elide: Text.ElideRight
                    maximumLineCount: 2
                    wrapMode: Text.Wrap
                }
            }
            RowLayout { id: end }
        }
    }
}
