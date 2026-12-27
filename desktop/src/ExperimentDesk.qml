import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Popup {
    id: desk
    required property var project
    property var versions: []
    property var events: []
    property int page: 0
    property string notice: ""
    property var result: null
    property bool busy: false
    property int generation: 0
    property var viewed: null
    readonly property var group: project.tuningGroups[groups.currentIndex]
    readonly property var history: versions.filter(v => v.group === group?.number)
    readonly property var chosen: history[revision.currentIndex]
    readonly property var base: history[baseline.currentIndex - 1]
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(950, parent.width - 32)
    height: Math.min(630, parent.height - 32)
    padding: 18
    focus: true
    background: Rectangle {color: Theme.winBg; border.color: Theme.grid; radius: 16}
    function reset(list) {
        generation++
        result = null
        viewed = null
        versions = Array.isArray(list) ? list.filter(v => v && Array.isArray(v.rows)).slice(0,128) : []
    }
    function openShadow(input,output) {
        const i=source.model.indexOf(input), j=estimated.model.indexOf(output)
        if(i<0||j<0)throw Error("请确认板端输出在采样列表中，并已生成 F(x)")
        source.currentIndex=i
        estimated.currentIndex=j
        show(1)
        attempt(()=>analyze())
    }
    function openGroup(g) {
        groups.currentIndex = project.tuningGroups.indexOf(g)
        show(0)
    }
    function show(i) {
        page = i
        notice = ""
        if (i === 2) refresh()
        open()
    }
    function refresh() {
        const v = JSON.parse(project.recording.operations(500))
        events = v.items
        notice = "本进程最近 " + events.length + " 条  ·  未落盘 " + v.lost
    }
    function attempt(fn) {
        try {notice = ""; fn()} catch(e) {notice = String(e)}
    }
    function capture(g) {
        if (!g || !g.rows.length || g.pending) throw Error("请选择有采样值且未在写入的调参组")
        return g.rows.map(r => {
            const w = g.resolve(r.name), value = g.current(r.name)
            if (!Number.isFinite(value) || r.dtype !== w.dtype) throw Error("采样或类型无效 " + r.name)
            return {name:r.name, dtype:r.dtype, addr:Number(w.addr), value}
        })
    }
    function diff(v, other) {
        const g = project.tuningGroups.find(x => x.number === v.group)
        const refs = other ? other.rows : capture(g)
        return v.rows.map(r => {
            const old = refs.find(x => x.name === r.name && x.dtype === r.dtype && x.addr === r.addr)
            return Object.assign({},r,{reference:old?.value ?? null,delta:old ? r.value-old.value : null})
        })
    }
    function command(a, actor = "MCP") {
        const op = a.action || "list", g = project.tuningGroups.find(x=>x.number===a.group)
        if (op === "list") return {ok:true,versions:versions.filter(v=>!a.group || a.group===v.group)}
        if (op === "save") {
            if (!project.connected && !project.replay) throw Error("请先连接或打开回放")
            if (versions.length >= 128) throw Error("工程最多保存 128 个版本")
            const rows = capture(g)
            const id = Math.max(0,...versions.map(v=>v.id))+1
            const v = {id,group:g.number,title:g.title,label:String(a.label||"版本 "+id).slice(0,80),
                note:String(a.note||"").slice(0,512),time:Date.now(),rows,experiment:project.experimentFor(g.number)}
            versions = [v].concat(versions)
            project.markAnalysisDirty()
            return {ok:true,version:v}
        }
        const v = versions.find(x=>x.id===a.id)
        if (!v) throw Error("版本不存在")
        if (op === "compare") {
            const b = versions.find(x=>x.id===a.baseline && x.group===v.group)
            if (a.baseline && !b) throw Error("请选择同组基准")
            return {ok:true,rows:diff(v,b)}
        }
        if (op === "favorite" || op === "delete") {
            if (op === "delete" && actor !== "桌面") throw Error("仅本地允许删除")
            versions = op === "delete" ? versions.filter(x=>x!==v) : versions.map(x=>x.group===v.group?Object.assign({},x,{favorite:x===v}):x)
            project.markAnalysisDirty()
            return {ok:true}
        }
        if (!g || g.number!==v.group || !["load","rollback"].includes(op)) throw Error("调参组或操作无效")
        const values = Object.create(null), params = Object.create(null)
        const current = capture(g)
        if (v.rows.length !== current.length) throw Error("调参组成员已改变")
        for (const r of v.rows) {
            if (!Number.isFinite(r.value) || !current.some(x=>x.name===r.name && x.addr===r.addr && x.dtype===r.dtype))
                throw Error("版本地址或类型不匹配 " + r.name)
            values[r.name]=r.value
            params[r.name]=r
        }
        if (op === "load") {g.load(params); return {ok:true,draft:true}}
        if (actor==="MCP" && !JSON.parse(project.recording.guiBridgeStatus()).allow_write) throw Error("write_locked")
        return g.submit(values,true,actor,true)
    }
    function shadow(a) {
        const m = project.mathRows.find(x=>x.name===a.output)
        const xi = project.names.indexOf(a.input), yi = project.names.indexOf(a.output)
        if (!m || project.virtualName(a.input) || xi<0 || yi<0 || xi===yi || project.mathRows.some(x=>x.name===a.input))
            throw Error("请选择已采样的板端输出和 F(x) 输出")
        return {kind:"shadow",xi,yi,algorithm:m.algorithm||"",seconds:a.seconds??12,start:a.start,end:a.end}
    }
    function analyze() {
        if (busy) return
        const q = shadow({input:source.currentText,output:estimated.currentText})
        const token = ++generation
        busy=true
        const err=project.recording.analyzeLab(JSON.stringify(q),raw=>{
            busy=false
            if(token!==generation)return
            const data=JSON.parse(raw)
            result=data.ok?data:null
            notice=data.error||""
        })
        if(err){busy=false;throw Error(err)}
    }
    component Btn: PillButton {compact:true;variant:"ghost"}
    component Txt: Text {color:Theme.fg;font.pixelSize:13;elide:Text.ElideRight;textFormat:Text.PlainText}
    contentItem: ColumnLayout {
        spacing: 12
        RowLayout {
            Repeater {
                model:["参数版本","影子验证","操作记录"]
                Btn { required property string modelData; required property int index
                    text:modelData;variant:desk.page===index?"primary":"ghost";onClicked:desk.show(index) }
            }
            Item {Layout.fillWidth:true}
            Btn {text:"关闭";onClicked:desk.close()}
        }
        StackLayout {
            Layout.fillWidth:true;Layout.fillHeight:true;currentIndex:desk.page
            ColumnLayout {
                RowLayout {
                    ThemedComboBox {id:groups;Layout.preferredWidth:180; model:desk.project.tuningGroups.map(g=>g.title)}
                    ThemedTextField {id:label;placeholderText:"版本名称";Layout.fillWidth:true}
                    ThemedTextField {id:note;placeholderText:"实验备注";Layout.fillWidth:true}
                    Btn {text:"保存采样快照";variant:"primary";enabled:!!desk.group
                        onClicked:desk.attempt(()=>{desk.command({action:"save",group:desk.group.number,label:label.text,note:note.text},"桌面");revision.currentIndex=0;baseline.currentIndex=0})}
                }
                RowLayout {
                    Txt {text:"版本"}
                    ThemedComboBox {id:revision;Layout.fillWidth:true;model:desk.history.map(v=>(v.favorite?"★ ":"")+"V"+v.id+"  "+v.label)}
                    Txt {text:"对比"}
                    ThemedComboBox {id:baseline;Layout.fillWidth:true;model:["当前采样"].concat(desk.history.map(v=>"V"+v.id+"  "+v.label))}
                }
                Txt {Layout.fillWidth:true;text:desk.chosen ? new Date(desk.chosen.time).toLocaleString()+"   "+desk.chosen.note+"   "+(desk.chosen.experiment?.label||"") : "先在调参胶囊添加变量，再保存参数版本。版本随工程保存。"}
                Txt {Layout.fillWidth:true;visible:!!desk.chosen?.experiment;text:"关联实验   "+JSON.stringify(desk.chosen?.experiment?.metrics||{})}
                ListView {
                    Layout.fillHeight:true;Layout.fillWidth:true;clip:true
                    model:{
                        const tick=desk.project.slowTick
                        if (!desk.visible || desk.page!==0 || !desk.chosen) return []
                        try{return desk.diff(desk.chosen,desk.base)}catch(e){return desk.chosen.rows}
                    }
                    delegate:RowLayout {
                        required property var modelData
                        width:ListView.view.width;height:36
                        Txt {Layout.fillWidth:true;text:modelData.name}
                        Txt {Layout.fillWidth:true;text:"版本   "+modelData.value}
                        Txt {Layout.fillWidth:true;text:"参考   "+(modelData.reference??"—")}
                        Txt {Layout.fillWidth:true;text:"差值   "+(modelData.delta?.toPrecision(5)??"—");color:Theme.primary}
                    }
                }
                Txt {text:desk.group?.message||"载入草稿不写入。回滚前请先在胶囊解锁。";Layout.fillWidth:true}
                RowLayout {
                    enabled:!!desk.chosen
                    Repeater {
                        model:["favorite","load","delete","rollback"]
                        Btn {required property int index;required property string modelData
                            text:["设为最佳","载入草稿","删除","回滚并读回"][index]
                            onClicked:desk.attempt(()=>{
                                const a={action:modelData,id:desk.chosen.id,group:desk.group.number}
                                if(index>=2){confirm.request=a;confirm.open()}else desk.command(a,"桌面")
                            })}
                    }
                }
            }
            ColumnLayout {
                RowLayout {
                    Txt {text:"板端"}
                    ThemedComboBox {id:source; Layout.fillWidth:true; model:desk.project.names.filter(n=>!desk.project.mathRows.some(m=>m.name===n));onCurrentTextChanged:{desk.result=null;desk.generation++}}
                    Txt {text:"F(x)"}
                    ThemedComboBox {id:estimated;Layout.fillWidth:true;model:desk.project.mathRows.map(m=>m.name);onCurrentTextChanged:{desk.result=null;desk.generation++}}
                    Btn {text:desk.busy?"计算中":"同帧对拍";variant:"primary";enabled:!desk.busy;onClicked:desk.attempt(()=>desk.analyze())}
                    ThemedCheckBox {id:rolling;text:"滚动"}
                }
                Txt {text:"将板端与主机算法绑定到同一批输入。按原始时间戳比较最近 12 秒，不写入目标。";Layout.fillWidth:true}
                LabPlot {Layout.fillWidth:true;Layout.fillHeight:true;result:desk.result;logAxis:false;heat:false
                    graphs:desk.result?[{title:"板端 / 主机",unit:"s",rows:desk.result.points,cols:[1,2]},{title:"主机 − 板端",unit:"s",rows:desk.result.points,cols:[3]}]:[]}
                Txt {Layout.fillWidth:true;text:desk.result?Object.entries(desk.result.metrics).map(([k,v])=>k+" "+v.toPrecision(5)).join("   "):"先在 F(x) 配置并运行影子算法"}
                Txt {text:desk.result?.timing?"算法实例平均往返 "+desk.result.timing.meanUs.toFixed(2)+" µs（含线程调度）":"无 WASM 耗时记录"}
                Timer {running:desk.visible&&desk.page===1&&rolling.checked&&desk.project.collecting;interval:250;repeat:true;onTriggered:desk.attempt(()=>desk.analyze())}
            }
            ColumnLayout {
                Btn {text:"刷新操作记录";onClicked:desk.refresh()}
                ListView {
                    Layout.fillWidth:true;Layout.fillHeight:true;clip:true;model:desk.events
                    delegate:Txt {
                        required property var modelData
                        width:ListView.view.width;wrapMode:Text.WrapAnywhere;bottomPadding:12
                        color:modelData.detail.ok===false?Theme.warn:Theme.fg
                        text:new Date(modelData.time).toLocaleString()+"   "+modelData.actor+"   "+modelData.operation+"\n"+JSON.stringify(modelData.detail)
                    }
                }
            }
        }
        Txt {text:desk.notice;color:Theme.warn;Layout.fillWidth:true}
    }
    Dialog {
        id:confirm
        property var request:({})
        modal:true;anchors.centerIn:parent
        title:(request.action==="delete"?"删除版本 V":"写入并读回版本 V")+request.id+"？"
        standardButtons:Dialog.Ok|Dialog.Cancel
        onAccepted:desk.attempt(()=>desk.command(request,"桌面"))
    }
}
