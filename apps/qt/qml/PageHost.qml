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
    property real grabWidth: 0
    property real grabHeight: 0
    readonly property bool snapshot: cover.status === Image.Ready
    property bool settled: false
    readonly property bool waiting: awaiting || !settled || Api.initialReads > 0
    onWaitingChanged: if (!waiting && frozen) Qt.callLater(whenReady)
    onSnapshotChanged: if (snapshot && frozen && !leave.running) pages.opacity = 0
    function whenReady() { if (frozen && !waiting) reveal() }
    Component.onDestruction: if (readsActive) { readsActive = false; Api.endPageReads() }
    Binding { target: Nav; property: "depth"; value: host.depth }

    Item {
        id: pages
        objectName: "pageHostPages"
        anchors.fill: parent
    }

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
            target = entry.createObject(pages,{route,survives:url === "SettingsPage.qml" || url === "DownloadsPage.qml"})
            target.setSource(Qt.resolvedUrl(url),args)
        }
        const changed = selected !== target
        if (changed && (leave.running || (frozen && target.survives)))
            release()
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
        function onSourceSwitchFailed() { host.release() }
        function onSourceIdChanged() {
            const previous = host.source
            host.source = Store.sourceId
            if (previous || host.awaiting) host.rebuild()
        }
    }
    Connections {
        target: Theme
        function onSpatialChanged() {
            if (!Theme.spatial && leave.running) host.release()
        }
    }
    function freeze(requested) {
        if (leave.running) release()
        if (!selected || selected.survives || frozen) return
        const mine = ++generation
        cover.source = ""
        cover.opacity = 1
        pages.opacity = 1
        grabWidth = selected.width
        grabHeight = selected.height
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
        const hadSnapshot = snapshot
        if (leave.running) release()
        const old = recent.filter(loader => !loader.survives)
        recent = recent.filter(loader => loader.survives)
        const rebuildingSelected = !!selected && !selected.survives
        if (rebuildingSelected) selected = null
        if (!hadSnapshot) {
            // Cancel any in-flight grab of the destroyed page so it cannot flash over the new one.
            ++generation
            cover.source = ""
            pages.opacity = 1
        }
        if (frozen || rebuildingSelected) {
            frozen = true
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
        if (snapshot && Theme.spatial) {
            cover.opacity = 1
            pages.opacity = 0
            leave.start()
        } else {
            release()
        }
    }
    function release() {
        leave.stop()
        patience.stop()
        settle.stop()
        settled = false
        awaiting = false
        if (readsActive) {
            readsActive = false
            Api.endPageReads()
        }
        frozen = false
        cover.source = ""
        cover.opacity = 1
        pages.opacity = 1
        grabWidth = 0
        grabHeight = 0
    }
    Timer { id: settle; interval:50; onTriggered: host.settled = true }
    Timer { id: patience; interval:1500; onTriggered: host.reveal() }
    Item {
        anchors.fill: parent
        z: 1
        clip: true
        visible: host.snapshot
        Image {
            id: cover
            objectName: "pageHostCover"
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.top: parent.top
            width: host.grabWidth > 0 ? host.grabWidth : parent.width
            height: host.grabHeight > 0 ? host.grabHeight : parent.height
        }
    }
    SequentialAnimation {
        id: leave
        NumberAnimation {
            target: cover
            property: "opacity"
            from: 1
            to: 0
            duration: Theme.anim.small
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standardAccel
        }
        ScriptAction {
            script: cover.source = ""
        }
        NumberAnimation {
            target: pages
            property: "opacity"
            from: 0
            to: 1
            duration: Theme.anim.fastEffects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
        onFinished: host.release()
    }
}
