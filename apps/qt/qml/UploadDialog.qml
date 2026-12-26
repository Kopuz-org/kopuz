pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs
import QtQuick.Shapes
import QtQuick.Controls.Basic as Controls

Dialog {
    id: dialog
    title: Api.t("upload_music")
    property string sourceId
    property int session: 0
    property var targets: ({})
    property string error: ""
    property string albumId: ""
    property bool sending: false
    property bool inspecting: false
    property string current: ""
    property int limit: 0
    property alias albumTitle: titleField.text
    property alias files: queue
    readonly property var albums: targets.albums || []
    readonly property var album: albums.find(item => item.id === albumId)
    readonly property bool creating: albumId === ":new"
    readonly property bool busy: sending || inspecting
    property int waiting: 0
    readonly property bool ready: !busy && waiting > 0 && (!creating || !!albumTitle.trim())
    closePolicy: busy || waiting ? Controls.Popup.NoAutoClose : Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    Shortcut {
        enabled: dialog.opened && dialog.activeFocus && dialog.waiting > 0 && !dialog.busy
        sequence: "Escape"
        onActivated: dialog.dismiss()
    }
    ListModel { id: queue }

    function start(source) {
        if (opened || !source?.capabilities?.uploads) return
        ++session
        sourceId = source.id
        queue.clear()
        waiting = 0
        albumId = ""
        albumTitle = ""
        artist.text = ""
        targets = {}
        loadTargets()
        open()
    }
    function loadTargets() {
        error = ""
        const mine = session
        Api.call("GetUploadTargets", { id: sourceId }, reply => {
            if (mine === session) targets = reply
        }, failure => { if (mine === session) error = failure.message })
    }
    function dismiss() {
        if (busy) return
        if (!waiting) {
            close()
            return
        }
        Nav.prompt({
            title: Api.t("form_discard_title"), text: Api.t("form_discard_body"),
            confirm: Api.t("discard_changes"), destructive: true, done: () => dialog.close()
        })
    }
    readonly property var extensions: ["mp3", "m4a", "flac", "wav", "ogg", "opus", "wma", "aiff", "alac", "aac"]
    function paths(urls) {
        return urls.filter(url => /^file:/i.test(url.toString()))
            .map(url => Api.localPath(url)).filter(path => extensions.includes(path.split(".").pop().toLowerCase()))
    }
    function add(urls) {
        if (busy) return
        const picked = new Set(paths(urls))
        for (let i = 0; i < queue.count; ++i) picked.delete(queue.get(i).path)
        if (!picked.size) return
        inspect([...picked], -1)
    }
    function inspect(picked, retry) {
        inspecting = true
        Api.upload(picked, reply => {
            inspecting = false
            limit = reply.limit
            for (const file of reply.files) {
                const reason = file.error ? Api.t("music_upload_read_failed", { error: file.error })
                    : file.bytes > limit ? Api.t("music_upload_too_large") : ""
                const entry = {
                    path: file.path, filename: file.path.split(/[\\/]/).pop(), bytes: file.bytes,
                    status: reason ? "failed" : "waiting", reason
                }
                if (retry >= 0) queue.set(retry, entry)
                else queue.append(entry)
                if (!reason) ++waiting
            }
        }, failure => {
            inspecting = false
            Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
        }, true)
    }
    function remove(index) {
        if (busy) return
        if (queue.get(index).status === "waiting") --waiting
        queue.remove(index)
    }
    function send() {
        if (!ready) return
        const indices = []
        let bytes = 0
        for (let i = 0; i < queue.count; ++i) {
            if (queue.get(i).status !== "waiting") continue
            indices.push(i)
            bytes += queue.get(i).bytes
        }
        sending = true
        let sent = 0
        function advance() {
            if (!indices.length) {
                sending = false
                current = ""
                if (sent) {
                    Store.uploaded(sourceId)
                    Store.raise(Api.t("music_uploaded", { count: sent }))
                    if (Store.sourceId === sourceId && Store.capabilities.sync)
                        Store.startJob("JOB_KIND_LIBRARY_SYNC")
                }
                for (let i = 0; i < queue.count; ++i)
                    if (queue.get(i).status !== "done") return
                close()
                return
            }
            const batch = indices.splice(0, creating ? indices.length : 1)
            for (const index of batch) queue.setProperty(index, "status", "uploading")
            const body = { sourceId, files: batch.map(index => queue.get(index).path) }
            current = creating ? albumTitle.trim() : queue.get(batch[0]).filename
            if (creating) body.newAlbum = { title: current, artist: artist.text.trim() }
            else if (albumId) body.album = albumId
            if (creating && bytes > limit) settle(Api.t("upload_album_too_large"))
            else Api.upload(body, () => settle(""), failure => settle(failure.message))
            function settle(reason) {
                for (const index of batch)
                    queue.set(index, { status: reason ? "failed" : "done", reason })
                waiting -= batch.length
                if (!reason) sent += batch.length
                advance()
            }
        }
        advance()
    }

    AppText {
        Layout.fillWidth: true
        text: Api.t("upload_tags_hint")
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }
    DropArea {
        id: drop
        Layout.fillWidth: true
        implicitHeight: choices.implicitHeight + 2 * Theme.spacing.large
        enabled: !dialog.busy
        onEntered: drag => drag.accepted = drag.hasUrls && dialog.paths(drag.urls).length > 0
        onDropped: event => {
            dialog.add(event.urls)
            event.accept(Qt.CopyAction)
        }
        Shape {
            anchors.fill: parent
            layer.enabled: GraphicsInfo.api === GraphicsInfo.Software
            ShapePath {
                strokeColor: drop.containsDrag ? Theme.primaryIndicator : Theme.outline
                strokeStyle: ShapePath.DashLine
                strokeWidth: Theme.unit / 3
                dashPattern: [3, 3]
                fillColor: drop.containsDrag ? Theme.alpha(Theme.primary, 0.10) : Theme.material ? Theme.surfaceContainer : "transparent"
                PathRectangle {
                    x: Theme.unit
                    y: Theme.unit
                    width: drop.width - 2 * Theme.unit
                    height: drop.height - 2 * Theme.unit
                    radius: Theme.material ? Theme.corner(20) : Theme.rounding.normal
                }
            }
        }
        ColumnLayout {
            id: choices
            anchors.centerIn: parent
            spacing: Theme.spacing.normal
            AppText { Layout.alignment: Qt.AlignHCenter; color: Theme.m3onSurfaceVariant; text: Api.t("upload_drop_hint") }
            TextButton {
                Layout.alignment: Qt.AlignHCenter
                kind: "tonal"
                icon: "add"
                text: Api.t("upload_choose_files")
                disabled: dialog.busy
                onClicked: picker.open()
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        visible: !!dialog.error
        AppText { Layout.fillWidth: true; color: Theme.error; wrapMode: Text.Wrap; text: dialog.error }
        TextButton { kind: "text"; text: Api.t("retry"); onClicked: dialog.loadTargets() }
    }
    Dropdown {
        id: destination
        Layout.fillWidth: true
        visible: dialog.albums.length > 0 || !!dialog.targets.newAlbums
        enabled: !dialog.busy
        text: dialog.creating ? Api.t("upload_album_new") : dialog.album
            ? [dialog.album.title, dialog.album.artist].filter(Boolean).join(" · ") : Api.t("upload_album_from_tags")
        onClicked: {
            const options = [{ id: "", title: Api.t("upload_album_from_tags") }].concat(dialog.albums)
            if (dialog.targets.newAlbums) options.push({ id: ":new", title: Api.t("upload_album_new") })
            Nav.menu(options.map(item => ({
                label: [item.title, item.artist].filter(Boolean).join(" · "),
                checked: item.id === dialog.albumId,
                action: () => dialog.albumId = item.id
            })), destination, 0, height + Theme.unit)
        }
    }
    TextInputField {
        id: titleField
        Layout.fillWidth: true
        visible: dialog.creating
        enabled: !dialog.busy
        placeholder: Api.t("title")
    }
    TextInputField {
        id: artist
        Layout.fillWidth: true
        visible: dialog.creating
        enabled: !dialog.busy
        placeholder: Api.t("artist") + " · " + Api.t("upload_album_artist_hint")
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: queue.count > 0
        spacing: Theme.material ? 2 : Theme.spacing.normal
        Repeater {
            model: queue
            delegate: Rectangle {
                id: row
                required property int index
                required property string filename
                required property string path
                required property string status
                required property real bytes
                required property string reason
                Layout.fillWidth: true
                implicitHeight: rowLayout.implicitHeight + (Theme.material ? Theme.spacing.normal * 2 : 0)
                readonly property real outer: Theme.corner(16)
                readonly property real inner: Theme.corner(4)
                topLeftRadius: Theme.material ? (row.index === 0 ? outer : inner) : 0
                topRightRadius: topLeftRadius
                bottomLeftRadius: Theme.material ? (row.index === queue.count - 1 ? outer : inner) : 0
                bottomRightRadius: bottomLeftRadius
                color: Theme.material ? Theme.surfaceContainer : "transparent"
                RowLayout {
                    id: rowLayout
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.leftMargin: Theme.material ? Theme.spacing.normal : 0
                    anchors.rightMargin: Theme.material ? Theme.spacing.normal : 0
                    spacing: Theme.spacing.normal
                    Icon {
                        name: row.reason ? "error" : row.status === "done" ? "check" : "note"
                        size: Theme.spacing.large
                        color: row.reason ? Theme.error : row.status === "done" ? Theme.primaryIndicator : Theme.m3onSurfaceVariant
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Theme.unit
                        AppText {
                            Layout.fillWidth: true
                            text: row.filename
                            color: Theme.m3onSurface
                            elide: Text.ElideMiddle
                        }
                        AppText {
                            Layout.fillWidth: true
                            text: [Api.bytes(row.bytes), row.reason || Api.t(row.status === "done" ? "upload_done" :
                                row.status === "uploading" ? "uploading_music" : "downloader_status_waiting", {name:row.filename})].join(" · ")
                            color: row.reason ? Theme.error : Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            wrapMode: Text.Wrap
                        }
                    }
                    Loading { visible: row.status === "uploading"; size: Theme.spacing.large }
                    IconButton {
                        visible: !dialog.busy && row.status === "failed"
                        icon: "refresh"
                        kind: Theme.material ? "tonal" : "standard"
                        tip: Api.t("retry")
                        onClicked: dialog.inspect([row.path], row.index)
                    }
                    IconButton {
                        visible: !dialog.busy && row.status !== "done"
                        icon: "close"
                        kind: Theme.material ? "tonal" : "standard"
                        tip: Api.t("remove")
                        onClicked: dialog.remove(row.index)
                    }
                }
            }
        }
    }
    FileDialog {
        id: picker
        title: Api.t("upload_choose_files")
        fileMode: FileDialog.OpenFiles
        nameFilters: [Api.t("upload_music") + " (*." + dialog.extensions.join(" *.") + ")"]
        onAccepted: dialog.add(selectedFiles)
    }
    actions: [
        ColumnLayout {
            Layout.preferredWidth: Math.max(0, dialog.availableWidth - closeButton.implicitWidth - submit.implicitWidth - Theme.spacing.large)
            visible: dialog.busy
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurfaceVariant
                text: dialog.current ? Api.t("uploading_music", {name:dialog.current}) : ""
                elide: Text.ElideMiddle
            }
            LinearProgress {
                Layout.fillWidth: true
                value: dialog.creating || !dialog.sending ? -1 : (queue.count - dialog.waiting) / Math.max(1, queue.count)
            }
        },
        TextButton { id: closeButton; kind: "text"; text: Api.t("close"); disabled: dialog.busy; onClicked: dialog.dismiss() },
        TextButton {
            id: submit
            text: Api.t("upload_start", {count: dialog.waiting})
            disabled: !dialog.ready
            onClicked: dialog.send()
        }
    ]
}
