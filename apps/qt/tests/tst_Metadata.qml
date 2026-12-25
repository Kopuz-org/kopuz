pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Metadata"
    width: 800
    height: 560
    visible: true
    when: windowShown
    Component { id: dialog; EditInfoDialog {} }
    readonly property var song: ({ key:"one", title:"First", artist:"Duo", credits:[{name:"A"},{name:"B"}],
        album:"Fields", trackNumber:3, discNumber:2, musicbrainzTrackId:"track-id", bitDepth:24, khz:44100 })
    readonly property var songs: [song, {key:"two"}, {key:"three"}]
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    property var question: null
    Connections {
        target: Nav
        function onPromptRequested(spec) { test.question = spec }
    }
    function last(method) { return Api.waiting.filter(call => call.name === method).pop() }
    function init() {
        Store.configView = {config:{reduceAnimations:true}}
        Store.capabilities = {editTags:true}
        question = null
        Api.waiting = []
    }
    function read() {
        const view = createTemporaryObject(dialog, test)
        view.edit(song)
        last("GetTracksByKeys").done({items:[song]})
        tryCompare(view,"opened",true)
        return view
    }
    function test_read_data() { return styles }
    function test_read(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(dialog, test)
        view.edit(song)
        tryCompare(view,"opened",true)
        verify(view.reading)
        last("GetTracksByKeys").done({items:[]})
        compare(view.failure, "error_code_not_found")
        view.load()
        last("GetTracksByKeys").fail({message:"Offline"})
        compare(view.failure,"Offline")
        view.load()
        last("GetTracksByKeys").done({items:[song]})
        compare(view.credits,"A, B")
        verify(view.details.some(pair => pair[1] === "track-id"))
        Store.capabilities = {}
        view.begin()
        verify(!view.editing)
        keyClick(Qt.Key_Return)
        tryCompare(view,"visible",false)
    }
    function test_edit_data() { return styles }
    function test_edit(data) {
        Theme.forced = data.tag
        const view = read()
        view.begin()
        verify(!view.ready)
        const number = findChild(view.contentItem,"tagNumber")
        const disc = findChild(view.contentItem,"tagDisc")
        for (const invalid of ["3abc","-1","1.5","4294967296"]) {
            number.text = invalid
            verify(!view.ready && number.invalid)
        }
        number.text = ""
        disc.text = "0"
        verify(view.ready)
        view.cover = "/missing.png"
        view.save()
        compare(view.failure,"cover_read_failed")
        verify(!last("UpdateTrackMetadata"))
        view.cover = ""
        view.save()
        const write = last("UpdateTrackMetadata")
        compare(write.request, {key:"one", artist:"A, B", clearTrackNumber:true, discNumber:0})
        write.fail({message:"Read only"})
        compare(view.failure, "Read only")
        verify(view.editing && view.ready)
        compare(Store.notice, "Read only")
        disc.focusInput()
        keyClick(Qt.Key_Return)
        verify(last("UpdateTrackMetadata") !== write)
        last("UpdateTrackMetadata").done({key:"one",title:"New title",artist:"A, B"})
        compare(view.track.title, "New title")
        verify(view.opened && !view.editing)
    }
    function test_confirmCoverRemoval() {
        Nav.removeArtwork({album:"one"})
        verify(!last("RemoveArtwork"))
        compare(question.title,"remove_cover")
        question.done()
        compare(last("RemoveArtwork").request, {album:"one"})
    }
    function test_escape() {
        const view = read()
        view.begin()
        wait(10)
        keyClick(Qt.Key_Escape)
        tryCompare(view,"editing",false)
        verify(view.opened && !question)
        view.begin()
        findChild(view.contentItem,"tagTitle").text = "Changed"
        wait(10)
        keyClick(Qt.Key_Escape)
        tryVerify(() => !!question)
        verify(view.editing)
        question.done()
        verify(!view.editing && view.opened)
        compare(view.track.title,"First")
    }
    function test_batch_data() { return styles }
    function test_batch(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(dialog, test)
        view.editAll(songs)
        tryCompare(view,"opened",true)
        verify(!view.ready)
        findChild(view.contentItem,"tagAlbum").text = " Changes "
        view.save()
        const writes = () => Api.waiting.filter(call => call.name === "UpdateTrackMetadata")
        compare(writes().length,1)
        compare(writes()[0].request,{key:"one",album:"Changes"})
        writes()[0].done({})
        compare(view.progress,1)
        writes()[1].fail({message:"No space"})
        compare(view.failure,"metadata_batch_partial")
        verify(view.opened && !view.saving)
        compare(writes().length,2)
        view.save()
        view.close()
        tryCompare(view,"visible",false)
        writes()[2].done({})
        writes()[3].done({})
        writes()[4].done({})
        compare(Store.notice,"metadata_batch_saved")
    }
}
