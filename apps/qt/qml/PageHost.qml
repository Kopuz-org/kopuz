pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: host
    required property var sections
    readonly property int depth: Nav.trail.length + 1
    readonly property var currentItem: selected?.item ?? null
    property Loader selected: null
    property var recent: []
    property string source
    Component.onCompleted: source = Store.sourceId
    property bool frozen: false
    property bool awaiting: false
    property bool readsActive: false
    property int generation: 0
    readonly property bool snapshot: cover.status === Image.Ready
    property bool settled: false
    readonly property bool waiting: awaiting || !settled || Api.initialReads > 0
    onWaitingChanged: if (!waiting && frozen) Qt.callLater(whenReady)
    function whenReady() { if (frozen && !waiting) reveal() }
    Component.onDestruction: if (readsActive) { readsActive = false; Api.endPageReads() }
    Binding { target: Nav; property: "depth"; value: host.depth }

    Component {
        id: entry
        Loader {
            id: loader
            required property string route
            required property bool survives
            anchors.fill: parent
            visible: host.selected === loader
            enabled: visible && !host.frozen
            property alias shift: offset
            transform: Translate { id: offset }
            focus: visible
        }
    }

    function show(direction = 0) {
        const last = Nav.trail[Nav.trail.length - 1]
        const catalog = !last && Nav.section.startsWith("page:") && Nav.sourcePage
        const url = last ? last.page + ".qml" : catalog ? "CatalogPage.qml" : sections[Nav.section] || "HomePage.qml"
        const args = last ? last.properties : catalog
            ? {kind:"CATALOG_ITEM_PAGE",itemId:Nav.sourcePage.id,title:Nav.sourcePage.title} : {}
        const route = JSON.stringify([url,args.kind,args.itemId,args.artistKey,args.albumId,args.playlistId,args.folderId,args.genre])
        let target = recent.find(loader => loader.route === route)
        const order = recent.filter(loader => loader !== target)
        if (!target) {
            target = entry.createObject(host,{route,survives:url === "SettingsPage.qml" || url === "DownloadsPage.qml"})
            target.setSource(Qt.resolvedUrl(url),args)
        }
        const changed = selected !== target
        if (changed) {
            enter.stop()
            target.opacity = 1
            target.shift.x = 0
            target.shift.y = 0
        }
        selected = target
        order.push(target)
        if (order.length > 8) order.shift().destroy()
        recent = order
        if (!frozen && changed && Theme.spatial) {
            fade.target = target
            slide.target = target.shift
            slideY.target = target.shift
            const travel = Theme.material ? Math.min(110, Math.max(48, Math.round(host.width / 7))) : Theme.spacing.large
            slide.from = direction * (Api.rtl ? -1 : 1) * travel
            slideY.from = direction === 0 && Theme.material ? 14 : 0
            enter.start()
        }
    }
    ParallelAnimation {
        id: enter
        NumberAnimation {
            id: fade
            property: "opacity"
            from: 0
            to: 1
            duration: Theme.material ? Theme.anim.fastEffects : Theme.anim.small
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
        NumberAnimation {
            id: slide
            property: "x"
            to: 0
            duration: Theme.anim.defaultSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.material ? Theme.curve.defaultSpatial : Theme.curve.emphasizedDecel
        }
        NumberAnimation {
            id: slideY
            property: "y"
            to: 0
            duration: Theme.anim.defaultSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.defaultSpatial
        }
    }

    Connections {
        target: Store
        function onSwitchingToChanged() {
            if (Store.switchingTo) host.freeze(true)
        }
        function onSourceSwitchFailed() { host.reveal() }
        function onSourceIdChanged() {
            const previous = host.source
            host.source = Store.sourceId
            if (previous || host.awaiting) host.rebuild()
        }
    }
    function freeze(requested) {
        if (!selected || selected.survives || frozen) return
        const mine = ++generation
        leave.stop()
        cover.source = ""
        frozen = true
        awaiting = requested
        settled = false
        patience.restart()
        selected.grabToImage(result => {
            if (host && host.generation === mine && host.frozen && !leave.running)
                cover.source = result.url
        })
    }
    function rebuild() {
        freeze(false)
        const old = recent.filter(loader => !loader.survives)
        recent = recent.filter(loader => loader.survives)
        if (selected && !selected.survives) selected = null
        if (frozen) {
            settled = false
            awaiting = false
            patience.restart()
            settle.restart()
            if (!readsActive) {
                readsActive = true
                Api.beginPageReads()
            }
            Qt.callLater(host.show)
        }
        for (const loader of old) loader.destroy()
    }
    function reveal() {
        if (!frozen || leave.running) return
        patience.stop()
        settle.stop()
        settled = false
        awaiting = false
        if (readsActive) {
            readsActive = false
            Api.endPageReads()
        }
        if (snapshot && Theme.spatial) leave.start()
        else release()
    }
    function release() {
        frozen = false
        cover.source = ""
    }
    Timer { id: settle; interval:50; onTriggered: host.settled = true }
    Timer { id: patience; interval:1500; onTriggered: host.reveal() }
    Image {
        id: cover
        anchors.fill: parent
        z: 1
        visible: host.snapshot
    }
    NumberAnimation {
        id: leave
        target: cover
        property: "opacity"
        from: 1
        to: 0
        duration: Theme.anim.effects
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.curve.effects
        onFinished: {
            host.release()
            cover.opacity = 1
        }
    }
}
