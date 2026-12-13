import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs
import Kopuz

Dialog {
    id: sheet
    property var track: null
    property var tracks: []
    readonly property bool batch: tracks.length > 1
    readonly property bool editable: !!Store.capabilities.editTags
    property string cover: ""

    icon: editable ? "edit" : "info"
    title: batch ? qsTr("Edit %1 songs").arg(tracks.length) : editable ? qsTr("Edit info") : qsTr("Song info")

    function edit(song) {
        tracks = [song]
        track = song
        cover = ""
        titleField.text = song.title || ""
        artistField.text = song.artist || ""
        albumField.text = song.album || ""
        numberField.text = song.trackNumber ? String(song.trackNumber) : ""
        discField.text = song.discNumber ? String(song.discNumber) : ""
        open()
    }

    function editAll(songs) {
        if (songs.length === 1)
            return edit(songs[0])
        tracks = songs
        track = null
        cover = ""
        const same = field => songs.every(song => (song[field] || "") === (songs[0][field] || "")) ? songs[0][field] || "" : ""
        titleField.text = ""
        artistField.text = same("artist")
        albumField.text = same("album")
        numberField.text = ""
        discField.text = ""
        open()
    }

    function coverChange() {
        if (cover === "remove")
            return { remove: {} }
        if (cover) {
            const bytes = Daemon.readBase64(cover)
            if (bytes)
                return { set: bytes }
        }
        return null
    }

    function save() {
        const change = coverChange()
        if (batch) {
            let left = tracks.length
            for (const song of tracks) {
                const patch = { key: song.key }
                if (artistField.text.trim() && artistField.text !== (song.artist || ""))
                    patch.artist = artistField.text
                if (albumField.text.trim() && albumField.text !== (song.album || ""))
                    patch.album = albumField.text
                const disc = parseInt(discField.text)
                if (disc > 0)
                    patch.discNumber = disc
                if (change)
                    patch.cover = change
                Api.call("UpdateTrackMetadata", patch, () => {
                    left -= 1
                    if (left === 0)
                        Store.raise(qsTr("Saved %1 songs").arg(sheet.tracks.length))
                })
            }
            sheet.close()
            return
        }
        const patch = { key: track.key }
        if (titleField.text !== (track.title || ""))
            patch.title = titleField.text
        if (artistField.text !== (track.artist || ""))
            patch.artist = artistField.text
        if (albumField.text !== (track.album || ""))
            patch.album = albumField.text
        const number = parseInt(numberField.text)
        if (numberField.text.trim() === "" && track.trackNumber)
            patch.clearTrackNumber = true
        else if (number > 0 && number !== track.trackNumber)
            patch.trackNumber = number
        const disc = parseInt(discField.text)
        if (discField.text.trim() === "" && track.discNumber)
            patch.clearDiscNumber = true
        else if (disc > 0 && disc !== track.discNumber)
            patch.discNumber = disc
        if (change)
            patch.cover = change
        Api.call("UpdateTrackMetadata", patch, () => {
            Store.raise(Api.t("setting_saved"))
            sheet.close()
        })
    }

    readonly property var details: {
        if (!track)
            return []
        const rows = []
        const audio = [track.format || "", track.bitDepth ? track.bitDepth + "-bit" : "", track.khz ? (track.khz / 1000).toFixed(1).replace(/\.0$/, "") + " kHz" : "", track.bitrate ? track.bitrate + " kbps" : ""].filter(part => !!part)
        if (audio.length > 0)
            rows.push([qsTr("Audio"), audio.join(" · ")])
        if (track.durationMs)
            rows.push([qsTr("Length"), Api.clock(track.durationMs)])
        if (track.plays)
            rows.push([Api.t("plays"), track.plays])
        rows.push([track.key.startsWith("/") ? qsTr("File") : qsTr("Key"), track.key])
        if (track.musicbrainzRecordingId)
            rows.push([Api.t("musicbrainz_recording"), track.musicbrainzRecordingId])
        if (track.musicbrainzReleaseId)
            rows.push([Api.t("musicbrainz_release"), track.musicbrainzReleaseId])
        const flags = [track.offline ? Api.t("library_chip_downloaded") : "", track.cached ? Api.t("cached_mark") : "", track.explicit ? Api.t("explicit") : ""].filter(part => !!part)
        if (flags.length > 0)
            rows.push([qsTr("Status"), flags.join(" · ")])
        return rows
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 16
        visible: !sheet.batch

        Cover {
            Layout.preferredWidth: 96
            Layout.preferredHeight: 96
            source: sheet.cover ? (sheet.cover === "remove" ? "" : Api.fileUrl(sheet.cover))
                : Api.art(sheet.track ? sheet.track.artwork || null : null, false)
            radius: Theme.rounding.small
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 6
            visible: sheet.editable
            TextButton {
                kind: "tonal"
                icon: "edit"
                text: qsTr("Change Cover…")
                onClicked: picker.open()
            }
            TextButton {
                kind: "text"
                icon: "delete"
                text: qsTr("Remove Cover")
                visible: sheet.cover !== "remove" && !!(sheet.track && sheet.track.artwork)
                onClicked: sheet.cover = "remove"
            }
        }
        Item { Layout.fillWidth: true; visible: !sheet.editable }
    }

    TextButton {
        visible: sheet.batch && sheet.editable
        kind: "tonal"
        icon: "edit"
        text: sheet.cover && sheet.cover !== "remove" ? qsTr("Cover: %1").arg(sheet.cover.split("/").pop()) : qsTr("Set One Cover for All…")
        onClicked: picker.open()
    }

    AppText {
        Layout.fillWidth: true
        visible: sheet.batch
        text: qsTr("Fields left blank keep each song's own value.")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.small
        wrapMode: Text.Wrap
    }

    Label { text: Api.t("title"); visible: !sheet.batch }
    TextInputField { id: titleField; Layout.fillWidth: true; visible: !sheet.batch; enabled: sheet.editable }
    Label { text: Api.t("artist") }
    TextInputField { id: artistField; Layout.fillWidth: true; enabled: sheet.editable; placeholder: sheet.batch ? qsTr("Keep") : "" }
    Label { text: Api.t("album") }
    TextInputField { id: albumField; Layout.fillWidth: true; enabled: sheet.editable; placeholder: sheet.batch ? qsTr("Keep") : "" }
    RowLayout {
        Layout.fillWidth: true
        spacing: 12
        ColumnLayout {
            Layout.fillWidth: true
            visible: !sheet.batch
            Label { text: Api.t("replay_gain_mode_track") }
            TextInputField { id: numberField; Layout.fillWidth: true; enabled: sheet.editable }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Label { text: qsTr("Disc") }
            TextInputField { id: discField; Layout.fillWidth: true; enabled: sheet.editable; placeholder: sheet.batch ? qsTr("Keep") : "" }
        }
    }

    GridLayout {
        Layout.fillWidth: true
        Layout.topMargin: 8
        visible: sheet.details.length > 0
        columns: 2
        columnSpacing: 16
        rowSpacing: 6
        Repeater {
            model: sheet.details.length * 2
            delegate: AppText {
                required property int index
                readonly property var pair: sheet.details[Math.floor(index / 2)]
                Layout.fillWidth: index % 2 === 1
                text: pair ? pair[index % 2] : ""
                color: index % 2 === 0 ? Theme.m3onSurfaceVariant : Theme.m3onSurface
                font.pixelSize: Theme.font.small
                font.weight: index % 2 === 0 ? Font.DemiBold : Font.Normal
                wrapMode: index % 2 === 1 ? Text.WrapAnywhere : Text.NoWrap
                MouseArea {
                    anchors.fill: parent
                    enabled: index % 2 === 1
                    cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                    onClicked: Nav.copy(parent.text, qsTr("Copied"))
                }
            }
        }
    }

    FileDialog {
        id: picker
        title: qsTr("Pick a cover")
        nameFilters: [qsTr("Images (*.jpg *.jpeg *.png *.webp)")]
        onAccepted: sheet.cover = Api.localPath(selectedFile)
    }

    actions: [
        TextButton { kind: "text"; text: sheet.editable ? Api.t("cancel") : Api.t("close"); onClicked: sheet.close() },
        TextButton { visible: sheet.editable; text: Api.t("save"); onClicked: sheet.save() }
    ]

    component Label: AppText {
        Layout.topMargin: 4
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        font.weight: Font.DemiBold
    }
}
