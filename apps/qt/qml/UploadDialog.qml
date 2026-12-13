import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs

Dialog {
    id: dialog
    icon: "open_new"
    title: Api.t("upload_music")

    property var files: []
    property var targets: ({ albums: [], newAlbums: false })
    property string mode: "tags"
    property string albumId: ""
    property bool sending: false
    property string error: ""

    readonly property var source: Store.activeSource
    readonly property var album: (targets.albums || []).find(item => item.id === albumId) || null

    function start() {
        files = []
        mode = "tags"
        albumId = ""
        error = ""
        title_.text = ""
        artist.text = ""
        if (source)
            Api.call("GetUploadTargets", { id: source.id }, reply => dialog.targets = reply, () => dialog.targets = { albums: [], newAlbums: false })
        open()
    }

    function send() {
        if (files.length === 0 || !source)
            return
        const body = { sourceId: source.id, files: files }
        if (mode === "album" && albumId)
            body.album = albumId
        else if (mode === "new")
            body.newAlbum = { title: title_.text.trim(), artist: artist.text.trim() }
        sending = true
        error = ""
        Api.upload(body, () => {
            dialog.sending = false
            Store.raise(Api.plural(qsTr("Uploaded %1 file"), qsTr("Uploaded %1 files"), dialog.files.length))
            if (Store.capabilities.sync)
                Store.startJob("JOB_KIND_LIBRARY_SYNC")
            dialog.close()
        }, failure => {
            dialog.sending = false
            dialog.error = failure.message
        })
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 12
        AppText {
            Layout.fillWidth: true
            text: dialog.files.length === 0 ? qsTr("No files picked yet. Up to 500 MB at a time.") : Api.plural(qsTr("%1 file"), qsTr("%1 files"), dialog.files.length)
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
        }
        TextButton {
            kind: "tonal"
            icon: "add"
            text: qsTr("Pick Files…")
            onClicked: picker.open()
        }
    }

    Repeater {
        model: dialog.files.slice(0, 8)
        delegate: RowLayout {
            required property string modelData
            Layout.fillWidth: true
            spacing: 8
            Icon { name: "note"; size: 18; color: Theme.m3onSurfaceVariant }
            AppText {
                Layout.fillWidth: true
                text: modelData.split("/").pop()
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.normal
                elide: Text.ElideMiddle
            }
            IconButton {
                tip: Api.t("remove")
                icon: "close"
                size: 28
                onClicked: dialog.files = dialog.files.filter(path => path !== modelData)
            }
        }
    }
    AppText {
        visible: dialog.files.length > 8
        text: qsTr("and %1 more").arg(dialog.files.length - 8)
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.small
    }

    Segmented {
        Layout.fillWidth: true
        Layout.topMargin: 8
        options: [{ value: "tags", label: qsTr("By their tags") }]
            .concat((dialog.targets.albums || []).length > 0 ? [{ value: "album", label: qsTr("Into an album") }] : [])
            .concat(dialog.targets.newAlbums ? [{ value: "new", label: qsTr("As a new album") }] : [])
        value: dialog.mode
        onChosen: value => dialog.mode = value
    }

    Dropdown {
        id: albums
        visible: dialog.mode === "album"
        Layout.fillWidth: true
        text: dialog.album ? dialog.album.title + (dialog.album.artist ? " · " + dialog.album.artist : "") : qsTr("Pick an album")
        onClicked: Nav.menu((dialog.targets.albums || []).map(item => ({
            label: item.title + (item.artist ? " · " + item.artist : ""),
            icon: "album",
            checked: item.id === dialog.albumId,
            action: () => dialog.albumId = item.id
        })), albums, 0, albums.height + 4)
    }

    TextInputField { id: title_; Layout.fillWidth: true; visible: dialog.mode === "new"; placeholder: qsTr("Album title") }
    TextInputField { id: artist; Layout.fillWidth: true; visible: dialog.mode === "new"; placeholder: qsTr("Artist (optional)") }

    LinearProgress {
        Layout.fillWidth: true
        visible: dialog.sending
        value: -1
    }
    AppText {
        Layout.fillWidth: true
        visible: dialog.error.length > 0
        text: dialog.error
        color: Theme.error
        wrapMode: Text.Wrap
    }

    FileDialog {
        id: picker
        title: qsTr("Pick music files")
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("Audio (*.mp3 *.flac *.m4a *.aac *.ogg *.opus *.wav *.alac *.aiff)"), qsTr("All files (*)")]
        onAccepted: {
            const picked = selectedFiles.map(url => Api.localPath(url))
            dialog.files = Array.from(new Set(dialog.files.concat(picked)))
        }
    }

    actions: [
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: dialog.close() },
        TextButton {
            text: qsTr("Upload")
            disabled: dialog.sending || dialog.files.length === 0 || (dialog.mode === "album" && !dialog.albumId) || (dialog.mode === "new" && !title_.text.trim())
            onClicked: dialog.send()
        }
    ]
}
