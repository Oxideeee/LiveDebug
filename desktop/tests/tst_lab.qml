import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 1024
    height: 680
    QtObject {
        id: mock
        property var recording: mock
        property var names: ["x","y"]
        property var analysisSources: names
        property var mathRows: []
        property bool connected: false
        property int channelEpoch: 0
        property bool browsing: false
        property var cb
        function rate(){return 1000}
        function markAnalysisDirty(){}
        function analyzeLab(q,callback){cb=callback;return ""}
    }
    LabView { id:lab; anchors.fill:parent; project:mock; kind:"filter"; windowId:"filter-1";initial:({}) }
    LabPlot {
        id: chart
        width: 730; height: 510
        visible: false
        result: ({})
        graphs: []
        heat: false
        logAxis: false
    }
    TestCase {
        name:"Lab"
        when:windowShown
        function test_dense_navigation(){
            const rows = Array.from({length: 3600}, (_, i) => [i, i === 10 ? 9 : Math.sin(i), null])
            chart.graphs = [{title:"signal", rows, cols:[1,2], unit:"s"}]
            chart.visible = true
            wait(50)
            compare(chart.lowerBound(rows, -1), 0)
            compare(chart.lowerBound(rows, 32.5), 33)
            compare(chart.lowerBound(rows, 3600), rows.length)
            const anchor = chart.fraction(380)
            mouseWheel(chart, 380, 220, 0, 30)
            verify(chart.zoom > 1 && chart.zoom < 1.35)
            fuzzyCompare(chart.fraction(380), anchor, 0.0001)
            verify(chart.readout.length > 0)
            mouseDrag(chart, 380, 220, -50, 0)
            verify(chart.fraction(380) > anchor)
            compare(chart.ranges[0].hi, 9)
            mouseClick(chart, 380, 220, Qt.RightButton)
            compare(chart.zoom, 1)
            compare(chart.pan, 0)
            chart.visible = false
        }
        function test_graph_transforms(){
            chart.graphs = [{title:"amp", rows:[[1,2],[10,null],[100,4]], cols:[1], unit:"Hz"}]
            chart.logAxis = true
            chart.visible = true
            wait(50)
            const curve = findChild(chart, "labCurve0")
            if (chart.accelerated) {
                verify(!!curve)
                verify(curve.uploads > 0)
                const uploads = curve.uploads
                chart.zoom = 2
                chart.pan = 0.25
                wait(50)
                compare(curve.uploads, uploads)
                fuzzyCompare(curve.x, -chart.pw / 2, 0.001)
                chart.graphs = [{title:"amp", rows:[[1,1],[100,2]], cols:[1], unit:"Hz"}]
                tryVerify(() => curve.uploads > uploads)
            }
            fuzzyCompare(chart.axis(chart.graphs[0].rows).v(0.5), 10, 0.001)
            chart.graphs = [{title:"hist", rows:[[1,2]], cols:[1], bars:true}]
            verify(!chart.accelerated)
            chart.logAxis = false
            chart.visible = false
        }
        function test_chain(){
            lab.blank()
            lab.configure({input:"x"})
            lab.addStage("notch")
            lab.addStage("butter")
            lab.move(1,-1)
            compare(lab.config.stages[0].type,"butter")
            lab.stageChange("fc",115)
            compare(lab.snapshot().config.stages[0].fc,115)
            lab.move(0,2)
            compare(lab.config.stages.length,3)
            lab.move(2,0)
            lab.run(false)
            lab.change("input","y")
            mock.cb('{"ok":true,"expr":"A"}')
            verify(!lab.result)
            lab.blank()
            compare(lab.channels().length,0)
        }
        function test_settings(){
            lab.openSettings()
            wait(100)
            keyClick(Qt.Key_Escape)
            wait(120)
        }
        function test_graphs(){
            lab.kind="frequency"
            lab.configure({input:"x",output:"y"})
            lab.result={fs:1000,samples:1000,points:[[10,0,-5,1,true,0,0,0],[20,-3,-12,0.9,true,0,-3,-10]],metrics:{validBins:2}}
            compare(lab.graphs().length,3)
            wait(60)
            lab.result=null
            lab.kind="waterfall"
            lab.result={fs:1000,samples:1000,power:[[-10,1],[-1,-20]],frequencies:[20,40],times:[1,2],peaks:[[1,40,1],[2,20,-1]]}
            wait(60)
            compare(lab.graphs()[0].rows.length,2)
        }
    }
}
