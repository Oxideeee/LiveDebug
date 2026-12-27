import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: app
    width: 700
    height: 450
    property var mathRows: []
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
