import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    readonly property string barTitle: genre
    property string genre
    property var raw: []
    readonly property var tracks: listing.sortedRows(Store.offlineReads ? raw.filter(row => row.cached || row.offline) : raw)
    readonly property bool offline: Store.offlineReads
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
                Api.all("GetGenreTracks", { genre: fields.shift() }, result => result.items || [], rows => {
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
        rows: page.tracks
        selection: column.selection
        sort: ({})
        onSorted: (field, down) => listing.sort = { local: field, reverse: down }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: Math.max(summary.implicitHeight + 2 * summary.anchors.margins,
            Math.min(180, page.height - page.controls - page.topPadding - page.gap - actions.implicitHeight - Theme.spacing.extraLarge))
        radius: Theme.material ? Theme.corner(28) : Theme.rounding.extraLarge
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
                font.weight: Theme.material ? Font.Black : Font.Bold
                font.letterSpacing: Theme.material ? -0.5 : 0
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
        spacing: Theme.material ? 2 : 8
        TextButton {
            text: Api.t("play")
            icon: "play"
            kind: "filled"
            connected: Theme.material
            first: true
            disabled: page.tracks.length === 0
            onClicked: Store.playTracks(page.tracks, 0, false)
        }
        TextButton {
            text: Api.t("shuffle")
            icon: "shuffle"
            kind: "tonal"
            connected: Theme.material
            last: true
            disabled: page.tracks.length === 0
            onClicked: Store.playTracks(page.tracks, null, true)
        }
    }

    TableHeader {
        objectName: "genreHeader"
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
        title: Api.t(error ? "library_read_failed" : page.offline ? "library_empty_offline" : "no_tracks_found")
        detail: page.failure || (page.offline ? Api.t("library_empty_offline_detail") : "")
        actionLabel: error ? Api.t("retry") : page.offline ? Api.t("offline_mode_turn_off") : ""
        onAction: {
            if (error) page.load()
            else Api.call("SetOffline", { offline: false }, reply => Store.network = reply)
        }
    }
}
