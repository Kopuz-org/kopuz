pragma ComponentBehavior: Bound
import QtQuick
import Qt.labs.platform as Platform
import Kopuz

QtObject {
    id: tray
    required property var window
    readonly property bool wanted: !!Store.config.minimizeToTray
    property bool useNative: Qt.platform.os === "linux" || Qt.platform.pluginName === "cocoa"
    property bool nativeReady: false
    readonly property bool installed: wanted && (useNative ? nativeReady : !!fallback?.visible)
    readonly property string track: Store.track ? [Store.track.title, Store.track.artist].filter(Boolean).join(" · ") : ""
    readonly property string line: lyrics.item?.lines[lyrics.item.active]?.text || ""
    readonly property string description: [line, track].filter(Boolean).join("\n") || Application.displayName
    readonly property var entries: {
        const ready = !!Store.track
        const separator = { action: "separator", label: "", enabled: false }
        return (ready ? [{ action: "track", label: track, enabled: false }, separator] : []).concat([
            { action: "play", label: Api.t(Store.playing ? "pause" : "play"), enabled: ready },
            { action: "next", label: Api.t("next_track"), enabled: ready },
            { action: "previous", label: Api.t("previous_track"), enabled: ready },
            separator,
            { action: "shuffle", label: Api.t("shuffle"), enabled: true, checked: Store.shuffle },
            { action: "repeat", label: Store.repeatLabel, enabled: true },
            separator,
            { action: "window", label: Api.t("tray_show_hide"), enabled: true },
            { action: "quit", label: Api.t("tray_quit"), enabled: true }
        ])
    }
    readonly property string snapshot: wanted && useNative ? JSON.stringify({ title: line, tooltip: description, entries }) : ""
    onSnapshotChanged: Qt.callLater(update)
    Component.onCompleted: Qt.callLater(update)
    Component.onDestruction: if (nativeReady) Daemon.updateTray("")

    function update() {
        if (snapshot || nativeReady) {
            nativeReady = Daemon.updateTray(snapshot)
            if (wanted && !nativeReady) retry.restart()
        }
    }
    property Timer retry: Timer {
        interval: 10000
        onTriggered: tray.update()
    }
    property Connections nativeEvents: Connections {
        target: Daemon
        function onTrayAction(action) { tray.trigger(action) }
    }
    function trigger(action) {
        switch (action) {
        case "ready":
            if (wanted) {
                nativeReady = true
                retry.stop()
            }
            break
        case "lost":
            nativeReady = false
            if (wanted) retry.restart()
            break
        case "window":
            if (window.visible && window.visibility !== Window.Minimized && !Nav.mini) window.hide()
            else showWindow()
            break
        case "play": if (Store.track) Store.toggle(); break
        case "next": if (Store.track) Store.next(); break
        case "previous": if (Store.track) Store.previous(); break
        case "shuffle": Store.toggleShuffle(); break
        case "repeat": Store.cycleLoop(); break
        case "louder": Store.setVolume(Store.volume + 0.05); break
        case "quieter": Store.setVolume(Store.volume - 0.05); break
        case "quit": Qt.quit(); break
        }
    }
    function showWindow() {
        if (Nav.mini) {
            Nav.mini = false
            return
        }
        if (window.visibility === Window.Minimized) window.showNormal()
        else window.show()
        window.raise()
        window.requestActivate()
    }

    property string lastTrack: ""
    property Connections tracks: Connections {
        target: Store
        function onTrackChanged() {
            const track = Store.track
            if (track && track.key !== tray.lastTrack) {
                const mode = UiPrefs.values.trackToast
                if (mode === "desktop")
                    Daemon.notifyTrack(track.title || "", track.artist || "")
                else if (mode === "app")
                    Store.toastRequested({ text: [track.title, track.artist].filter(Boolean).join(" · "), kind: "track" })
            }
            tray.lastTrack = track?.key || ""
        }
    }
    property Loader lyrics: Loader {
        active: tray.installed && UiPrefs.values.trayLyrics && !!Store.track
        sourceComponent: LyricsView { trackingOnly: true }
    }
    readonly property var fallback: platform.item
    property Loader platform: Loader {
        active: tray.wanted && !tray.useNative
        sourceComponent: Platform.SystemTrayIcon {
            visible: tray.wanted && !tray.useNative && available
            icon.source: "../assets/logo.png"
            tooltip: tray.description
            onActivated: reason => {
                if (reason === Platform.SystemTrayIcon.Trigger) tray.trigger("window")
                else if (reason === Platform.SystemTrayIcon.MiddleClick) tray.trigger("play")
            }
            menu: Platform.Menu {
                id: menu
                Instantiator {
                    model: tray.entries
                    delegate: Platform.MenuItem {
                        required property var modelData
                        text: modelData.label
                        enabled: modelData.enabled
                        separator: modelData.action === "separator"
                        checkable: modelData.checked !== undefined
                        checked: !!modelData.checked
                        onTriggered: tray.trigger(modelData.action)
                    }
                    onObjectAdded: (index, item) => menu.insertItem(index, item)
                    onObjectRemoved: (index, item) => menu.removeItem(item)
                }
            }
        }
    }
}
