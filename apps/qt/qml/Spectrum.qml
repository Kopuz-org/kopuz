pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: spectrum
    property int watchers: 0
    property var bands: []
    property var waveform: []
    property bool active: false
    property int frame: 0

    readonly property int bandCount: 32
    readonly property bool enabled: UiPrefs.values.visualizer !== "off" && UiPrefs.values.motion !== "off"
    readonly property bool wanted: watchers > 0 && Store.connected && enabled
    readonly property int fps: Theme.reducedMotion ? 24 : 45
    property bool subscribed: false
    property int subscribedFps: 0

    function acquire() {
        watchers += 1
    }

    function release() {
        watchers = Math.max(0, watchers - 1)
    }

    function sync() {
        if (wanted) {
            if (!subscribed || subscribedFps !== fps) {
                subscribed = true
                subscribedFps = fps
                Daemon.watchSpectrum(true, bandCount, fps)
            }
        } else if (subscribed) {
            subscribed = false
            subscribedFps = 0
            Daemon.watchSpectrum(false, bandCount, fps)
            bands = []
            waveform = []
            active = false
            frame += 1
        }
    }

    onWantedChanged: sync()
    onFpsChanged: if (wanted) sync()

    property Connections daemonLink: Connections {
        target: Daemon
        function onSpectrumFrame(nextBands, nextWaveform, nextActive) {
            if (!spectrum.wanted)
                return
            spectrum.bands = nextBands
            spectrum.waveform = nextWaveform
            spectrum.active = nextActive
            spectrum.frame += 1
        }
    }
}
