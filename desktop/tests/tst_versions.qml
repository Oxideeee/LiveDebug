import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 1024; height: 680
    QtObject {
        id: host
        property var tuningGroups: [group]
        property var recording: host
        property int slowTick: 0
        property bool collecting: false
        property bool connected: true
        property var names: ["kp","model"]
        property var mathRows: [{name:"model"}]
        function virtualName(n){return false}
        function markAnalysisDirty(){}
        function experimentFor(g){return {id:3,label:"实验 3"}}
        function guiBridgeStatus(){return '{"allow_write":false}'}
        function operations(limit){return '{"items":[],"lost":0}'}
    }
    QtObject {
        id: group
        property int number: 1
        property int addr: 536870912
        property real value: 2
        property bool pending: false
        property string title: "PID"
        property string message: ""
        property var rows: [{name:"kp",dtype:"f32"}]
        property var draft: null
        function resolve(n){return {addr,dtype:"f32"}}
        function current(n){return value}
        function load(v){draft=v}
    }
    ExperimentDesk { id:desk; project:host }
    TestCase {
        name:"Versions"
        when:windowShown
        function test_versions(){
            desk.openGroup(group)
            wait(60)
            const a=desk.command({action:"save",group:1,label:"first"}).version
            compare(a.experiment.id,3)
            group.value=3
            const b=desk.command({action:"save",group:1}).version
            compare(desk.command({action:"compare",id:b.id,baseline:a.id}).rows[0].delta,1)
            desk.command({action:"load",id:a.id,group:1})
            compare(group.draft.kp.value,2)
            let denied=false
            try{desk.command({action:"rollback",id:a.id,group:1})}catch(e){denied=String(e).includes("write_locked")}
            verify(denied)
            group.addr+=4
            denied=false
            try{desk.command({action:"load",id:a.id,group:1})}catch(e){denied=true}
            verify(denied)
            desk.show(1)
            compare(desk.shadow({input:"kp",output:"model"}).yi,1)
            wait(40)
            desk.show(2)
            wait(40)
            desk.close()
        }
    }
}
