import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: panel
    width: 640
    height: 480
    property QtObject projectWindow: session
    property Item dropCanvas: panel
    property bool wave: true
    property var bound: [0]
    property var owners: [{name:"sensor",color:"red"}]
    property var groups: []
    property var stateData: ({})
    property int panes: 1
    property real paneHeight: 450
    property string style: "line"
    function multiplier(i) { return 1 }

    QtObject {
        id: session
        property var samplingQuality: ({})
        property bool collecting: false
        property bool aiHasChannels: false
        property bool live: true
        property bool replay: false
        property bool browsing: false
        property bool reviewing: false
        property bool triggering: false
        property var triggerZero: null
        property var trigger: ({kind:"rise",source:"sensor",level:0.5,pre:0.2,post:0.3})
        property real dragged: -1
        function setLevel(key,value) { dragged=value }
        property real fraction: 1
        property var names: ["sensor"]
        property int tick: 0
        property int slowTick: 0
        property int statusTick: 0
        property int frameCounter: 0
        property string failure: ""
        property QtObject recording: backend
        function syncReview() {}
        function bumpAllTicks() { ++tick; ++slowTick; ++statusTick }
        function drawRoundRect(c,x,y,w,h,r) { c.rect(x,y,w,h) }
        function numberText(v) { return String(v) }
        function fmtAxisTick(v, span) { return String(v) }
    }
    QtObject {
        id: backend
        // Plain JS fields keep instrumentation out of QML binding dependencies.
        property var calls: ({pump:0, bounds:0, duration:0})
        property string error: ""
        property var savedPatch: null
        function saveUiConfig(patch) {
            savedPatch = JSON.parse(patch)
            return JSON.stringify({ok:true,config:savedPatch})
        }
        function pump() { ++calls.pump; return error }
        function intersection() { return 0.5 }
        function bounds() { ++calls.bounds; return [0,1] }
        function duration() { ++calls.duration; return calls.pump + 1 }
        function start() { return 0 }
    }
    Project.LiveRefresh { id: clock; project: session; waveHz: 10 }
    WaveView { id: view; hostPanel: panel; fft: null }
    TestCase {
        name: "Refresh"
        when: windowShown
        function cleanup() {
            session.collecting=false
            clock.waveHz=10
            session.aiHasChannels=false
            session.samplingQuality=({})
            backend.error=""
            session.failure=""
            view.visible=true
            panel.bound=[0]
        }
        function test_hidden_data() {
            return [{tag:"panel",hidePanel:true},{tag:"curves",hidePanel:false}]
        }
        function test_hidden(data) {
            if (data.hidePanel) view.visible=false
            else panel.bound=[]
            const reads=backend.calls.duration, bounds=backend.calls.bounds
            const pumps=backend.calls.pump, waves=session.tick, values=session.slowTick
            session.collecting=true
            tryVerify(()=>session.tick-waves>=3)
            session.collecting=false
            verify(session.slowTick-values>session.tick-waves)
            verify(backend.calls.pump-pumps>session.slowTick-values)
            compare(backend.calls.bounds,bounds)
            compare(backend.calls.duration,reads)
            view.menuTimeline.reset()
            compare(view.menuTimeline.duration,backend.calls.pump+1)
            compare(backend.calls.bounds,bounds)
            backend.pump()
            view.visible=true
            panel.bound=[0]
            compare(view.menuTimeline.duration,backend.calls.pump+1)
            verify(backend.calls.bounds>bounds)
            const stopped=backend.calls.pump
            wait(120)
            compare(backend.calls.pump,stopped)
        }
        function test_triggerGripAndAbsoluteWindow() {
            const tm=view.menuTimeline
            session.triggering=true
            session.triggerZero=0.4
            fuzzyCompare(tm.viewStart,0.2,1e-8)
            fuzzyCompare(tm.span,0.5,1e-8)
            backend.pump()
            ++session.tick
            fuzzyCompare(tm.viewStart,0.2,1e-8)
            const grip=findChild(view,"triggerGrip_level")
            verify(!!grip)
            mouseDrag(grip,10,10,0,-30,Qt.LeftButton)
            verify(session.dragged>0.5)
            session.triggerZero=null
            session.triggering=false
            verify(!tm.locked)
        }
        function test_qualityBands() {
            const span=view.menuTimeline.duration
            session.samplingQuality={late_intervals:454, events:[
                {kind:"late",from:span/4,to:span/2},
                {kind:"overflow",from:span/3,to:span/2},
                {kind:"index_gap",from:span/2,to:span*0.75}]}
            const toggle=findChild(view,"waveQualityMarks")
            verify(!toggle.checked)
            compare(view.qualityEvents.length,0)
            verify(!findChild(view,"qualityBand0"))
            view.waveDrawerOpen=true
            tryCompare(view.drawer,"drawerProgress",1)
            mouseClick(toggle)
            compare(backend.savedPatch.wave_quality_marks,true)
            compare(view.qualityEvents.length,3)
            const band=findChild(view,"qualityBand0")
            verify(!!band && band.visible)
            fuzzyCompare(band.x,view.width/4,0.1)
            fuzzyCompare(band.width,view.width/4,0.1)
            mouseClick(toggle)
            compare(backend.savedPatch.wave_quality_marks,false)
            compare(view.qualityEvents.length,0)
            compare(session.samplingQuality.late_intervals,454)
            compare(session.samplingQuality.events.length,3)
            mouseClick(toggle)
            session.samplingQuality={events:[{kind:"late",from:span*2,to:span*3}]}
            verify(!findChild(view,"qualityBand0").visible)
            panel.bound=[]
            compare(view.qualityEvents.length,0)
            mouseClick(toggle)
            view.waveDrawerOpen=false
            tryCompare(view.drawer,"drawerProgress",0)
        }
        function test_fastWave() {
            clock.waveHz=1000
            const waves=session.tick, values=session.slowTick, bounds=backend.calls.bounds
            session.collecting=true
            tryVerify(()=>session.slowTick-values>=5)
            verify(session.tick-waves>session.slowTick-values)
            verify(backend.calls.bounds>bounds)
            compare(view.displayTick,session.tick)
        }
        function test_failureAndAiOnly() {
            backend.error="offline"
            session.collecting=true
            tryCompare(session,"collecting",false)
            compare(session.failure,"offline")
            const pumps=backend.calls.pump, waves=session.tick
            session.aiHasChannels=true
            tryVerify(()=>session.tick>waves)
            compare(backend.calls.pump,pumps)
        }
    }
}
