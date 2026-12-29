pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs
import QtQuick.Controls.Basic as Controls
import Kopuz

Dialog {
    id: sheet
    property int session: 0
    property var track: null
    property var tracks: []
    property string cover
    property string failure
    property bool reading: false
    property bool editing: false
    property bool saving: false
    property int progress: 0
    readonly property bool batch: tracks.length > 1
    readonly property bool editable: !!Store.capabilities.editTags
    readonly property string credits: track?.credits?.length ? track.credits.map(credit => credit.name).join(", ") : track?.artist || ""
    readonly property bool dirty: batch ? !!(artistField.text.trim() || albumField.text.trim() || discField.text.trim() || cover)
        : !!track && (!!cover || titleField.text !== (track.title || "") || artistField.text !== credits
            || albumField.text !== (track.album || "") || numberField.text !== String(track.trackNumber ?? "")
            || discField.text !== String(track.discNumber ?? ""))
    readonly property bool ready: editing && editable && dirty && !saving && !numberField.invalid && !discField.invalid

    title: Api.t(editing ? "edit_metadata" : "metadata")
    closePolicy: editing && !(batch && saving) ? Controls.Popup.NoAutoClose
        : Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    onClosed: ++session
    Shortcut {
        enabled: sheet.opened && sheet.activeFocus && sheet.editing && !sheet.saving
        sequence: "Escape"
        onActivated: sheet.cancel()
    }
    Shortcut {
        enabled: sheet.opened && sheet.activeFocus && !sheet.editing
        sequences: ["Return", "Enter"]
        onActivated: sheet.close()
    }

    function edit(song) {
        tracks = [song]
        track = null
        editing = saving = false
        cover = ""
        load()
        open()
    }
    function load() {
        const mine = ++session
        const key = tracks[0].key
        failure = ""
        reading = true
        Api.call("GetTracksByKeys", { keys:[key] }, reply => {
            if (session !== mine) return
            reading = false
            track = (reply.items || []).find(item => item.key === key) || null
            if (!track) failure = Api.t("error_code_not_found")
        }, error => {
            if (session !== mine) return
            reading = false
            failure = error.message || Api.t("metadata_read_failed")
        })
    }
    function editAll(songs) {
        if (!songs.length) return
        if (songs.length === 1) return edit(songs[0])
        if (!editable) return
        ++session
        tracks = songs
        track = null
        reading = saving = false
        open()
        begin()
    }
    function begin() {
        if (!editable || (!batch && !track)) return
        cover = failure = ""
        progress = 0
        titleField.text = track?.title || ""
        artistField.text = credits
        albumField.text = track?.album || ""
        numberField.text = String(track?.trackNumber ?? "")
        discField.text = String(track?.discNumber ?? "")
        editing = true
        Qt.callLater(() => (batch ? artistField : titleField).focusInput())
    }
    function cancel() {
        if (!editing || (batch && saving)) return close()
        if (saving) return
        const mine = session
        const discard = () => {
            if (session !== mine) return
            if (batch) return close()
            cover = failure = ""
            editing = false
        }
        if (!dirty) return discard()
        Nav.prompt({title: Api.t("form_discard_title"), text: Api.t("form_discard_body"),
            confirm: Api.t("discard_changes"), destructive:true, done:discard})
    }
    function failed(reason) {
        saving = false
        failure = reason
        Store.raise(reason, "NOTICE_LEVEL_ERROR")
    }
    function save() {
        if (!ready) return
        const patch = {}
        if (cover === "remove") patch.cover = {remove:{}}
        else if (cover) {
            const bytes = Daemon.readBase64(cover)
            if (!bytes) return failed(Api.t("cover_read_failed", { error: cover.split("/").pop() }))
            patch.cover = {set:bytes}
        }
        const mine = session
        failure = ""
        saving = true
        if (batch) {
            if (artistField.text.trim()) patch.artist = artistField.text.trim()
            if (albumField.text.trim()) patch.album = albumField.text.trim()
            if (discField.text.trim()) patch.discNumber = Number(discField.text)
            writeBatch(tracks.map(song => song.key), patch, mine)
            return
        }
        patch.key = track.key
        // Omitting the artist would collapse a multi-artist tag into a single credit.
        patch.artist = artistField.text
        if (titleField.text !== (track.title || "")) patch.title = titleField.text
        if (albumField.text !== (track.album || "")) patch.album = albumField.text
        for (const [field, name, clear] of [[numberField,"trackNumber","clearTrackNumber"], [discField,"discNumber","clearDiscNumber"]]) {
            if (field.text === String(track[name] ?? "")) continue
            if (field.text.trim()) patch[name] = Number(field.text)
            else patch[clear] = true
        }
        Api.call("UpdateTrackMetadata", patch, reply => {
            if (session !== mine) return
            track = reply
            cover = ""
            saving = editing = false
            Store.raise(Api.t("setting_saved"))
        }, error => {
            if (session === mine) failed(error.message)
        })
    }
    function writeBatch(keys, patch, mine) {
        let done = 0
        progress = 0
        function next() {
            if (done === keys.length) {
                Store.raise(Api.t("metadata_batch_saved", {count:done}))
                if (sheet.session === mine) {
                    sheet.saving = false
                    sheet.close()
                }
                return
            }
            Api.call("UpdateTrackMetadata", Object.assign({key:keys[done]}, patch), () => {
                ++done
                if (sheet.session === mine) sheet.progress = done
                next()
            }, error => {
                const reason = done ? Api.t("metadata_batch_partial", {saved:done, total:keys.length, error:error.message}) : error.message
                if (sheet.session === mine) sheet.failed(reason)
                else Store.raise(reason, "NOTICE_LEVEL_ERROR")
            })
        }
        next()
    }

    readonly property var details: {
        if (!track || editing) return []
        const rows = []
        function fact(key, value) {
            if (value !== undefined && value !== null && value !== "") rows.push([Api.t(key), String(value)])
        }
        fact("title", track.title)
        fact("artist", credits)
        fact("album", track.album)
        fact("track_number", track.trackNumber)
        fact("disc_number", track.discNumber)
        if (track.durationMs) fact("duration", Api.clock(track.durationMs))
        if (track.khz) fact("sample_rate", Api.t("sample_rate_khz", {khz:track.khz / 1000}))
        if (track.bitDepth) fact("bit_depth", Api.t("bit_depth_bits", {bits:track.bitDepth}))
        if (track.bitrate) fact("bitrate", Api.t("bitrate_kbps", {kbps:track.bitrate}))
        if (track.format) rows.push([Api.t("library_column_format"), track.format])
        fact("plays", track.plays)
        fact("musicbrainz_release", track.musicbrainzReleaseId)
        fact("musicbrainz_recording", track.musicbrainzRecordingId)
        fact("musicbrainz_track", track.musicbrainzTrackId)
        const flags = [track.offline ? Api.t("library_chip_downloaded") : "", track.cached ? Api.t("cached_mark") : "", track.explicit ? Api.t("explicit") : ""].filter(Boolean)
        if (flags.length) rows.push([Api.t("mac_status"), flags.join(" · ")])
        return rows
    }

    Loading { Layout.alignment: Qt.AlignHCenter; visible: sheet.reading }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !sheet.editing && !!sheet.failure
        error: true
        title: Api.t("metadata_read_failed")
        detail: sheet.failure
        onAction: sheet.load()
    }

    RowLayout {
        Layout.fillWidth: true
        visible: !!sheet.track || sheet.batch
        spacing: Theme.spacing.large
        Cover {
            id: art
            visible: !sheet.batch || !!sheet.cover
            Layout.preferredWidth: Theme.toolbarButton * 2
            Layout.preferredHeight: Layout.preferredWidth
            radius: Theme.material ? Theme.corner(16) : Theme.rounding.small
            source: sheet.cover ? (sheet.cover === "remove" ? "" : Api.fileUrl(sheet.cover)) : Api.art(sheet.track?.artwork || null, false)
            StateLayer {
                id: picture
                disabled: !sheet.editing || sheet.saving
                radius: art.radius
                label: Api.t(art.source ? "change_photo" : "add_photo")
                onActivated: picker.open()
                Tooltip { text: picture.label; shown: picture.containsMouse && !picture.disabled }
            }
        }
        AppText {
            Layout.fillWidth: true
            visible: sheet.batch
            text: Api.t("metadata_batch_count", {count:sheet.tracks.length})
            color: Theme.m3onSurface
            wrapMode: Text.Wrap
        }
        TextButton {
            visible: sheet.editing
            disabled: sheet.saving
            kind: "tonal"
            icon: "edit"
            text: picture.label
            onClicked: picker.open()
        }
        IconButton {
            visible: sheet.editing && !!art.source
            disabled: sheet.saving
            icon: "delete"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("remove_photo")
            onClicked: sheet.cover = sheet.track?.artwork ? "remove" : ""
        }
        Item { Layout.fillWidth: true; visible: !sheet.batch }
    }

    component Field: ColumnLayout {
        id: field
        property alias text: input.text
        property alias placeholder: input.placeholder
        property bool numeric: false
        property string label
        readonly property bool invalid: numeric && !!text.trim() && (!/^[0-9]+$/.test(text.trim()) || Number(text) > 4294967295)
        function focusInput() { input.focusInput() }
        Layout.fillWidth: true
        spacing: Theme.unit
        AppText {
            text: field.label
            color: field.invalid ? Theme.error : Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.smaller
            font.weight: Theme.weighted(Font.DemiBold, Theme.font.smaller)
        }
        TextInputField {
            id: input
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            enabled: !sheet.saving
            onAccepted: sheet.save()
            onActiveFocusChanged: if (activeFocus) sheet.reveal(field)
        }
        AppText {
            Layout.fillWidth: true
            visible: field.invalid
            text: Api.t("metadata_number_invalid")
            color: Theme.error
            font.pixelSize: Theme.font.small
            wrapMode: Text.Wrap
        }
    }

    ColumnLayout {
        visible: sheet.editing
        Layout.fillWidth: true
        spacing: Theme.spacing.normal
        Field { id: titleField; objectName: "tagTitle"; label: Api.t("title"); visible: !sheet.batch }
        Field { id: artistField; objectName: "tagArtist"; label: Api.t("artist"); placeholder: sheet.batch ? Api.t("metadata_batch_keep") : "" }
        Field { id: albumField; objectName: "tagAlbum"; label: Api.t("album"); placeholder: sheet.batch ? Api.t("metadata_batch_keep") : "" }
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spacing.normal
            Field { id: numberField; objectName: "tagNumber"; label: Api.t("track_number"); visible: !sheet.batch; numeric: true }
            Field {
                id: discField
                objectName: "tagDisc"
                label: Api.t("disc_number")
                numeric: true
                placeholder: sheet.batch ? Api.t("metadata_batch_keep") : ""
            }
        }
        Rectangle {
            id: banner
            Layout.fillWidth: true
            visible: !!sheet.failure
            implicitHeight: reason.implicitHeight + 2 * Theme.spacing.normal
            radius: Theme.material ? Theme.corner(16) : Theme.rounding.normal
            color: Theme.errorContainer
            AppText {
                id: reason
                anchors.centerIn: parent
                width: parent.width - 2 * Theme.spacing.normal
                text: sheet.failure
                color: Theme.m3onErrorContainer
                wrapMode: Text.Wrap
                Accessible.role: Accessible.AlertMessage
            }
            onVisibleChanged: if (visible) Qt.callLater(() => sheet.reveal(banner))
        }
        AppText {
            Layout.fillWidth: true
            text: sheet.batch ? Api.t("qt_tags") : Api.t("metadata_edit_warning")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.small
            font.italic: true
            wrapMode: Text.Wrap
        }
    }

    Rectangle {
        Layout.fillWidth: true
        visible: sheet.details.length > 0
        implicitHeight: detailsGrid.implicitHeight + (Theme.material ? Theme.spacing.large * 2 : 0)
        radius: Theme.material ? Theme.corner(20) : 0
        color: Theme.material ? Theme.surfaceContainer : "transparent"
        GridLayout {
            id: detailsGrid
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.large : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.large : 0
            columns: 2
            columnSpacing: Theme.spacing.large
            rowSpacing: Theme.spacing.small
            Repeater {
                model: sheet.details.length * 2
                delegate: AppText {
                    required property int index
                    readonly property var pair: sheet.details[Math.floor(index / 2)]
                    Layout.fillWidth: index % 2 === 1
                    Layout.minimumWidth: 0
                    text: pair ? pair[index % 2] : ""
                    color: index % 2 === 0 ? Theme.m3onSurfaceVariant : Theme.m3onSurface
                    font.pixelSize: Theme.font.normal
                    font.weight: Theme.weighted(index % 2 === 0 ? Font.DemiBold : Font.Normal, Theme.font.normal)
                    wrapMode: index % 2 === 1 ? Text.WrapAnywhere : Text.NoWrap
                    MouseArea {
                        anchors.fill: parent
                        enabled: index % 2 === 1
                        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                        onClicked: Nav.copy(parent.text, Api.t("qt_copied"))
                    }
                }
            }
        }
    }

    FileDialog {
        id: picker
        title: Api.t("choose_image")
        nameFilters: [Api.t("qt_images") + " (*.jpg *.jpeg *.png *.webp *.gif *.avif *.bmp)"]
        onAccepted: sheet.cover = Api.localPath(selectedFile)
    }

    actions: [
        TextButton {
            kind: "text"
            text: Api.t(sheet.editing && !sheet.saving ? "cancel" : "close")
            disabled: sheet.saving && !sheet.batch
            onClicked: sheet.cancel()
        },
        TextButton {
            objectName: "editTags"
            visible: !sheet.editing && sheet.editable && !!sheet.track
            text: Api.t("edit")
            icon: "edit"
            onClicked: sheet.begin()
        },
        TextButton {
            visible: sheet.editing
            text: sheet.saving ? (sheet.batch ? Api.t("metadata_batch_progress", {done:sheet.progress,total:sheet.tracks.length}) : Api.t("saving")) : Api.t("save")
            disabled: !sheet.ready
            onClicked: sheet.save()
        }
    ]
}
