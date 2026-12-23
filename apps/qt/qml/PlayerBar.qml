pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Rectangle {
    id: bar
    readonly property Item coverSlot: info.coverSlot
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    color: Theme.chrome
    implicitHeight: UiPrefs.playerHeight(width)
    readonly property real factor: UiPrefs.barScale
    readonly property bool stacked: UiPrefs.stackedPlayer(width)
    readonly property bool inlineSeek: stacked || Theme.sectioned
    readonly property real buttonSize: Math.round((Theme.material ? Theme.spacing.large * 2 : Theme.spacing.larger * 2) * factor)
    readonly property real edge: Theme.spacing.larger * factor
    readonly property real gap: Theme.unit * factor
    readonly property real stride: buttonSize + gap
    readonly property real level: Theme.font.normal * 6.5 * factor
    readonly property bool wantsQueue: UiPrefs.values.queue || Nav.playerPaneOpen("queue")
    readonly property bool wantsLyrics: UiPrefs.values.lyrics || Nav.playerPaneOpen("lyrics")
    readonly property bool plugins: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length > 0
    readonly property bool quick: integration.list.length > 0
    readonly property int fixed: 2 + Number(output.visible) + Number(playOn.visible) + Number(plugins) + Number(quick) + Number(UiPrefs.values.volume)
    readonly property real sideRoom: stacked ? width - 2 * edge - infoMin : (width - centerWidth) / 2 - 2 * edge
    readonly property real infoMin: UiPrefs.coverSize + buttonSize + Theme.font.normal * 8 * factor
    readonly property real centerWidth: Theme.sectioned ? Math.max(transport.implicitWidth + edge + Theme.font.normal * 12, width * 0.42) : Math.max(transport.implicitWidth, Math.min(width * 0.32, Theme.font.normal * 36))
    readonly property real spare: sideRoom - fixed * stride
    readonly property bool showLyrics: wantsLyrics && spare >= (1 + Number(wantsQueue)) * stride + (UiPrefs.values.volume ? level + gap : 0)
    readonly property bool showLevel: UiPrefs.values.volume && spare >= Number(wantsQueue) * stride + level + gap
    readonly property bool showQueue: wantsQueue && spare >= stride
    readonly property bool showVisualizer: UiPrefs.values.visualizer !== "off"
        && UiPrefs.values.motion !== "off"
        && (UiPrefs.values.visualizerPlace === "bar" || UiPrefs.values.visualizerPlace === "both")

    function menu() {
        const entries = []
        if (wantsQueue && !showQueue)
            entries.push({ label: Api.t("up_next"), icon: "queue", checked: Nav.playerPaneOpen("queue"), action: () => Nav.togglePane("queue") })
        if (wantsLyrics && !showLyrics)
            entries.push({ label: Api.t("lyrics"), icon: "lyrics", checked: Nav.playerPaneOpen("lyrics"), action: () => Nav.togglePane("lyrics") })
        const track = Store.track
        if (track && Store.capabilities.dontRecommend)
            entries.push({ label: Api.t("dont_recommend"), icon: "remove", disabled: Store.isFavorite(track.key),
                action: () => Nav.dontRecommend(track) })
        if (track)
            entries.push({ label: Api.t("share"), icon: "link", action: () => Nav.copyLink(track) })
        entries.push(Nav.miniAction())
        return track ? entries.concat([{ divider: true }], Nav.trackMenu(track, { bar: true })) : entries
    }

    Rectangle {
        visible: !Theme.material
        width: parent.width
        height: 1
        color: Theme.outlineVariant
    }
    CoverGlow {}

    Loader {
        id: barVisualizer
        objectName: "barVisualizer"
        anchors.fill: parent
        anchors.leftMargin: bar.edge
        anchors.rightMargin: bar.edge
        anchors.topMargin: Theme.unit
        anchors.bottomMargin: Theme.unit
        active: bar.showVisualizer && bar.visible
        sourceComponent: Visualizer {
            anchors.fill: parent
            compact: true
            live: bar.visible
        }
    }

    PlayerInfo {
        id: info
        objectName: "playerInfo"
        x: Api.rtl ? bar.width - width - bar.edge : bar.edge
        y: utilities.y + (utilities.height - height) / 2
        width: Math.max(0, (bar.stacked ? bar.width - utilities.width - bar.edge : center.x) - 2 * bar.edge)
        height: implicitHeight
        factor: bar.factor
        buttonSize: bar.buttonSize
    }

    Item {
        id: center
        objectName: "playerCenter"
        x: bar.stacked ? bar.edge : Math.round((bar.width - width) / 2)
        y: bar.stacked ? Theme.unit : Math.round((bar.height - height) / 2)
        width: bar.stacked ? bar.width - bar.edge * 2 : bar.centerWidth
        height: bar.inlineSeek ? transport.height : transport.height + seek.height + bar.gap

        Transport {
            id: transport
            x: !bar.inlineSeek ? (center.width - width) / 2 : Api.rtl ? center.width - width : 0
            factor: bar.factor
        }
        SeekRow {
            id: seek
            factor: bar.factor
            x: bar.inlineSeek && !Api.rtl ? transport.width + bar.edge : 0
            y: bar.inlineSeek ? (center.height - height) / 2 : transport.height + bar.gap
            width: bar.inlineSeek ? center.width - transport.width - bar.edge : center.width
        }
    }

    RowLayout {
        id: utilities
        objectName: "playerUtilities"
        x: Api.rtl ? bar.edge : bar.width - width - bar.edge
        y: bar.stacked ? center.y + center.height : 0
        height: bar.height - y
        spacing: bar.gap
        IconButton {
            id: output
            objectName: "audioOutput"
            visible: Store.connected && !!picker.route
            icon: picker.outputs.icon(picker.route?.kind)
            iconColor: picker.wireless ? Theme.primaryText : Theme.m3onSurfaceVariant
            size: bar.buttonSize
            tip: Api.t("output_route_playing_on", { device: picker.route?.name || "" })
            onClicked: picker.visible && !picker.remote ? picker.close() : picker.show(output, false)
        }
        IconButton {
            id: playOn
            objectName: "playOn"
            visible: picker.canPlayOn
            icon: "cast"
            iconColor: Store.externalDevice ? Theme.primaryText : Theme.m3onSurfaceVariant
            size: bar.buttonSize
            tip: Api.t("external_play_on")
            onClicked: picker.visible && picker.remote ? picker.close() : picker.show(playOn, true)
        }
        IconButton {
            visible: bar.plugins
            icon: "extension"
            size: bar.buttonSize
            toggle: true
            checked: Nav.playerPaneOpen("panels")
            tip: Api.t("plugins")
            onClicked: Nav.togglePane("panels")
        }
        IconButton {
            id: quickButton
            objectName: "quickButton"
            visible: bar.quick
            icon: "tune"
            size: bar.buttonSize
            toggle: true
            checked: popover.visible
            tip: Api.t("integration_controls")
            onClicked: popover.visible ? popover.close() : popover.open()
        }
        IconButton {
            visible: bar.showLyrics
            connected: Theme.material && bar.showQueue
            first: true
            icon: "lyrics"
            size: bar.buttonSize
            toggle: true
            checked: Nav.playerPaneOpen("lyrics")
            tip: Commands.tip("view.lyrics", Api.t("lyrics"))
            onClicked: Nav.togglePane("lyrics")
        }
        IconButton {
            visible: bar.showQueue
            connected: Theme.material && bar.showLyrics
            last: true
            icon: "queue"
            size: bar.buttonSize
            toggle: true
            checked: Nav.playerPaneOpen("queue")
            tip: Commands.tip("view.queue", Api.t("up_next"))
            onClicked: Nav.togglePane("queue")
        }
        VolumeControl {
            visible: UiPrefs.values.volume
            buttonSize: bar.buttonSize
            sliderWidth: bar.level
            folded: !bar.showLevel
        }
        IconButton {
            id: extras
            icon: "more_horiz"
            size: bar.buttonSize
            tip: Api.t("playback_extras")
            onClicked: Nav.menu(bar.menu(), extras, 0, 0)
        }
        IconButton {
            icon: "open_full"
            size: bar.buttonSize
            tip: Commands.tip("view.fullscreen", Api.t("now_playing"))
            onClicked: Nav.nowPlaying = !Nav.nowPlaying
        }
    }
    readonly property bool docked: !!Nav.pane
    onDockedChanged: if (docked) {
        picker.close()
        popover.close()
    }
    OutputPicker {
        id: picker
        objectName: "outputPicker"
        onAboutToShow: popover.close()
    }
    Controls.Popup {
        id: popover
        objectName: "quickControls"
        parent: quickButton
        closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
        x: Api.rtl ? 0 : quickButton.width - width
        y: Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP" ? quickButton.height + bar.edge : -height - bar.edge
        focus: true
        scale: Desktop.uiScale
        transformOrigin: Controls.Popup.TopLeft
        width: Math.min(bar.width - bar.edge * 2, Theme.font.normal * 34)
        height: Math.min((Controls.Overlay.overlay?.height / Desktop.uiScale || bar.height * 5) * 0.6, integration.implicitHeight + padding * 2)
        margins: bar.edge
        padding: Theme.spacing.larger
        onAboutToShow: {
            Nav.pane = ""
            picker.close()
            Nav.openPopups++
        }
        onClosed: Nav.openPopups = Math.max(0, Nav.openPopups - 1)
        Component.onDestruction: if (visible) Nav.openPopups = Math.max(0, Nav.openPopups - 1)
        background: Rectangle { radius: Theme.rounding.large; color: Theme.surfaceContainerHigh }
        contentItem: ScrollPage {
            LayoutMirroring.enabled: Api.rtl
            LayoutMirroring.childrenInherit: true
            scrollEdges.surface: Theme.surfaceContainerHigh
            topPadding: 0
            IntegrationPanels {
                id: integration
                objectName: "quickPanel"
                quick: true
                onListChanged: if (!list.length) popover.close()
            }
        }
    }
}
