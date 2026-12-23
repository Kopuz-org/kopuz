import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    readonly property string barTitle: genre
    property string genre
    property var raw: []
    readonly property var tracks: listing.sortedRows(raw)
    property bool loaded: false
    property string failure: ""
    property int serial: 0

    Component.onCompleted: load()
    readonly property int stamp: Store.generation("TABLE_TRACKS") + Store.generation("TABLE_ALBUMS")
    onStampChanged: load()

    function load() {
        const mine = ++serial
        if (!raw.length) loaded = false
        failure = ""
        function failed(error) {
            if (page && mine === page.serial) {
                page.failure = error.message || Api.t("library_read_failed")
                page.loaded = true
            }
        }
        Api.call("GetGenres", {}, reply => {
            if (!page || mine !== page.serial)
                return
            // A genre card names one part of a field. The daemon matches the complete field.
            const fields = (reply.genres || []).filter(field => field === page.genre || GenreColors.names(field).includes(page.genre))
            const gathered = []
            function next() {
                if (!page || mine !== page.serial)
                    return
                if (!fields.length) {
                    page.raw = gathered
                    page.loaded = true
                    return
                }
                Api.all("GetGenreTracks", { genre: fields.shift() }, result => ({ items: result.items || [], total: result.total || 0 }), rows => {
                    for (const row of rows)
                        gathered.push(row)
                    next()
                }, failed)
            }
            next()
        }, failed)
    }

    TrackTable {
        id: listing
        objectName: "genreTable"
        fixed: true
        facet: "genre"
        available: column.width
        sort: ({})
        onSorted: (field, down) => listing.sort = { local: field, reverse: down }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: Math.max(summary.implicitHeight + 2 * summary.anchors.margins,
            Math.min(180, page.height - page.controls - page.topPadding - page.gap - actions.implicitHeight - Theme.spacing.extraLarge))
        radius: Theme.rounding.extraLarge
        color: GenreColors.of(page.genre)
        readonly property color ink: Theme.readable("white", color)
        ColumnLayout {
            id: summary
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: Theme.spacing.extraLarge
            spacing: 4
            AppText {
                text: Api.t("genre")
                color: Theme.alpha(parent.parent.ink, 0.85)
                font.pixelSize: Theme.font.normal
                font.weight: Font.DemiBold
            }
            AppText {
                Layout.fillWidth: true
                text: page.genre
                color: parent.parent.ink
                font.pixelSize: Theme.font.display
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
            AppText {
                visible: page.loaded
                text: Api.t("track_count", { count: page.tracks.length })
                color: Theme.alpha(parent.parent.ink, 0.85)
                font.pixelSize: Theme.font.normal
            }
        }
    }

    RowLayout {
        id: actions
        objectName: "genreActions"
        Layout.leftMargin: Theme.spacing.extraLarge
        spacing: 8
        TextButton {
            text: Api.t("play")
            icon: "play"
            disabled: page.tracks.length === 0
            onClicked: Store.playTracks(page.tracks, 0, false)
        }
        TextButton {
            text: Api.t("shuffle")
            icon: "shuffle"
            kind: "tonal"
            disabled: page.tracks.length === 0
            onClicked: Store.playTracks(page.tracks, 0, true)
        }
    }

    TableHeader {
        Layout.leftMargin: Theme.spacing.large
        Layout.bottomMargin: -page.gap
        visible: column.visible && !listing.stacked
        table: listing
    }
    TrackColumn {
        id: column
        visible: page.loaded && !page.failure && page.tracks.length > 0
        table: listing
        primaryList: true
        menuDelete: !!Store.capabilities.deleteFromDisk
        tracks: page.tracks
    }

    LoadingBands {
        tiles: false
        visible: !page.loaded
    }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loaded && (!!page.failure || !page.tracks.length)
        error: !!page.failure
        icon: "album"
        title: Api.t(error ? "library_read_failed" : "no_tracks_found")
        detail: page.failure
        actionLabel: error ? Api.t("retry") : ""
        onAction: page.load()
    }
}
