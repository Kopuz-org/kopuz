import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "OpenRequests"
    width: 900
    height: 700
    visible: true
    when: windowShown
    Component { id: inbox; OpenRequests { connected: false } }
    Component { id: add; SourceForm {} }
    function init() {
        Store.capabilities = {}
        Store.configView = { config: { hubUrl: "https://studio.example" } }
        Hub.status = null
        Hub.jam = {}
        Nav.trail = []
        Nav.section = "home"
        Nav.query = ""
        Api.waiting = []
    }
    function cleanup() {
        Store.configView = { config: {} }
        Hub.status = null
        Hub.jam = {}
        Api.waiting = []
    }
    function test_parsing() {
        const links = createTemporaryObject(inbox, test)
        compare(links.parse("KoPuZ://ALBUM/a%2Fb%20C"), { kind: "album", value: "a/b C" })
        compare(links.parse("kopuz://search?q=Royksopp+%26+friends").value, "Royksopp & friends")
        compare(links.parse("kopuz://jam/aB43").value, "AB43")
        compare(links.parse("kopuz://j/test").kind, "listen")
        compare(links.parse("kopuz://play/artist/x").type, "artist")
        for (const invalid of ["kopuz://jam/abc", "kopuz://queue/album/x", "kopuz://play/movie/x", "kopuz://artist/%xx",
            "kopuz://album/a/b", "kopuz://search?q=+", "https://example.com"])
            compare(links.parse(invalid), null)
    }
    function test_held_until_ready() {
        const links = createTemporaryObject(inbox, test)
        links.accept({ offline: true, links: ["kopuz://queue/track/a", "kopuz://play/album/b"], files: ["/a", "/b"] })
        links.ready = true
        compare(Api.waiting.length, 0)
        links.connected = true
        compare(Api.waiting[0].name, "SetOffline")
        Api.waiting.shift().done({})
        compare(Api.waiting[0].request, { mode: "QUEUE_MODE_APPEND", context: { tracks: { keys: ["a"] } } })
        Api.waiting.shift().done({})
        compare(Api.waiting[0].request.context, { album: { id: "b" } })
        Api.waiting.shift().done({})
        compare(Api.waiting[0].request, { mode: "QUEUE_MODE_REPLACE", context: { tracks: { keys: ["/a", "/b"] } }, startIndex: 0 })
        Api.waiting.shift().done({})
        verify(!links.busy)
    }
    function test_routes() {
        const links = createTemporaryObject(inbox, test)
        links.connected = true
        links.ready = true
        links.accept({ route: "albums" })
        compare(Nav.libraryTab, "albums")
        links.accept({ links: ["kopuz://open/settings/sources"] })
        compare(Nav.settings, "sources")
        links.accept({ route: "settings/marketplace" })
        compare(Nav.settings, "plugins")
        links.accept({ route: "settings" })
        compare(Nav.settings, "general")
        compare(Nav.section, "settings")
        links.accept({ links: ["kopuz://search?q=folk+song"] })
        compare(Nav.query, "folk song")
        compare(Nav.section, "search")
        links.accept({ links: ["kopuz://playlist/my%20mix"] })
        compare(Nav.trail[0].properties.playlistId, "my mix")
        links.accept({ links: ["kopuz://unknown/foo?password=ignored"] })
        compare(Store.notice, "link_unknown")
    }
    function test_offer() {
        const links = createTemporaryObject(inbox, test)
        const form = createTemporaryObject(add, test)
        const offer = links.parse("kopuz://add-source/demo?name=Demo+server&url=local&directories=forbidden&token=ignored&username=one&password=ignore")
        verify(!offer.fields.has("password"))
        form.services = [{ id: "demo", fields: [
            { key: "url", kind: { tag: "FIELD_KIND_TAG_URL" } },
            { key: "directories", kind: { tag: "FIELD_KIND_TAG_DIRECTORIES" } },
            { key: "token", kind: { tag: "FIELD_KIND_TAG_SECRET" } }
        ] }]
        form.prefill(offer)
        compare(form.draft().name, "Demo server")
        compare(form.draft().values, [{ key: "url", value: "local" }])
        compare(form.draft().secrets, [])
        verify(!Api.waiting.some(call => call.name === "UpsertSource" || call.name === "LoginSource"))
    }
    function test_jam_dispatch() {
        Hub.status = { signedIn: true }
        const links = createTemporaryObject(inbox, test)
        links.connected = true
        links.ready = true
        links.accept({ links: ["kopuz://jam/aB43"] })
        const join = Api.waiting.shift()
        compare(join.name, "JamJoin")
        compare(join.request, { inviteCode: "AB43" })
        const room = { id: "room-1", name: "Party", inviteCode: "AB43", isHost: false, policy: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE" }
        join.done(room)
        verify(!links.busy)
        compare(Hub.room.inviteCode, "AB43")
        compare(Hub.room.name, "Party")
        const statusCall = Api.waiting.find(item => item.name === "GetJamStatus")
        verify(!!statusCall)
        statusCall.done({ active: room })
        compare(Hub.room.id, "room-1")
    }
}
