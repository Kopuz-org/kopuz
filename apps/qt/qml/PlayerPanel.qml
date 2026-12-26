pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Item {
    id: panel
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    required property string kind
    property bool sheet: false
    property real cornerRadius: 0
    property bool onLeft: false
    property bool stacked: false
    property real lyricSize: Theme.font.title
    readonly property string pluginPref: sheet ? "sheetPlugin" : "dockPlugin"
    readonly property var current: kind === "lyrics" ? words.item : kind === "panels" ? plugins.item : queue.item
    signal chosen(string tab)
    signal fold()
    Binding {
        target: panel.current?.scrollEdges ?? null
        property: "endRadius"
        value: panel.cornerRadius
        when: !!panel.current?.scrollEdges
    }
    readonly property var pluginTabs: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").map(panel => ({
        label: panel.title, value: JSON.stringify([panel.plugin, panel.id])
    }))
    readonly property string pluginTab: pluginTabs.find(tab => tab.value === UiPrefs.values[pluginPref])?.value || pluginTabs[0]?.value || ""

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.spacing.small
        ScrollHeader {
            edges: panel.kind === "queue" ? null : panel.current?.scrollEdges ?? null
            Layout.fillWidth: true
            Layout.margins: Theme.spacing.small
            spacing: Theme.spacing.smaller
            objectName: "dockTabs"
            id: tabs
            readonly property var options: [{ value: "queue", label: Api.t("up_next") }, { value: "lyrics", label: Api.t("lyrics") }]
                .concat(panel.pluginTabs)
            readonly property string value: panel.kind === "panels" ? panel.pluginTab : panel.kind
            function chosen(value) {
                if (value === tabs.value)
                    return
                if (value === "queue" || value === "lyrics")
                    panel.chosen(value)
                else {
                    UiPrefs.set(panel.pluginPref, value)
                    panel.chosen("panels")
                }
            }
            IconButton {
                objectName: "foldPanel"
                visible: panel.sheet
                kind: Theme.material ? "tonal" : "standard"
                icon: panel.stacked ? "expand_more" : panel.onLeft ? "chevron_left" : "chevron_right"
                tip: Api.t("hide_side_panel")
                LayoutMirroring.enabled: false
                LayoutMirroring.childrenInherit: true

                Layout.preferredWidth: implicitWidth
                onClicked: panel.fold()
            }
            Segmented {
                objectName: "dockSegments"
                visible: Theme.material
                enabled: !panel.sheet || !UiPrefs.locked("sheetTab")
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                options: tabs.options
                value: tabs.value
                onChosen: value => tabs.chosen(value)
            }
            Flow {
                visible: !Theme.material
                enabled: !panel.sheet || !UiPrefs.locked("sheetTab")
                Layout.fillWidth: true
                spacing: Theme.unit
                Repeater {
                    model: Theme.material ? [] : tabs.options
                    delegate: Chip {
                        required property var modelData
                        objectName: "dockChip." + modelData.value
                        width: Math.min(implicitWidth, parent.width)
                        text: modelData.label
                        selected: modelData.value === tabs.value
                        onClicked: tabs.chosen(modelData.value)
                    }
                }
            }
        }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Page { id: queue; tab: "queue"; sourceComponent: queuePage }
            Page { id: words; tab: "lyrics"; sourceComponent: lyricsPage }
            Page { id: plugins; tab: "panels"; sourceComponent: pluginsPage }
        }
    }

    component Page: Loader {
        required property string tab
        property bool keepWarm: tab !== "panels"
        property bool loadedOnce: false
        anchors.fill: parent
        enabled: panel.kind === tab
        opacity: enabled ? 1 : 0
        visible: panel.visible && (enabled || opacity > 0)
        onVisibleChanged: if (visible && enabled) loadedOnce = true
        onEnabledChanged: if (visible && enabled) loadedOnce = true
        active: visible || (keepWarm && loadedOnce)
        Behavior on opacity { NumberAnimation { duration: Theme.anim.effects } }
    }

    Component {
        id: queuePage
        QueuePane {}
    }
    Component {
        id: lyricsPage
        LyricsView {
            fontSize: panel.lyricSize
        }
    }
    Component {
        id: pluginsPage
        ScrollPage {
            topPadding: Theme.spacing.large
            EmptyState {
                Layout.alignment: Qt.AlignHCenter
                visible: !panels.loading && !panels.rendered.length
                title: Api.t("catalog_page_empty")
                icon: "extension"
            }
            PluginPanels {
                id: panels
                selected: panel.pluginTab
                Layout.leftMargin: Theme.spacing.normal
                Layout.rightMargin: Theme.spacing.normal
                place: "PANEL_PLACE_NOW_PLAYING"
                target: Store.track ? { trackKey: Store.track.key } : ({})
            }
        }
    }
}
