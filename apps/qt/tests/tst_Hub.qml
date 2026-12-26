pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "HubAccount"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: settings; SettingsAccount { anchors.fill: parent } }
    Component { id: jamView; JamCard { width: 700 } }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    readonly property var user: ({userId:"one",displayName:"Taylor",linkedIdentities:[{provider:"HUB_OAUTH_PROVIDER_APPLE"}]})
    function last(name) {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function init() {
        Store.configView = {config:{hubUrl:"https://studio.example",hubSyncEnabled:true,reduceAnimations:true}}
        Hub.status = {signedIn:false}
        Hub.jam = {}
        Api.waiting = []
    }
    function cleanup() {
        Store.configView = {config:{}}
        Hub.status = null
        Api.waiting = []
    }
    function test_guest_data() { return styles }
    function test_guest(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(settings,test)
        compare(pane.syncSummary,"source_signed_out")
        const providers = findChild(pane,"hubProviders")
        verify(providers.visible)
        Store.configView = {config:{hubUrl:"https://public-sync.kopuz.moe"}}
        verify(!providers.visible)
        compare(pane.syncSummary,"hub_sync_status_off")
        const secret = findChild(pane,"hubPassword")
        verify(secret.secret)
        findChild(pane,"hubReveal").clicked()
        verify(!secret.secret)
        findChild(pane,"hubEmail").text = " listener@example.org "
        secret.text = "example"
        pane.creating = true
        pane.submit()
        compare(last("HubRegister").request.email,"listener@example.org")
        verify(pane.working && secret.secret)
        compare(findChild(pane,"hubSubmit").text,"hub_signing_in")
        last("HubRegister").fail({message:"Refused"})
        verify(!pane.working)
        compare(pane.error,"Refused")
    }
    function test_account_data() { return styles }
    function test_account(data) {
        Theme.forced = data.tag
        Hub.status = {signedIn:true,user}
        const pane = createTemporaryObject(settings,test)
        compare(pane.linked, Api.t("qt_apple"))
        verify(findChild(pane,"hubJam").visible)
        verify(findChild(pane,"hubPasskeys").visible)
        verify(findChild(pane,"hubIdentities").visible)
        compare(pane.syncSummary,"hub_key_needed")
        last("GetHubAccountKeyStatus").done({present:true,fingerprint:"example"})
        last("GetHubSyncStatus").done({pendingOps:2})
        compare(pane.syncSummary,"hub_sync_status_pending")
        pane.readSync(true)
        compare(pane.syncSummary,"hub_sync_status_syncing")
        last("HubSyncNow").done({})
        compare(pane.syncSummary,"hub_sync_status_synced")
        verify(!Api.waiting.some(row => row.name === "ExportHubAccountKey"))
        pane.showRecovery()
        last("ExportHubAccountKey").done({recoveryCode:"sample"})
        compare(pane.recovery,"sample")
        pane.hideRecovery()
        compare(pane.recovery,"")
        pane.showRecovery()
        const previous = last("ExportHubAccountKey")
        pane.visible = false
        previous.done({recoveryCode:"stale"})
        compare(pane.recovery,"")
        pane.visible = true
        pane.showRecovery()
        last("ExportHubAccountKey").done({recoveryCode:"sample"})
        pane.enabled = false
        compare(pane.recovery,"")
        pane.enabled = true
        Store.configView = {config:{hubUrl:"https://public-sync.kopuz.moe",hubSyncEnabled:true}}
        verify(!findChild(pane,"hubJam").visible)
        verify(!findChild(pane,"hubPasskeys").visible)
        verify(!findChild(pane,"hubIdentities").visible)
        compare(pane.key,null)
    }
    SignalSpy { id: confirmation; target: Nav; signalName: "promptRequested" }
    function test_confirm() {
        Hub.status = {signedIn:true,user}
        const pane = createTemporaryObject(settings,test)
        const device = {name:"Studio",deviceId:"two",platform:"Linux"}
        confirmation.clear()
        pane.remove(device,true)
        compare(confirmation.count,1)
        verify(!Api.waiting.some(row => row.name === "HubRevokeDevice"))
        confirmation.signalArguments[0][0].done()
        compare(last("HubRevokeDevice").request.deviceId,"two")
    }
    function test_jam_policy_and_guards() {
        Hub.status = { signedIn: true, user }
        Store.track = { key: "k1", title: "Song", artist: "Artist" }
        const song = { key: "k1", title: "Song" }
        const card = createTemporaryObject(jamView, test)

        findChild(card, "jamCreate").clicked()
        verify(card.busy)
        findChild(card, "jamCreate").clicked()
        compare(Api.waiting.filter(call => call.name === "JamCreate").length, 1)
        last("JamCreate").fail({ message: "Create failed" })
        verify(!card.busy)
        compare(Store.notice, "Create failed")
        last("GetJamStatus").done({})

        const invite = findChild(card, "jamInvite")
        invite.text = "ABCD"
        findChild(card, "jamJoin").clicked()
        verify(card.busy)
        const room = {
            id: "r1",
            name: "Room",
            inviteCode: "ABCD",
            isHost: false,
            policy: "JAM_CONTROL_POLICY_HOST_ONLY",
            playback: { currentIndex: 0, queue: [{ entryId: "e1", title: "One", artist: "A" }] }
        }
        last("JamJoin").done(room)
        verify(!card.busy)
        compare(invite.text, "")
        compare(Hub.room.inviteCode, "ABCD")
        last("GetJamStatus").done({ active: room })

        verify(!Hub.canQueueJam)
        verify(!Nav.trackMenu(song).some(item => item.label === Api.t("mac_add_to_jam")))
        verify(!Nav.tracksMenu([song, { key: "k2", title: "Two" }]).some(item => item.label === Api.t("mac_add_to_jam")))
        Api.waiting = []
        Hub.enqueue(["k1"])
        compare(Api.waiting.length, 0)
        verify(!findChild(card, "jamAddCurrent").visible)

        const sharedRoom = Object.assign({}, room, { policy: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE" })
        Hub.jam = { active: sharedRoom }
        verify(Hub.canQueueJam)
        verify(Nav.trackMenu(song).some(item => item.label === Api.t("mac_add_to_jam")))
        verify(Nav.tracksMenu([song, { key: "k2", title: "Two" }]).some(item => item.label === Api.t("mac_add_to_jam")))
        Hub.enqueue(["k1"])
        compare(last("JamEnqueue").request.trackKeys, ["k1"])
        last("JamEnqueue").done({})
        last("GetJamStatus").done({ active: sharedRoom })

        const hostRoom = Object.assign({}, room, { isHost: true })
        Hub.jam = { active: hostRoom }
        verify(Hub.canQueueJam)
        Api.waiting = []
        findChild(card, "jamPlay.0").clicked()
        verify(card.busy)
        findChild(card, "jamRemove.0").clicked()
        compare(Api.waiting.filter(call => call.name === "JamRemoveTrack").length, 0)
        last("JamSetPlayback").fail({ message: "Denied" })
        verify(!card.busy)
        compare(Store.notice, "Denied")
        last("GetJamStatus").done({ active: hostRoom })

        Api.waiting = []
        findChild(card, "jamRemove.0").clicked()
        compare(last("JamRemoveTrack").request.entryId, "e1")
        last("JamRemoveTrack").done({})
        last("GetJamStatus").done({ active: hostRoom })

        Api.waiting = []
        findChild(card, "jamLeave").clicked()
        verify(card.busy)
        findChild(card, "jamLeave").clicked()
        compare(Api.waiting.filter(call => call.name === "JamLeave").length, 1)
        last("JamLeave").done({})
        verify(!card.busy)
        last("GetJamStatus").done({})
        compare(Hub.room, null)
        Store.track = null
    }
}
