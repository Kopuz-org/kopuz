import QtQuick
import QtQuick.Layouts

Dialog {
    id: dialog
    required property var tracks
    property alias output: folder.text
    property string jobId: ""
    property bool starting: false
    property bool cancelling: false
    property string outcome: ""
    property bool failed: false
    readonly property var progress: Store.jobs[jobId] || null
    readonly property bool busy: starting || jobId !== ""
    icon: "album"
    title: Api.t("cd_rip_flac")
    onOpened: if (!busy) { outcome = ""; failed = false }

    function start() {
        if (busy || !output.trim() || !tracks.length)
            return
        outcome = ""
        failed = false
        starting = true
        Api.call("RipAudio", { keys: tracks.map(track => track.key), outputDir: output.trim() }, reply => {
            if (dialog.starting)
                dialog.jobId = reply.jobId
            dialog.starting = false
        }, error => {
            dialog.starting = false
            dialog.failed = true
            dialog.outcome = error.message
        })
    }

    function cancel() {
        cancelling = true
        Api.call("CancelJob", { id: jobId }, null, error => {
            dialog.cancelling = false
            dialog.failed = true
            dialog.outcome = error.message
        })
    }

    Connections {
        target: Store
        function onJobFinished(job) {
            if (dialog.starting ? job.kind !== "JOB_KIND_AUDIO_RIP" : job.id !== dialog.jobId)
                return
            dialog.jobId = ""
            dialog.starting = false
            dialog.cancelling = false
            dialog.failed = !!job.error
            dialog.outcome = job.error?.message || Api.t(job.ok ? "cd_rip_finished" : "cd_rip_cancelled")
        }
    }

    AppText { color: Theme.m3onSurface; Layout.fillWidth: true; text: Api.t("cd_rip_help"); wrapMode: Text.Wrap }
    AppText { color: Theme.m3onSurface; Layout.fillWidth: true; text: Api.t("cd_output_directory"); wrapMode: Text.Wrap }
    RowLayout {
        Layout.fillWidth: true
        enabled: !dialog.busy
        TextInputField {
            id: folder
            Layout.fillWidth: true
            placeholder: Api.t("cd_output_directory")
            onAccepted: dialog.start()
        }
        IconButton {
            icon: "folder"
            tip: Api.t("downloader_pick_folder")
            onClicked: Nav.folderRequested(path => dialog.output = path)
        }
    }
    AppText {
        color: Theme.m3onSurface
        Layout.fillWidth: true
        visible: text.length > 0
        text: dialog.progress?.message || ""
        wrapMode: Text.Wrap
    }
    LinearProgress {
        Layout.fillWidth: true
        visible: dialog.busy
        value: dialog.progress?.total ? (dialog.progress.current || 0) / dialog.progress.total : -1
    }
    AppText {
        Layout.fillWidth: true
        visible: text.length > 0
        text: dialog.outcome || (dialog.busy ? Api.t("cd_rip_runs_on") : "")
        color: dialog.failed ? Theme.error : Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }
    actions: [
        TextButton {
            kind: "text"
            text: Api.t(dialog.busy ? "cd_rip_hide" : "close")
            onClicked: dialog.close()
        },
        TextButton {
            text: Api.t(dialog.busy ? "cancel" : "cd_rip_flac")
            disabled: dialog.busy ? dialog.starting || dialog.cancelling : !dialog.output.trim() || !dialog.tracks.length
            onClicked: dialog.busy ? dialog.cancel() : dialog.start()
        }
    ]
}
