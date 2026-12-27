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
    TestCase {
        name:"Lab"
        when:windowShown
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
