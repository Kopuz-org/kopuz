import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Upload"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: dialog; UploadDialog {} }
    Component { id: settings; SettingsSources { anchors.fill: parent } }
    function test_quota_data() { return test_files_data() }
    function test_quota(data) {
        Theme.forced = data.tag
        Store.sources = [{ id:"remote", name:"Remote", active:true, capabilities:{ storageQuota:true, uploads:true, sync:true } }]
        Store.activeSource = Store.sources[0]
        Store.capabilities = Store.activeSource.capabilities
        const pane = createTemporaryObject(settings, test)
        const latest = () => Api.waiting.filter(call => call.name === "GetStorageQuota").pop()
        const initial = latest()
        const popup = pick()
        popup.send()
        Api.waiting.pop().done({})
        Api.waiting.pop().done({})
        const updated = latest()
        verify(updated !== initial)
        compare(updated.request.id, "remote")
        updated.done({usedBytes:15, quotaBytes:100})
        initial.done({usedBytes:0, quotaBytes:100})
        compare(pane.quota.usedBytes, 15)
        verify(Api.waiting.some(call => call.name === "StartJob" && call.request.kind === "JOB_KIND_LIBRARY_SYNC"))
        Store.uploaded("another")
        compare(latest(), updated)
        Store.sources = []
        Store.activeSource = null
        Store.capabilities = {}
    }
    SignalSpy { id: prompt; target: Nav; signalName: "promptRequested" }
    function init() {
        Store.configView = {config:{reduceAnimations:true}}
        Api.waiting = []
        prompt.clear()
    }
    function pick() {
        const popup = createTemporaryObject(dialog, test)
        popup.start({id:"local"})
        verify(!popup.opened)
        popup.start({id:"remote", capabilities:{uploads:true}})
        tryCompare(popup,"opened",true)
        Api.waiting.pop().done({newAlbums:true,albums:[{id:"existing",title:"Weekend"}]})
        popup.add(["file:///a%20track.FLAC","file:///other.mp3","file:///a%20track.FLAC",
                   "file:///cover.jpg","https://example.org/song.wav","file:///large.wav"])
        const check = Api.waiting.pop()
        compare(check.name, "inspect-upload")
        compare(check.request, ["/a track.FLAC","/other.mp3","/large.wav"])
        check.done({limit:10,files:check.request.map((path,i) => ({path, bytes:6+i*3}))})
        compare(popup.waiting, 2)
        compare(popup.files.get(2).reason,"music_upload_too_large")
        return popup
    }
    function test_files_data() { return [{tag:"kopuz"},{tag:"material"}] }
    function test_files(data) {
        Theme.forced = data.tag
        const popup = pick()
        popup.albumId = "existing"
        popup.send()
        verify(popup.sending)
        popup.add(["file:///later.wav"])
        const first = Api.waiting.pop()
        compare(first.name,"upload")
        compare(first.request.files,["/a track.FLAC"])
        compare(first.request.album, "existing")
        compare(first.request.sourceId, "remote")
        first.fail({message:"Refused"})
        compare(popup.files.get(0).reason,"Refused")
        compare(popup.files.get(1).status,"uploading")
        Api.waiting.pop().done({})
        verify(!popup.sending)
        verify(popup.opened)
        compare(popup.files.get(1).status,"done")
        popup.remove(2)
        popup.inspect(["/a track.FLAC"],0)
        Api.waiting.pop().done({limit:10,files:[{path:"/a track.FLAC",bytes:6}]})
        compare(popup.waiting,1)
        popup.send()
        Api.waiting.pop().done({})
        tryCompare(popup,"opened",false)
    }
    function test_album() {
        const popup = pick()
        popup.albumId = ":new"
        verify(!popup.ready)
        popup.albumTitle = "Weekend"
        verify(popup.ready)
        popup.send()
        compare(popup.files.get(1).reason,"upload_album_too_large")
        compare(popup.waiting,0)
        popup.inspect(["/a track.FLAC"],0)
        Api.waiting.pop().done({limit:10,files:[{path:"/a track.FLAC",bytes:6}]})
        popup.send()
        const call = Api.waiting.pop()
        compare(call.request.newAlbum.title,"Weekend")
        call.done({})
        popup.dismiss()
        tryCompare(popup,"opened",false)
    }
    function test_discard() {
        const popup = pick()
        keyClick(Qt.Key_Escape)
        tryCompare(prompt,"count",1)
        verify(popup.opened)
        prompt.signalArguments[0][0].done()
        tryCompare(popup,"opened",false)
    }
}
