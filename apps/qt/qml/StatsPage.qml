import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    property int days: 30
    property var stats: null

    readonly property int stamp: Store.generation("TABLE_RECENTS")
    onStampChanged: load()
    onDaysChanged: load()
    Component.onCompleted: load()

    function load() {
        const asked = days
        Api.call("GetListeningStats", asked > 0 ? { days: asked } : {}, reply => {
            if (asked === page.days)
                page.stats = reply
        })
    }

    PageHeader {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        title: qsTr("Listening")
        Segmented {
            Layout.preferredWidth: 480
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
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!page.stats && page.stats.plays > 0
        spacing: 12
        Figure { icon: "play"; label: Api.t("plays"); value: page.stats ? String(page.stats.plays) : "" }
        Figure { icon: "timer"; label: qsTr("Listening time"); value: page.stats ? Api.duration(page.stats.seconds || 0) : "" }
        Figure { icon: "person"; label: Api.t("artists"); value: page.stats ? String((page.stats.artists || []).length) : "" }
    }

    Rectangle {
        id: chart
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: 220
        radius: Theme.rounding.large
        color: Theme.surfaceContainerLow
        visible: !!page.stats && (page.stats.days || []).length > 1
        readonly property var bars: page.stats ? page.stats.days || [] : []
        readonly property int peak: Math.max(1, ...bars.map(day => day.plays || 0))
        property int hovered: -1

        AppText {
            x: 20
            y: 16
            text: qsTr("Plays per day")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.smaller
            font.weight: Font.DemiBold
        }
        AppText {
            anchors.right: parent.right
            anchors.rightMargin: 20
            y: 16
            visible: chart.hovered >= 0
            text: chart.hovered >= 0 && chart.hovered < chart.bars.length
                ? new Date(chart.bars[chart.hovered].day * 86400000).toLocaleDateString(Qt.locale(), Locale.ShortFormat) + "  ·  " + Api.plural(qsTr("%1 play"), qsTr("%1 plays"), chart.bars[chart.hovered].plays || 0)
                : ""
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.smaller
        }
        Row {
            id: columns
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 20
            anchors.topMargin: 48
            height: parent.height - 68
            readonly property real slot: width / Math.max(1, chart.bars.length)
            Repeater {
                model: chart.bars
                delegate: Item {
                    id: bar
                    required property var modelData
                    required property int index
                    width: columns.slot
                    height: columns.height
                    Rectangle {
                        anchors.bottom: parent.bottom
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: Math.max(2, Math.min(28, columns.slot * 0.62))
                        height: (bar.modelData.plays || 0) > 0 ? Math.max(4, parent.height * bar.modelData.plays / chart.peak) : 0
                        radius: Math.min(width / 2, 6)
                        color: chart.hovered === bar.index ? Theme.tertiary : Theme.primary
                        Behavior on height { NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.defaultSpatial } }
                    }
                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        onContainsMouseChanged: chart.hovered = containsMouse ? bar.index : (chart.hovered === bar.index ? -1 : chart.hovered)
                    }
                }
            }
        }
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!page.stats && page.stats.plays > 0
        spacing: 12
        Ranking { title: Api.t("listening_top_tracks"); rows: page.stats ? (page.stats.tracks || []).slice(0, 10).map(row => ({ name: row.title, detail: row.artist, plays: row.plays })) : [] }
        Ranking { title: Api.t("listening_top_artists"); rows: page.stats ? (page.stats.artists || []).slice(0, 10) : [] }
        Ranking { title: Api.t("listening_top_albums"); rows: page.stats ? (page.stats.albums || []).slice(0, 10) : [] }
    }

    ColumnLayout {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 60
        visible: !!page.stats && !(page.stats.plays > 0)
        spacing: 8
        Icon { Layout.alignment: Qt.AlignHCenter; name: "stats"; size: 48; color: Theme.m3onSurfaceVariant }
        AppText {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("Nothing played yet")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.DemiBold
        }
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.stats
    }

    component Figure: Rectangle {
        id: figure
        property string icon
        property string label
        property string value
        Layout.fillWidth: true
        implicitHeight: 104
        radius: Theme.rounding.large
        color: Theme.surfaceContainerLow
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 20
            spacing: 6
            RowLayout {
                spacing: 8
                Icon { name: figure.icon; size: 18; color: Theme.primary }
                AppText { text: figure.label; color: Theme.m3onSurfaceVariant; font.pixelSize: Theme.font.normal }
            }
            AppText {
                Layout.fillWidth: true
                text: figure.value
                color: Theme.m3onSurface
                font.pixelSize: 30
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
        }
    }

    component Ranking: Rectangle {
        id: ranking
        property string title
        property var rows: []
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignTop
        Layout.preferredWidth: 1
        implicitHeight: list.implicitHeight + 32
        radius: Theme.rounding.large
        color: Theme.surfaceContainerLow
        ColumnLayout {
            id: list
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 16
            spacing: 10
            AppText {
                text: ranking.title
                color: Theme.primaryText
                font.pixelSize: Theme.font.normal
                font.weight: Font.DemiBold
            }
            Repeater {
                model: ranking.rows
                delegate: RowLayout {
                    id: entry
                    required property var modelData
                    required property int index
                    Layout.fillWidth: true
                    spacing: 10
                    AppText {
                        Layout.preferredWidth: 22
                        horizontalAlignment: Text.AlignRight
                        text: entry.index + 1
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                        font.weight: Font.DemiBold
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        AppText {
                            Layout.fillWidth: true
                            text: entry.modelData.name
                            color: Theme.m3onSurface
                            font.pixelSize: Theme.font.normal
                            elide: Text.ElideRight
                        }
                        AppText {
                            Layout.fillWidth: true
                            visible: !!entry.modelData.detail
                            text: entry.modelData.detail || ""
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            elide: Text.ElideRight
                        }
                    }
                    AppText {
                        text: entry.modelData.plays
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                    }
                }
            }
        }
    }
}
