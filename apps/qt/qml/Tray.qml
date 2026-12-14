import QtQuick
import Qt.labs.platform as Platform

Platform.SystemTrayIcon {
    id: tray

    property var window: null
    readonly property bool wanted: !!Store.config.minimizeToTray

    visible: wanted && available
    property string lastTrack: ""
    property Connections tracks: Connections {
        target: Store
        function onTrackChanged() {
            const track = Store.track
            if (track && tray.lastTrack && track.key !== tray.lastTrack) {
                const mode = UiPrefs.values.trackToast
                if (mode === "desktop" && tray.available && tray.supportsMessages)
                    tray.showMessage(track.title, track.artist)
                else if (mode !== "off")
                    Store.raise(track.title + " · " + track.artist)
            }
            tray.lastTrack = track ? track.key : ""
        }
    }
    property Loader lyrics: Loader {
        active: tray.visible && UiPrefs.values.trayLyrics && !!Store.track
        sourceComponent: LyricsView { trackingOnly: true }
    }
    readonly property string line: lyrics.item && lyrics.item.active >= 0 && lyrics.item.active < lyrics.item.lines.length ? lyrics.item.lines[lyrics.item.active].text : ""
    icon.source: "../assets/logo.png"
    tooltip: line || (Store.track ? Store.track.title + " · " + Store.track.artist : "Kopuz")

    function showWindow() {
        if (Nav.mini) {
            Nav.mini = false
            return
        }
        window.show()
        window.raise()
        window.requestActivate()
    }

    onActivated: reason => {
        if (reason === Platform.SystemTrayIcon.Trigger)
            window.visible ? window.hide() : showWindow()
        else if (reason === Platform.SystemTrayIcon.MiddleClick)
            Store.toggle()
    }

    menu: Platform.Menu {
        Platform.MenuItem {
            enabled: false
            visible: !!Store.track
            text: Store.track ? Store.track.title + " · " + Store.track.artist : ""
        }
        Platform.MenuSeparator { visible: !!Store.track }
        Platform.MenuItem {
            enabled: !!Store.track
            text: Store.playing ? Api.t("pause") : Api.t("play")
            onTriggered: Store.toggle()
        }
        Platform.MenuItem {
            enabled: !!Store.track
            text: qsTr("Next")
            onTriggered: Store.next()
        }
        Platform.MenuItem {
            enabled: !!Store.track
            text: qsTr("Previous")
            onTriggered: Store.previous()
        }
        Platform.MenuSeparator {}
        Platform.MenuItem {
            text: tray.window && tray.window.visible ? qsTr("Hide Kopuz") : qsTr("Show Kopuz")
            onTriggered: tray.window.visible ? tray.window.hide() : tray.showWindow()
        }
        Platform.MenuItem {
            text: Api.t("quit")
            onTriggered: Qt.quit()
        }
    }
}
