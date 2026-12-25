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
    readonly property int rate: wanted ? fps : 0

    onRateChanged: {
        Daemon.watchSpectrum(rate > 0, bandCount, rate)
        if (rate)
            return
        bands = []
        waveform = []
        active = false
        frame += 1
    }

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
