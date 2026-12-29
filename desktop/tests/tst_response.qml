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
    ExperimentDiff { id: diff }
    ResponseView { id: view; anchors.fill:parent; project:mock; windowId:"response-1";initial:({}) }
    TuningPanel { id: tune; project:mock; number:1; initial:({}) }
    TestCase {
        name:"Response"
        when:windowShown
        function test_unequalRates() {
            function trace(fs, freq) {
                const points = []
                for (let i=0;i<fs;i++)
                    points.push([i/fs, Math.cos(2*Math.PI*8*i/fs), Math.cos(2*Math.PI*freq*i/fs)])
                return {points}
            }
            const report = diff.comparePair(trace(256,56),trace(64,8),{},false)
            verify(report.waveform.length > 0)
            compare(report.fft.length, 0)
            verify(report.missing.spectrum.includes("采样周期"))
            verify(diff.comparePair(trace(64,8),trace(64,8),{},false).fft.length > 0)
        }
        function test_foldAtBottom() {
            tune.folded = true
            tryCompare(tune,"height",42)
            tune.y = tune.parent.height - tune.height
            tune.folded = false
            tryCompare(tune,"height",310)
            verify(tune.y + tune.height <= tune.parent.height)
            tune.y = 0
        }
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
        function test_spectrum() {
            const make=(id,g)=>({id,shown:false,params:{},label:"E"+id,trigger:id*100,offset:id,metrics:{rise:id,error:0},points:Array.from({length:64},(_,i)=>{
                const v=Math.sin(2*Math.PI*i/8)
                return [(i-16)/64,v,g*v]
            })})
            const a=make(2,2), b=make(1,1)
            view.experiments=[a,b]
            const r=view.command("ld_compare_experiments",{baseline:1,ids:[2]}).experiments[0].comparison
            compare(r.delta.rise,1)
            const summary=view.command("ld_compare_experiments",{baseline:1}).experiments[0].comparison
            compare(summary.delta.rise,1)
            verify(!!summary.missing.curves)
            view.chosen=2
            view.baseId=1
            const popup=findChild(view,"experimentComparison")
            popup.open()
            wait(100)
            verify(!!view.report)
            popup.close()
            wait(200)
            verify(!!r.missing.error)
            compare(r.waveform[16][0],0)
            fuzzyCompare(r.fft[7][3],1,0.00001)
            fuzzyCompare(r.gain[7][3],6.0206,0.0001)
            fuzzyCompare(r.phase[7][3],0,0.0001)
            a.gaps=1
            verify(!!view.reportFor(a,b).missing.spectrum)
            a.points=[]
            verify(!!view.reportFor(a,b).missing.waveform)
            view.experiments=[]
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
