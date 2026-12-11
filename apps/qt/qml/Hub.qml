pragma Singleton
import QtQuick

/// The Kopuz Hub account and the Jam room this device is in, kept where menus can see them.
Item {
    id: hub
    visible: false

    property var status: null
    property var jam: ({})
    readonly property bool signedIn: !!status && status.signedIn
    readonly property var room: jam.active || null

    function load() {
        Api.call("GetHubStatus", {}, reply => {
            hub.status = reply
            hub.loadJam()
        }, () => {})
    }

    function loadJam() {
        if (!signedIn) {
            jam = {}
            return
        }
        Api.call("GetJamStatus", {}, reply => hub.jam = reply, () => {})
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
