import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Listening"
    width: 1200
    height: 840
    visible: true
    when: windowShown
    Component { id: logs; StatsPage { anchors.fill: parent } }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    readonly property var result: ({ plays:22, seconds:5700, days:[{day:Math.floor(Date.now()/86400000),plays:22}],
        artists:[{name:"Band",plays:22}], albums:[{name:"Weekends",plays:22}] })
    function last(name = "GetListeningStats") {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function init() {
        Api.waiting = []
        Nav.statsExpanded = null
        Nav.librarySort = {}
        test.width = 1200
        test.height = 840
    }
    function cleanup() {
        Theme.forced = ""
    }
    function test_table_data() { return styles }
    function test_table(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(logs, test)
        tryVerify(() => page.expanded)
        compare(last("GetTracks").request.filter.sort, "TRACK_SORT_PLAY_COUNT")
        compare(last().request.days, 30)
        last("GetTracks").done({total:120, items:Array.from({length:120},(_,i) => ({key:String(i),title:"Track "+i}))})
        last().done(result)
        waitForRendering(page)
        compare(page.table.columns.map(field => field.id), ["title","artist","album","genre","durationMs","plays"])
        compare(page.bars.length, 30)
        compare(page.bars[29].plays, 22)
        tryVerify(() => page.atYBeginning)
        const button = findChild(page,"foldStats")
        mouseClick(button)
        verify(!page.expanded)
        test.height = 550
        waitForRendering(page)
        verify(!page.expanded)
        test.width = 610
        tryVerify(() => page.table.columns.some(field => field.id === "plays"))
        page.contentY = 500
        tryVerify(() => page.headerInset > 0)
        page.table.press("title")
        compare(last("GetTracks").request.filter.sort, "TRACK_SORT_TITLE")
    }
    function test_recovery_data() { return styles }
    function test_recovery(data) {
        Theme.forced = data.tag
        test.height = 550
        const page = createTemporaryObject(logs, test)
        tryVerify(() => !page.expanded)
        last("GetTracks").done({total:1,items:[{key:"one", title:"Song"}]})
        last().fail({message:"Try again soon"})
        compare(page.problem, "Try again soon")
        waitForRendering(page)
        mouseClick(findChild(page,"retryStats"))
        verify(page.reading)
        const older = last()
        page.days = 1
        last().done(result)
        older.done({plays:123})
        compare(page.stats.plays,22)
        compare(page.count,1)
        compare(page.problem,"")
        mouseClick(findChild(page,"foldStats"))
        verify(page.expanded)
        verify(!findChild(page,"playChart").visible)
        test.height = 830
        tryVerify(() => page.expanded)
    }
    function test_rankings_data() { return styles }
    function test_rankings(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(logs, test)
        const rows = kind => Array.from({length:10}, (_, i) => ({name:kind + i, plays:10-i}))
        last().done({plays:55, artists:rows("artist"), albums:rows("album")})
        for (const kind of ["artist", "album"]) {
            tryVerify(() => !!findChild(page, "rank." + kind + "4"))
            verify(!findChild(page, "rank." + kind + "5"))
        }
        findChild(page,"foldStats").clicked()
        const reopened = createTemporaryObject(logs, test)
        verify(!reopened.expanded)
    }

    function test_buckets() {
        const page = createTemporaryObject(logs, test)
        const rows = [{day:2,plays:3},{day:399,plays:5},{day:402,plays:99}]
        const year = page.buckets(rows, 365, 400)
        verify(year.length <= 60)
        compare(year.reduce((total,row) => total + row.plays, 0),5)
        const all = page.buckets(rows, 0, 400)
        compare(all.reduce((total,row) => total + row.plays, 0),8)
        compare(page.elapsed(3599),"listening_minutes")
        compare(page.elapsed(3600),"listening_hours")
    }
}
