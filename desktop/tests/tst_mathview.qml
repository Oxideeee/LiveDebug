import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: app
    width: 700
    height: 450
    property var mathRows: []
    property var mathCapsules: [manager,second]
    readonly property var mathDrafts: mathCapsules.filter(c => c.draft).map(c => c.draft.name)
    property var tr: ({})
    readonly property var analysisConfig: ({math:mathRows, trigger:tr})
    property string lock
    property string failure
    property var detached
    property var poseKeys: ["px","py"]
    function mathEditError() { return lock }
    function freeTrigger() { return {mode:"free"} }
    function unbindMath(names) { detached = names }
    function requestMathRemoval(name) { manager.removeOutput(name,false) }
    function editMathStyle(w,edit) { mathRows = mathRows.map(m => m === w ? Object.assign({},m,edit) : m) }
    function applyAnalysis(config) {
        if (failure) return failure
        mathRows = config.math
        tr = config.trigger
        return ""
    }
    property var analysisSources: ["raw"]
    property var names: ["M1"]
    property bool analysisReady: false
    property int slowTick: 0
    property real fraction: 1
    property QtObject recording: QtObject { function at(i,f) { return f*10 } }
    property string action: ""
    function numberText(v) { return String(v) }
    function showMath(name, seeds) { action = "edit:" + name }
    MathView { id: manager; project: app }
    MathView { id: second; project: app; groupNumber: 2 }
    TestCase {
        name: "MathView"
        when: windowShown
        function init() {
            manager.draft = second.draft = null
            manager.restore({})
            second.restore({})
            app.mathRows = []
            app.lock = app.failure = ""
            app.detached = []
            app.tr = {mode:"free"}
        }
        function test_cascade() {
            app.mathRows = [{name:"M3",expr:"A",inputs:["M2"]},{name:"M1",expr:"A",inputs:["raw"]},
                            {name:"M2",expr:"A",inputs:["M1"],capsule:2},{name:"stay",expr:"A",inputs:["raw"]}]
            second.create(["M3"])
            app.tr = {mode:"single",kind:"expr",inputs:["M3"]}
            compare(manager.dependents("M1"), ["M2","M3","M4"])
            verify(manager.removeOutput("M1",false).includes("触发"))
            compare(app.mathRows.length,4)
            app.lock = "录制"
            compare(manager.removeOutput("M1",true),"录制")
            app.lock = ""
            app.failure = "失败"
            compare(manager.removeOutput("M1",true),"失败")
            verify(!!second.draft)
            compare(app.detached,[])
            app.failure = ""
            compare(manager.removeOutput("M1",true),"")
            compare(app.mathRows.map(m => m.name),["stay"])
            compare(app.tr.mode,"free")
            compare(app.detached,["M1","M2","M3","M4"])
            verify(!second.draft && second.shown)
            app.tr = {source:"stay",mode:"auto"}
            verify(manager.removeOutput("stay",false).includes("触发"))
        }
        function test_transfer() {
            manager.create(["raw"])
            compare(manager.transferOutput(manager.draft,second,true),"")
            compare(second.draft.name,"M2")
            verify(!!manager.transferOutput(manager.draft,second,false))
            second.draft = null
            compare(manager.transferOutput(manager.draft,second,false),"")
            verify(!manager.draft)
            compare(second.draft.name,"M1")
            app.mathRows = [{name:"M2",inputs:["raw"],expr:"A+2",unit:"s"}]
            compare(manager.transferOutput(app.mathRows[0],second,true),"")
            compare(second.members[0].name,"M3")
            compare(second.members[0].expr,"A+2")
            compare(manager.transferOutput(app.mathRows[0],second,false),"")
            compare(manager.members.length,0)
            compare(second.members[0].name,"M2")
        }
        function test_menuAndDelete() {
            manager.create([])
            tryVerify(() => manager.dragStartPoint("M1").length === 2)
            const point = manager.dragStartPoint("M1")
            mouseClick(app,point[0],point[1],Qt.RightButton)
            const del = findChild(manager,"mathDelete")
            verify(!!del)
            tryVerify(() => del.visible && del.width > 0)
            wait(200)
            mouseClick(del)
            manager.closeRowMenu()
            verify(!manager.draft)
            wait(250)
            app.mathRows = [{name:"M1",math:true,virtual:true,inputs:["raw"],expr:"A"}]
            tryVerify(() => manager.dragStartPoint("M1").length === 2)
            const pos = manager.dragStartPoint("M1")
            mouseClick(app,pos[0],pos[1])
            tryVerify(() => manager.activeFocus)
            keyClick(Qt.Key_Delete)
            compare(manager.members.length,0)
            verify(manager.shown)
        }
        function test_unbind() {
            const p = {bindingsList:()=>["raw","M1"],dropCanvas:{wave:true,panes:2},waveViewItem:{paneFor:n=>1}}
            manager.unbindPanel(p,["M1"])
            compare(p.plots.vars,["raw"])
            compare(p.plots.channel_subplot.raw,1)
            p.dropCanvas = {spectrum:true}
            p.fftEdits = {win_secs:3}
            manager.unbindPanel(p,["M1"])
            compare(p.fftEdits.vars,["raw"])
            compare(p.fftEdits.win_secs,3)
            p.dropCanvas = {xy:true,xyConfig:{x_var:"raw",y_var:"M1"}}
            manager.unbindPanel(p,["M1"])
            compare(p.xyEdits,{y_var:""})
            p.dropCanvas = {pose:true,stateData:{pose_objects:[{px:"raw",py:"M1"}]}}
            manager.unbindPanel(p,["M1"])
            compare(p.poseEdits,[{px:"raw",py:""}])
        }
        function test_groups() {
            app.mathRows = [{name:"M1", math:true, virtual:true, expr:"A", inputs:["raw"]},
                            {name:"M2", math:true, virtual:true, capsule:2, expr:"A", inputs:["M1"]}]
            compare(manager.members.map(m => m.name), ["M1"])
            compare(second.members.map(m => m.name), ["M2"])
            second.create([])
            compare(second.draft.name, "M3")
            verify(!manager.draft)
            second.draft = null
            second.shown = false
            app.mathRows = []
        }
        function test_withoutWave() {
            manager.restore({})
            verify(!manager.visible)
            manager.create([])
            compare(manager.titleText,"F(x)")
            verify(manager.hasVisibleKey("M1"))
            tryVerify(() => manager.openRowMenu(0))
            const settings = findChild(manager,"mathSettings")
            verify(!!settings)
            settings.triggered()
            compare(app.action,"edit:")
            manager.closeRowMenu()
            manager.draft = null
            app.mathRows = [{name:"M1", math:true, virtual:true, unit:"V", expr:"A-B", inputs:["x","y"]}]
            app.analysisReady = true
            compare(manager.valueFormatter(app.mathRows[0]), "10 V")
            app.fraction = 0.25
            compare(manager.valueFormatter(app.mathRows[0]), "2.5 V")
            manager.restore({math_hud:{x:123,y:150,collapsed:true,shown:true}})
            compare(manager.snapshot().x,123)
            verify(manager.collapsed)
        }
    }
}
