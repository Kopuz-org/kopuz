import QtQuick
import QtMultimedia
import Kopuz

Rectangle {
    id: picture
    color: "black"
    radius: Theme.rounding.extraLarge
    clip: true

    property string key: ""

    function follow() {
        if (player.playbackState === MediaPlayer.StoppedState && player.mediaStatus === MediaPlayer.NoMedia)
            return
        const at = Math.max(0, Store.positionMs() - Store.latencyMs)
        if (Math.abs(player.position - at) > 350)
            player.position = at
        if (Store.playing && player.playbackState !== MediaPlayer.PlayingState)
            player.play()
        else if (!Store.playing && player.playbackState === MediaPlayer.PlayingState)
            player.pause()
    }

    MediaPlayer {
        id: player
        source: picture.key && Daemon.base ? Daemon.base + "/video?key=" + encodeURIComponent(picture.key) : ""
        playbackRate: Store.speed > 0 ? Store.speed : 1
        videoOutput: output
        audioOutput: null
        onMediaStatusChanged: {
            if (mediaStatus === MediaPlayer.LoadedMedia || mediaStatus === MediaPlayer.BufferedMedia)
                picture.follow()
        }
    }

    VideoOutput {
        id: output
        anchors.fill: parent
        fillMode: VideoOutput.PreserveAspectFit
    }

    Loading {
        anchors.centerIn: parent
        visible: player.mediaStatus === MediaPlayer.LoadingMedia || player.mediaStatus === MediaPlayer.StalledMedia
    }

    Timer {
        interval: 1000
        repeat: true
        running: picture.visible && Desktop.showing(picture.Window.window)
        onTriggered: picture.follow()
    }

    Connections {
        target: Store
        function onPlayingChanged() { picture.follow() }
        function onAnchorMsChanged() { picture.follow() }
    }
}
