import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "RemoteFolders"
    width: 760
    height: 600
    visible: true
    when: windowShown
    Component { id: browser; RemoteFolders { width: test.width } }
    function source(paths) {
        return {id:"cloud", active:true, authenticated:true, capabilities:{browseFolders:true},
            settings:[{key:"directories", value:JSON.stringify(paths)}]}
    }
    function last(name) {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function init() { Api.waiting = [] }
    function test_folders_data() { return [{tag:"kopuz"},{tag:"material"}] }
    function test_folders(data) {
        Theme.forced = data.tag
        const remote = source(["/Old"])
        const panel = createTemporaryObject(browser, test, {source:remote})
        verify(panel.visible)
        panel.browse("/")
        compare(last("BrowseSource").request.path,"/")
        last("BrowseSource").done({entries:[{name:"Jazz",path:"/Jazz"}]})
        compare(panel.directories.length,1)
        panel.browse(panel.directories[0].path)
        const older = last("BrowseSource")
        panel.up()
        older.done({entries:[{path:"/Jazz/Live"}]})
        compare(panel.path,"/")
        verify(panel.reading)
        last("BrowseSource").fail({message:"offline"})
        verify(!!panel.failure)
        panel.browse("/Jazz")
        last("BrowseSource").done({})
        panel.update(panel.path,true)
        last("GetSources").done({sources:[remote]})
        compare(last("SetSourceSettings").request.values[0].value, JSON.stringify(["/Old","/Jazz"]))
        last("SetSourceSettings").done({})
        compare(panel.path,"")
        panel.update("/Old",false)
        last("GetSources").done({sources:[source(["/Old","/Jazz"])]})
        compare(last("SetSourceSettings").request.values[0].value, JSON.stringify(["/Jazz"]))
        last("SetSourceSettings").done({})
        Store.noticeAction.run()
        last("GetSources").done({sources:[source(["/Jazz","/New"])]})
        compare(last("SetSourceSettings").request.values[0].value, JSON.stringify(["/Jazz","/New","/Old"]))
        panel.browse("/Old")
        panel.source = Object.assign({}, remote, {active:false})
        last("BrowseSource").done({entries:[{path:"/Old/Live"}]})
        verify(!panel.visible)
        compare(panel.path,"")
        compare(panel.directories.length,0)
    }
}
