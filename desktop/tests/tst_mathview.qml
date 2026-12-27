import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: app
    width: 460
    height: 390
    property var mathRows: []
    property var names: ["M1"]
    property bool analysisReady: false
    property int slowTick: 0
    property real fraction: 1
    property var recording: ({at: (i, f) => i === 0 ? f * 10 : NaN})
    property string action: ""
    function numberText(v) { return String(v) }
    function showMath(name, seeds, independent) { if (independent) action = "edit:" + name }
    function showTrigger(name) { action = "trigger:" + name }
    MathView {
        id: manager
        anchors.fill: parent
        project: app
        onPlot: name => app.action = "plot:" + name
    }
    TestCase {
        name: "MathView"
        when: windowShown
        function test_withoutWave() {
            mouseClick(findChild(manager, "addMathChannel"))
            compare(app.action, "edit:")
            app.mathRows = [{name:"M1", unit:"V", expr:"A-B", inputs:["x","y"]}]
            tryVerify(() => !!findChild(manager, "mathReading"))
            const reading = findChild(manager, "mathReading")
            compare(reading.text, "—")
            app.analysisReady = true
            compare(reading.text, "10 V")
            app.fraction = 0.25
            compare(reading.text, "2.5 V")
            for (const op of ["edit", "plot", "trigger"]) {
                mouseClick(findChild(manager, op + "MathChannel"))
                compare(app.action, op + ":M1")
            }
        }
    }
}
