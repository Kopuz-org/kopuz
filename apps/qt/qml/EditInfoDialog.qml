import QtQuick
import QtQuick.Layouts

/// A song's tags: title, artist, album, track and disc, written back to the file by the daemon.
Dialog {
    id: sheet
    property var track: null
    icon: "edit"
    title: qsTr("Edit info")

    function edit(song) {
        track = song
        titleField.text = song.title || ""
        artistField.text = song.artist || ""
        albumField.text = song.album || ""
        numberField.text = song.trackNumber ? String(song.trackNumber) : ""
        discField.text = song.discNumber ? String(song.discNumber) : ""
        open()
    }

    function save() {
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
        Api.call("UpdateTrackMetadata", patch, () => {
            Store.raise(qsTr("Saved"))
            sheet.close()
        })
    }

    Label { text: qsTr("Title") }
    TextInputField { id: titleField; Layout.fillWidth: true }
    Label { text: qsTr("Artist") }
    TextInputField { id: artistField; Layout.fillWidth: true }
    Label { text: qsTr("Album") }
    TextInputField { id: albumField; Layout.fillWidth: true }
    RowLayout {
        Layout.fillWidth: true
        spacing: 12
        ColumnLayout {
            Layout.fillWidth: true
            Label { text: qsTr("Track") }
            TextInputField { id: numberField; Layout.fillWidth: true }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Label { text: qsTr("Disc") }
            TextInputField { id: discField; Layout.fillWidth: true }
        }
    }

    actions: [
        TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: sheet.close() },
        TextButton { text: qsTr("Save"); onClicked: sheet.save() }
    ]

    component Label: Text {
        Layout.topMargin: 4
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.smaller
        font.weight: Font.DemiBold
    }
}
