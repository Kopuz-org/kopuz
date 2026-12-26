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
    readonly property bool canQueueJam: !!room && (!!room.isHost || room.policy !== "JAM_CONTROL_POLICY_HOST_ONLY")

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
        Api.retryRead("GetJamStatus", {}, reply => {
            if (mine === hub.revision) hub.jam = reply
        })
    }

    function joinedJam(roomState) {
        if (roomState && Object.keys(roomState).length > 0)
            jam = { active: roomState }
        if (signedIn && !isPublic)
            loadJam()
        else if (!status)
            load()
    }

    function enqueue(keys) {
        if (!canQueueJam || !keys?.length)
            return
        Api.call("JamEnqueue", { trackKeys: keys, playNext: false }, () => {
            Store.raise(Api.t("mac_added_to_the_jam"))
            hub.loadJam()
        }, error => {
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            hub.loadJam()
        })
    }

    readonly property int hubGeneration: Store.generation("TABLE_HUB")
    onHubGenerationChanged: if (hubGeneration > 0) load()

    Connections {
        target: Store
        function onConnectedChanged() { if (Store.connected) hub.load() }
        function onConfigViewChanged() { hub.load() }
    }

    Timer {
        interval: 3000
        repeat: true
        running: !!hub.room && Store.connected
        onTriggered: hub.loadJam()
    }
}
