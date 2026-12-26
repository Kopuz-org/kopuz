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
    readonly property bool floatingDock: Theme.material
    readonly property real dockSide: floatingDock ? Theme.paneGap : 0
    readonly property real dockTop: floatingDock && Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP" ? Math.round(Theme.spacing.small * factor) : 0
    readonly property real dockBottom: floatingDock && Store.config.playerBarPosition !== "PLAYER_BAR_POSITION_TOP" ? Math.round(Theme.spacing.small * factor) : 0
    readonly property real dockHeight: Math.max(0, height - dockTop - dockBottom)
    readonly property bool inlineSeek: stacked || Theme.sectioned
    readonly property real buttonSize: Math.round((Theme.material ? Theme.spacing.large * 2 : Theme.spacing.larger * 2) * factor)
    readonly property real edge: floatingDock ? dockSide + Math.round(Theme.spacing.normal * factor) : Theme.spacing.larger * factor
    readonly property real gap: Theme.unit * factor
    readonly property real centerGap: floatingDock ? Math.round(gap * 0.5) : gap
    readonly property real stride: buttonSize + gap
    readonly property real level: Theme.font.normal * 6.5 * factor
    readonly property bool occluded: Nav.nowPlaying && !Store.config.fullscreenUsePlayerBar
    readonly property bool wantsOutput: Store.connected && !!picker.route
    readonly property bool wantsPlayOn: picker.canPlayOn
    readonly property bool wantsQueue: UiPrefs.values.queue || Nav.playerPaneOpen("queue")
    readonly property bool wantsLyrics: UiPrefs.values.lyrics || Nav.playerPaneOpen("lyrics")
    readonly property bool plugins: Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length > 0
    readonly property bool quick: integration.list.length > 0
    readonly property int fixed: 2 + Number(UiPrefs.values.volume)
    readonly property real sideRoom: stacked ? width - 2 * edge - infoMin : (width - centerWidth) / 2 - 2 * edge
    readonly property real infoMin: UiPrefs.coverSize + buttonSize + Theme.font.normal * 8 * factor
    readonly property real centerWidth: Theme.sectioned ? Math.max(transport.implicitWidth + edge + Theme.font.normal * 12, width * 0.42) : Math.max(transport.implicitWidth, Math.min(width * 0.36, Theme.font.normal * 36))
    readonly property real budget0: sideRoom - Math.max(0, fixed * stride - gap)
    readonly property bool showOutput: wantsOutput && budget0 >= stride
    readonly property real budget1: budget0 - (showOutput ? stride : 0)
    readonly property bool showQueue: wantsQueue && budget1 >= stride
    readonly property real budget2: budget1 - (showQueue ? stride : 0)
    readonly property bool showPlayOn: wantsPlayOn && budget2 >= stride
    readonly property real budget3: budget2 - (showPlayOn ? stride : 0)
    readonly property bool showQuick: quick && budget3 >= stride
    readonly property real budget4: budget3 - (showQuick ? stride : 0)
    readonly property bool showPlugins: plugins && budget4 >= stride
    readonly property real budget5: budget4 - (showPlugins ? stride : 0)
    readonly property bool showLevel: UiPrefs.values.volume && budget5 >= level + gap
    readonly property real budget6: budget5 - (showLevel ? level + gap : 0)
    readonly property bool showLyrics: wantsLyrics && budget6 >= stride
    readonly property bool showVisualizer: UiPrefs.values.visualizer !== "off"
        && UiPrefs.values.motion !== "off"
        && (UiPrefs.values.visualizerPlace === "bar" || UiPrefs.values.visualizerPlace === "both")

    function menu() {
        const entries = []
        if (wantsQueue && !showQueue)
            entries.push({ label: Api.t("up_next"), icon: "queue", checked: Nav.playerPaneOpen("queue"), action: () => Nav.togglePane("queue") })
        if (wantsLyrics && !showLyrics)
            entries.push({ label: Api.t("lyrics"), icon: "lyrics", checked: Nav.playerPaneOpen("lyrics"), action: () => Nav.togglePane("lyrics") })
        if (wantsOutput && !showOutput)
            entries.push({ label: Api.t("output_route_playing_on", { device: picker.route?.name || "" }), icon: picker.outputs.icon(picker.route?.kind), action: () => picker.show(extras, false) })
        if (wantsPlayOn && !showPlayOn)
            entries.push({ label: Api.t("external_play_on"), icon: "cast", action: () => picker.show(extras, true) })
        if (plugins && !showPlugins)
            entries.push({ label: Api.t("plugins"), icon: "extension", checked: Nav.playerPaneOpen("panels"), action: () => Nav.togglePane("panels") })
        if (quick && !showQuick)
            entries.push({ label: Api.t("integration_controls"), icon: "tune", checked: popover.visible, action: () => popover.visible ? popover.close() : popover.open() })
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
    Rectangle {
        id: dockCard
        visible: bar.floatingDock
        x: bar.dockSide
        y: bar.dockTop
        width: Math.max(0, bar.width - bar.dockSide * 2)
        height: bar.dockHeight
        radius: Theme.paneRadius
        color: Theme.surfaceContainerHigh
        clip: true
        CoverGlow { visible: bar.floatingDock && Theme.wash.a > 0 }
    }
    CoverGlow { visible: !bar.floatingDock && Theme.wash.a > 0 }

    Loader {
        id: barVisualizer
        objectName: "barVisualizer"
        anchors.fill: parent
        anchors.leftMargin: bar.edge
        anchors.rightMargin: bar.edge
        anchors.topMargin: bar.dockTop + Theme.unit
        anchors.bottomMargin: bar.dockBottom + Theme.unit
        active: bar.showVisualizer && bar.visible && (!Nav.nowPlaying || !!Store.config.fullscreenUsePlayerBar)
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
        y: bar.stacked ? bar.dockTop + Math.round(Theme.unit * bar.factor) : Math.round(bar.dockTop + (bar.dockHeight - height) / 2)
        width: bar.stacked ? bar.width - bar.edge * 2 : bar.centerWidth
        height: bar.inlineSeek ? transport.height : transport.height + seek.height + bar.centerGap

        Transport {
            id: transport
            x: !bar.inlineSeek ? (center.width - width) / 2 : Api.rtl ? center.width - width : 0
            factor: bar.factor
        }
        SeekRow {
            id: seek
            active: !bar.occluded
            factor: bar.factor
            x: bar.inlineSeek && !Api.rtl ? transport.width + bar.edge : 0
            y: bar.inlineSeek ? (center.height - height) / 2 : transport.height + bar.centerGap
            width: bar.inlineSeek ? center.width - transport.width - bar.edge : center.width
        }
    }

    RowLayout {
        id: utilities
        objectName: "playerUtilities"
        x: Api.rtl ? bar.edge : bar.width - width - bar.edge
        y: bar.stacked ? center.y + center.height : bar.dockTop
        height: Math.max(0, bar.dockTop + bar.dockHeight - y)
        spacing: bar.gap
        IconButton {
            id: output
            objectName: "audioOutput"
            visible: bar.showOutput
            icon: picker.outputs.icon(picker.route?.kind)
            iconColor: picker.wireless ? Theme.primaryText : Theme.m3onSurfaceVariant
            size: bar.buttonSize
            tip: Api.t("output_route_playing_on", { device: picker.route?.name || "" })
            onClicked: picker.visible && !picker.remote ? picker.close() : picker.show(output, false)
        }
        IconButton {
            id: playOn
            objectName: "playOn"
            visible: bar.showPlayOn
            icon: "cast"
            iconColor: Store.externalDevice ? Theme.primaryText : Theme.m3onSurfaceVariant
            size: bar.buttonSize
            tip: Api.t("external_play_on")
            onClicked: picker.visible && picker.remote ? picker.close() : picker.show(playOn, true)
        }
        IconButton {
            visible: bar.showPlugins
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
            visible: bar.showQuick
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
        parent: quickButton.visible ? quickButton : extras
        closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
        x: Api.rtl ? 0 : (popover.parent ? popover.parent.width : 0) - width
        y: Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP" ? (popover.parent ? popover.parent.height : 0) + bar.edge : -height - bar.edge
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
        }
        readonly property PopupCount counter: PopupCount { shown: popover.visible }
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
