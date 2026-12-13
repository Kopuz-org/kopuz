import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: tray
    spacing: 8

    readonly property var running: Object.keys(Store.jobs).map(id => Store.jobs[id]).filter(job => !job.automatic)

    function title(kind) {
        switch (kind) {
        case "JOB_KIND_SCAN": return qsTr("Scanning the library")
        case "JOB_KIND_LIBRARY_SYNC": return qsTr("Syncing the library")
        case "JOB_KIND_FAVORITES_SYNC": return qsTr("Syncing favorites")
        case "JOB_KIND_PLAYLIST_SYNC": return qsTr("Syncing playlists")
        case "JOB_KIND_DOWNLOAD": return qsTr("Downloading")
        case "JOB_KIND_URL_DOWNLOAD": return qsTr("Downloading a link")
        case "JOB_KIND_AUDIO_RIP": return qsTr("Saving audio")
        default: return qsTr("Working")
        }
    }

    Repeater {
        model: tray.running
        delegate: Rectangle {
            id: card
            required property var modelData
            Layout.preferredWidth: 300
            implicitHeight: body.implicitHeight + 20
            radius: Theme.rounding.normal
            color: Theme.surfaceContainerHigh
            border.width: 1
            border.color: Theme.outlineVariant

            ColumnLayout {
                id: body
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                anchors.leftMargin: 14
                anchors.rightMargin: 6
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        AppText {
                            Layout.fillWidth: true
                            text: tray.title(card.modelData.kind)
                            color: Theme.m3onSurface
                            font.pixelSize: Theme.font.normal
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                        AppText {
                            Layout.fillWidth: true
                            readonly property var job: card.modelData
                            visible: text.length > 0
                            text: [job.message || job.phase || "", job.total ? (job.current || 0) + " / " + job.total : ""].filter(part => !!part).join("  ·  ")
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.small
                            elide: Text.ElideRight
                        }
                    }
                    IconButton {
                        icon: "close"
                        size: 30
                        tip: Api.t("stop")
                        onClicked: Api.call("CancelJob", { id: card.modelData.id }, () => Store.raise(Api.t("job_stopped")))
                    }
                }
                LinearProgress {
                    Layout.fillWidth: true
                    Layout.rightMargin: 8
                    value: card.modelData.total ? (card.modelData.current || 0) / card.modelData.total : -1
                }
            }
        }
    }
}
