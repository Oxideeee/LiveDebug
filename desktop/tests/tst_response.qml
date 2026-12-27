import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 980
    height: 640
    QtObject {
        id: mock
        property var names: ["target","feedback","kp"]
        property var analysisSources: names
        property var mathRows: []
        property var watches: [{name:"kp",dtype:"f32"}]
        property var recording: mock
        property int slowTick: 0
        property int channelEpoch: 0
        property bool isHardware: false
        property bool connected: false
        property bool browsing: false
        function at(i,f) { return 3 }
        function watchName(w) { return w.name }
        function markAnalysisDirty() {}
    }
    ResponseView { id: view; anchors.fill:parent; project:mock; windowId:"response-1";initial:({}) }
    TuningPanel { id: tune; project:mock; number:1; initial:({}) }
    TestCase {
        name:"Response"
        when:windowShown
        function test_tuning() {
            const row={name:"kp",min:0,max:10,step:0.1,delta:1,hz:1000}
            tune.configure("PID",[row])
            verify(!tune.unlocked)
            compare(tune.rows[0].hz,1000)
            let rejected=false
            try{tune.configure("PID",[Object.assign({},row,{hz:1001})])}catch(e){rejected=true}
            verify(rejected)
            tune.load({kp:{value:5}})
            compare(tune.drafts.kp,5)
            verify(!tune.unlocked)
            let denied=false
            try{tune.submit({kp:4},false)}catch(e){denied=true}
            verify(denied)
            tune.editRow(mock.watches[0],"f32")
            wait(80)
        }
        function test_comparison() {
            view.configure({target:"target",feedback:"feedback"})
            view.experiments=[1,2].map(n=>({id:n,label:"E"+n,shown:true,pinned:false,offset:0,from:0,to:10,config:view.config,params:{},metrics:{rise:n},points:[[-1,0,0],[0,10,0],[1,10,10]]}))
            view.chosen=2
            view.baseId=1
            compare(view.delta(view.selected,view.reference).rise,100)
            view.command("ld_manage_experiments",{action:"edit",id:1,pinned:true})
            verify(view.snapshot().experiments[0].pinned)
            wait(80)
        }
    }
}
