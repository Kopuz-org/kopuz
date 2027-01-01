pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

PagedList {
    id: page
    property int days: 30
    property var stats: null
    property int readId: 0
    property string problem: ""
    property bool reading: false
    readonly property bool expanded: Nav.statsExpanded ?? ((Window.window?.height || height) >= Theme.listeningRoom)
    readonly property int recent: Store.generation("TABLE_RECENTS")
    readonly property string barTitle: Api.t("listening_logs")
    readonly property bool ranked: !!stats?.plays
    readonly property var bars: buckets(stats?.days || [], days, Math.floor(Date.now() / 86400000))
    readonly property var filter: table.sort.local ? ({}) : table.sort
    onRecentChanged: load()
    onDaysChanged: load()
    Component.onCompleted: load()

    function load() {
        const mine = ++readId
        reading = true
        problem = ""
        Api.call("GetListeningStats", days > 0 ? { days } : {}, reply => {
            if (!page || mine !== page.readId) return
            page.stats = reply
            page.reading = false
        }, error => {
            if (!page || mine !== page.readId) return
            page.stats = null
            page.reading = false
            page.problem = error.message || Api.t("library_read_failed")
        })
    }

    function buckets(rows, span, today) {
        const start = span ? today - span + 1 : rows.reduce((first, row) => Math.min(first, row.day), today)
        const length = today - start + 1
        const step = Math.ceil(length / 60)
        const bins = Array.from({length:Math.ceil(length / step)}, (_, index) =>
            ({ day:start + index * step, last:Math.min(today, start + (index + 1) * step - 1), plays:0 }))
        for (const row of rows) {
            if (row.day >= start && row.day <= today)
                bins[Math.floor((row.day - start) / step)].plays += row.plays || 0
        }
        return bins
    }

    function elapsed(seconds) {
        return seconds < 3600 ? Api.t("listening_minutes", {count: Math.floor(seconds / 60)})
            : Api.t("listening_hours", {hours:(seconds / 3600).toLocaleString(Api.locale, "f", 1)})
    }

    inlineEmpty: true
    leftMargin: Theme.spacing.large
    rightMargin: leftMargin
    call: "GetTracks"
    request: ({ filter: page.filter })
    items: reply => reply.items || []
    stamp: Store.generation("TABLE_TRACKS") + recent
    table: TrackTable {
        facet: "stats"
        sort: Nav.librarySort.stats || { sort:"TRACK_SORT_PLAY_COUNT", reverse:false }
        available: page.width - page.leftMargin - page.rightMargin
        selection: page.selection
        rows: page.loadedRows
        initial: ["title", "artist", "album", "genre", "durationMs", "plays"]
        initialOrder: initial
    }
    delegate: TrackRow {
        id: song
        required property int index
        required property var modelData
        position: index
        track: modelData
        width: page.table.available
        table: page.table
        selection: page.selection
        onPlay: page.whole ? Store.playTracks(page.rows, index, false) : Store.play({ filter:page.filter }, index)
        onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData), song, x, y)
    }

    header: ColumnLayout {
        width: page.table.available
        // ListView keeps the first track in place when stats arrive above it.
        property real previousHeight: 0
        onHeightChanged: {
            if (!page.moving && page.contentY <= -previousHeight)
                Qt.callLater(page.positionViewAtBeginning)
            previousHeight = height
        }
        spacing: Theme.spacing.larger
        PageHeader {
            Layout.topMargin: Theme.spacing.large
            Layout.fillWidth: true
            title: page.barTitle
            IconButton {
                objectName: "foldStats"
                icon: "expand_more"
                kind: Theme.material ? "tonal" : "standard"
                rotation: page.expanded ? 180 : 0
                Behavior on rotation {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                tip: Api.t(page.expanded ? "listening_hide_stats" : "listening_show_stats")
                onClicked: {
                    Nav.statsExpanded = !page.expanded
                    Qt.callLater(page.positionViewAtBeginning)
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spacing.large
            Segmented {
                Layout.fillWidth: true
                Layout.maximumWidth: Theme.minimumPageWidth
                options: [
                    { value: 1, label: Api.t("listening_day") },
                    { value: 7, label: Api.t("listening_week") },
                    { value: 30, label: Api.t("listening_month") },
                    { value: 365, label: Api.t("listening_year") },
                    { value: 0, label: Api.t("listening_all_time") }
                ]
                value: page.days
                onChosen: value => page.days = value
            }
            Item { Layout.fillWidth: true; visible: !page.compactTotals }
            Rectangle {
                visible: !page.compactTotals && !page.reading && !!page.totals
                color: Theme.material ? Theme.secondaryContainer : "transparent"
                radius: Theme.material ? Theme.corner(height / 2) : 0
                implicitWidth: totalsLabel.implicitWidth + (Theme.material ? 24 : 0)
                implicitHeight: totalsLabel.implicitHeight + (Theme.material ? 12 : 0)
                AppText {
                    id: totalsLabel
                    anchors.centerIn: parent
                    text: page.totals
                    font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                    color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                }
            }
            Loading { visible: page.reading }
        }
        Rectangle {
            Layout.fillWidth: !Theme.material
            visible: page.compactTotals && !!page.totals && !page.reading
            color: Theme.material ? Theme.secondaryContainer : "transparent"
            radius: Theme.material ? Theme.corner(height / 2) : 0
            implicitWidth: compactTotalsLabel.implicitWidth + (Theme.material ? 24 : 0)
            implicitHeight: compactTotalsLabel.implicitHeight + (Theme.material ? 12 : 0)
            AppText {
                id: compactTotalsLabel
                anchors.left: Theme.material ? undefined : parent.left
                anchors.horizontalCenter: Theme.material ? parent.horizontalCenter : undefined
                anchors.verticalCenter: parent.verticalCenter
                text: page.totals
                color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
            }
        }
        RowLayout {
            visible: !!page.problem
            Layout.fillWidth: true
            AppText {
                Layout.fillWidth: true
                text: page.problem
                color: Theme.error
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                Accessible.role: Accessible.AlertMessage
            }
            TextButton {
                objectName: "retryStats"
                text: Api.t("update_retry")
                kind: "tonal"
                onClicked: page.load()
            }
        }
        AppText {
            Layout.fillWidth: true
            visible: page.expanded && !!page.stats && !page.ranked
            text: Api.t("listening_nothing_yet")
            color: Theme.m3onSurfaceVariant
            wrapMode: Text.Wrap
        }
        GridLayout {
            Layout.fillWidth: true
            visible: page.expanded && page.ranked
            columns: page.compactTotals ? 2 : 3
            rowSpacing: Theme.spacing.normal
            columnSpacing: Theme.spacing.normal
            opacity: page.reading ? 0.55 : 1
            Rectangle {
                id: chart
                objectName: "playChart"
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: Theme.minimumPageWidth
                Layout.minimumHeight: Theme.font.title * 6
                Layout.columnSpan: page.compactTotals ? 2 : 1
                visible: page.days !== 1 && page.bars.length > 1
                radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
                color: Theme.material ? Theme.surfaceContainer : Theme.surfaceContainerLow
                readonly property int peak: page.bars.reduce((max, bin) => Math.max(max, bin.plays), 1)
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: Theme.spacing.larger
                    spacing: Theme.spacing.normal
                    AppText {
                        text: Api.t("plays")
                        color: Theme.primaryText
                        font.weight: Theme.weighted(Theme.material ? Font.Bold : Font.DemiBold, Theme.font.normal)
                    }
                    Row {
                        id: columns
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Repeater {
                            model: page.bars
                            delegate: Item {
                                id: bar
                                required property var modelData
                                width: columns.width / Math.max(1, page.bars.length)
                                height: columns.height
                                function date(day) {
                                    const local = new Date(day * 86400000)
                                    return new Date(local.getUTCFullYear(), local.getUTCMonth(), local.getUTCDate()).toLocaleDateString(Api.locale, Locale.ShortFormat)
                                }
                                Accessible.role: Accessible.StaticText
                                Accessible.name: date(modelData.day) + (modelData.last === modelData.day ? "" : " – " + date(modelData.last))
                                    + "  ·  " + Api.t("home_plays", {count:modelData.plays})
                                Rectangle {
                                    anchors.bottom: parent.bottom
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    width: Math.min(Theme.spacing.extraLarge, parent.width * 0.65)
                                    height: Math.max(Theme.unit / 2, parent.height * bar.modelData.plays / chart.peak)
                                    radius: Math.min(width, height) / 2
                                    color: hover.hovered ? Theme.tertiary : bar.modelData.plays ? Theme.primaryIndicator : Theme.outline
                                    Behavior on height { NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.defaultSpatial } }
                                }
                                HoverHandler { id: hover }
                                Tooltip { shown: hover.hovered; text: bar.Accessible.name }
                            }
                        }
                    }
                }
            }
            Ranking { title: Api.t("listening_top_artists"); rows: page.stats?.artists || [] }
            Ranking { title: Api.t("listening_top_albums"); rows: page.stats?.albums || [] }
        }
        AppText {
            Layout.fillWidth: true
            visible: page.table.order === "plays" && page.table.descending
            text: Api.t("most_played_tracks")
            color: Theme.m3onSurfaceVariant
        }
        Item { Layout.preferredHeight: heading.height; visible: heading.visible }
        EmptyState {
            Layout.alignment: Qt.AlignHCenter
            visible: !page.count && !page.loading && (page.done || !!page.failure)
            title: page.failure || Api.t("no_tracks_found")
            error: !!page.failure
            onAction: page.reset()
        }
    }

    readonly property bool compactTotals: width < Theme.wideContent
    readonly property string totals: stats ? Api.t("home_plays", {count:stats.plays || 0}) + "  ·  " + elapsed(stats.seconds || 0) : ""
    headerInset: heading.visible && heading.y <= 0 ? heading.height : 0
    Rectangle {
        id: heading
        parent: page
        z: 1
        x: page.leftMargin
        y: Math.max(0, (page.headerItem?.y || 0) + (page.headerItem?.height || 0) - page.contentY - height)
        width: page.table.available
        height: page.table.end
        visible: page.count && !page.table.stacked
        color: page.scrollEdges.headerTone
        radius: Theme.material ? Theme.corner(12) : Theme.rounding.normal
        TableHeader {
            width: parent.width
            table: page.table
        }
    }

    component Ranking: Rectangle {
        id: ranking
        required property string title
        required property var rows
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.preferredWidth: Theme.minimumPageWidth * 0.6
        implicitHeight: list.implicitHeight + Theme.spacing.larger * 2
        radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
        color: Theme.material ? Theme.surfaceContainer : Theme.surfaceContainerLow
        ColumnLayout {
            id: list
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Theme.spacing.larger
            spacing: Theme.spacing.small
            AppText {
                Layout.fillWidth: true
                text: ranking.title
                color: Theme.primaryText
                font.weight: Theme.weighted(Theme.material ? Font.Bold : Font.DemiBold, Theme.font.normal)
                elide: Text.ElideRight
            }
            Repeater {
                model: ranking.rows.slice(0, 5)
                delegate: RowLayout {
                    id: entry
                    required property var modelData
                    required property int index
                    objectName: "rank." + modelData.name
                    Layout.fillWidth: true
                    spacing: Theme.spacing.small
                    Rectangle {
                        visible: Theme.material
                        Layout.preferredWidth: 22
                        Layout.preferredHeight: 22
                        radius: Theme.corner(12)
                        color: entry.index === 0 ? Theme.primaryContainer : Theme.surfaceContainerHigh
                        AppText {
                            anchors.centerIn: parent
                            text: String(entry.index + 1)
                            color: entry.index === 0 ? Theme.m3onPrimaryContainer : Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.small
                            font.weight: Theme.weighted(Font.Bold, Theme.font.small)
                            font.features: { "tnum": 1 }
                        }
                    }
                    AppText {
                        Layout.fillWidth: true
                        text: entry.modelData.name
                        color: Theme.m3onSurface
                        font.weight: Theme.weighted(Theme.material && entry.index === 0 ? Font.DemiBold : Font.Normal, Theme.font.normal)
                        elide: Text.ElideRight
                    }
                    Rectangle {
                        color: Theme.material ? (entry.index === 0 ? Theme.secondaryContainer : Theme.surfaceContainerHigh) : "transparent"
                        radius: Theme.material ? Theme.corner(height / 2) : 0
                        implicitWidth: playsLabel.implicitWidth + (Theme.material ? 14 : 0)
                        implicitHeight: playsLabel.implicitHeight + (Theme.material ? 4 : 0)
                        AppText {
                            id: playsLabel
                            anchors.centerIn: parent
                            text: entry.modelData.plays || 0
                            color: Theme.material && entry.index === 0 ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.material ? Theme.font.smaller : Theme.font.normal
                            font.weight: Theme.weighted(Theme.material ? Font.DemiBold : Font.Normal, Theme.material ? Theme.font.smaller : Theme.font.normal)
                            font.features: { "tnum": 1 }
                        }
                    }
                }
            }
        }
    }
}
