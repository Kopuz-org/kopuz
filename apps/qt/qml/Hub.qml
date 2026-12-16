pragma Singleton
import QtQuick
import Kopuz

Item {
    id: hub
    visible: false

    property string failure
    property int revision: 0
    property var status: null
    property var jam: ({})
    readonly property bool signedIn: !!status?.signedIn
    readonly property bool isPublic: Daemon.isPublicHub(Store.config.hubUrl ?? status?.hubUrl ?? "")
    readonly property string remoteSetting: isPublic ? "hubPublicRemoteControlEnabled" : "hubRemoteControlEnabled"
    readonly property var room: signedIn && !isPublic ? jam.active || null : null

    function load() {
        const mine = ++revision
        failure = ""
        Api.call("GetHubStatus", {}, reply => {
            if (mine !== hub.revision) return
            hub.status = reply
            hub.loadJam()
        }, error => { if (mine === hub.revision) hub.failure = error.message })
    }

    function loadJam() {
        if (!signedIn || isPublic) {
            jam = {}
            return
        }
        const mine = revision
        Api.call("GetJamStatus", {}, reply => {
            if (mine === hub.revision) hub.jam = reply
        }, () => {})
    }

    function enqueue(keys, next) {
        Api.call("JamEnqueue", { trackKeys: keys, playNext: !!next }, () => {
            Store.raise(qsTr("Added to the Jam"))
            hub.loadJam()
        })
    }

    Connections {
        target: Store
        function onConnectedChanged() { if (Store.connected) hub.load() }
        function onConfigViewChanged() { hub.load() }
    }

    Timer {
        interval: 3000
        repeat: true
        running: !!hub.room
        onTriggered: hub.loadJam()
    }
}
