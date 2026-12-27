import QtQuick
import QtTest
import LiveDebug 1.0
Item {
    width:1040
    height:650
    QtObject {
        id:mock
        property var recording:mock
        property var names:["x","z","y"]
        property var analysisSources:names
        property var mathRows:[]
        property var cb
        function markAnalysisDirty(){}
        function identificationRequest(cfg){return cfg}
        function analyzeLab(q,callback){cb=callback;return ""}
    }
    IdentifyView { id:view;anchors.fill:parent;project:mock;initial:({});windowId:"identify-1" }
    TestCase {
        name:"Identification"
        when:windowShown
        function test_roles_and_stale_result(){
            view.change("input","x")
            view.change("input","z")
            view.change("output","y")
            compare(view.channels(),["x","z","y"])
            view.run(false)
            view.chooseModel("grey")
            mock.cb('{"ok":true}')
            compare(view.result,null)
            compare(view.snapshot().config.params.length,2)
            view.change("expr","k*x1-y")
            view.chooseModel("python")
            verify(view.config.code.includes("def step"))
            view.chooseModel("grey")
            compare(view.config.expr,"k*x1-y")
            view.blank()
            compare(view.channels().length,0)
        }
    }
}
