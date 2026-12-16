pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

PaneSlot {
    id: side
    required property string kind
    Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Escape
    Keys.onEscapePressed: if (side.open) Nav.togglePane(side.kind)
    required property real available
    required property real otherWidth
    readonly property var pluginTabs: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").map(panel => ({
        label: panel.title, value: JSON.stringify([panel.plugin, panel.id])
    }))
    readonly property string pluginTab: pluginTabs.find(tab => tab.value === UiPrefs.values.dockPlugin)?.value || pluginTabs[0]?.value || ""
    readonly property bool lyrics: kind === "lyrics"
    property bool onLeft: UiPrefs.values.queueSide === "left"
    readonly property string preference: lyrics ? "lyricsWidth" : "queueWidth"
    property bool standalone: false
    readonly property real gutter: standalone ? 0 : Theme.paneGap
    readonly property real reserve: Nav.paired && Nav.canPair ? (lyrics ? 300 + gutter : otherWidth) + Theme.minimumPageWidth : Theme.minimumPageWidth
    readonly property real limit: Math.max(300, Math.min(lyrics ? 800 : 600, available - reserve - gutter))
    readonly property real desired: drag.pressed ? drag.preview : UiPrefs.values[preference]
    readonly property real paneWidth: standalone ? available : Math.min(limit, desired)
    open: Nav.paneOpen(kind)
    resizing: drag.pressed || standalone
    span: paneWidth + gutter
    Layout.fillWidth: standalone
    Layout.preferredWidth: standalone ? 0 : extent

    PaneSurface {
        width: side.paneWidth
        anchors.left: side.onLeft ? parent.left : undefined
        anchors.right: side.onLeft ? undefined : parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        objectName: "dockSurface." + side.kind
        ColumnLayout {
            anchors.fill: parent
            spacing: Theme.spacing.small
            ScrollHeader {
                edges: side.kind === "queue" ? null : content.item?.scrollEdges ?? null
                Layout.fillWidth: true
                Layout.margins: Theme.spacing.small
                spacing: Theme.spacing.smaller
                objectName: "dockTabs"
                id: tabs
                readonly property var options: [{ value: "queue", label: Api.t("up_next") }, { value: "lyrics", label: Api.t("lyrics") }]
                    .concat(side.pluginTabs)
                readonly property string value: side.kind === "panels" ? side.pluginTab : side.kind
                function chosen(value) {
                    if (value === tabs.value)
                        return
                    if (value === "queue" || value === "lyrics")
                        Nav.openDock(value)
                    else {
                        UiPrefs.set("dockPlugin", value)
                        Nav.openDock("panels")
                    }
                }
                Segmented {
                    objectName: "dockSegments"
                    visible: Theme.material
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    options: tabs.options
                    value: tabs.value
                    onChosen: value => tabs.chosen(value)
                }
                Flow {
                    visible: !Theme.material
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
            Loader {
                id: content
                Layout.fillWidth: true
                Layout.fillHeight: true
                active: side.visible
                sourceComponent: side.lyrics ? lyricsPage : side.kind === "panels" ? pluginsPage : queuePage
            }
        }
    }

    MouseArea {
        id: drag
        objectName: "resize." + side.kind
        anchors.left: side.onLeft ? undefined : parent.left
        anchors.right: side.onLeft ? parent.right : undefined
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: side.gutter
        hoverEnabled: true
        cursorShape: Qt.SplitHCursor
        property real start
        property real preview
        onPressed: mouse => {
            preview = side.width - width
            start = preview - mapToItem(side.parent, mouse.x, 0).x * (side.onLeft ? 1 : -1)
        }
        onPositionChanged: mouse => {
            if (pressed)
                preview = Math.max(300, Math.min(side.limit, start + mapToItem(side.parent, mouse.x, 0).x * (side.onLeft ? 1 : -1)))
        }
        onReleased: UiPrefs.set(side.preference, Math.round(preview))
        onDoubleClicked: UiPrefs.set(side.preference, UiPrefs.defaults[side.preference])

        Rectangle {
            visible: !side.standalone && (drag.containsMouse || drag.pressed)
            anchors.centerIn: parent
            width: drag.containsMouse || drag.pressed ? 6 : 4
            height: drag.pressed ? 64 : drag.containsMouse ? 48 : 36
            radius: width / 2
            color: drag.containsMouse || drag.pressed ? Theme.primary : Theme.outlineVariant
            Behavior on height { NumberAnimation { duration: Theme.anim.small } }
        }
    }

    Component {
        id: queuePage
        QueuePane { heading: false }
    }
    Component {
        id: lyricsPage
        LyricsView {
            fontSize: Theme.font.title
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
                selected: side.pluginTab
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                place: "PANEL_PLACE_NOW_PLAYING"
                target: Store.track ? { trackKey: Store.track.key } : ({})
            }
        }
    }
}
