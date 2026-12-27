import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Item {
    id: root
    required property var project
    required property string windowId
    required property var initial
    readonly property bool pair: true
    readonly property bool filterMode: false
    readonly property var types: ["linear","polynomial","trig","custom","arx","grey","cpp","python"]
    readonly property var defaults: ({inputs:[],outputs:[],states:[],disturbances:[],weight:"",mask:"",
        condition:"",model:"linear",solver:"lm",degree:2,order:2,delay:1,auto:false,robust:false,trainRatio:0.8,
        start:null,end:null,seconds:12,fs:0,stride:1,params:[],expr:"",code:"",captureIds:[]})
    property var config: Object.assign({},defaults,initial.config)
    property var result: null
    property var drafts: ({})
    property var previous: null
    property var captures: []
    property string status: ""
    property int revision: 0
    property bool busy: false
    property int selected: 0
    readonly property var fit: result?.models[selected] || null
    readonly property bool script: ["cpp","python"].includes(config.model)
    readonly property bool equation: ["custom","grey"].includes(config.model)
    readonly property bool simple: types.indexOf(config.model)<4
    readonly property var choices: Array.from(new Set(project.names.concat(project.analysisSources,project.mathRows.map(r=>r.name))))
    readonly property var roles: ["inputs","states","disturbances","outputs","weight","mask"]
    readonly property var labels: ["输入","已测状态","扰动","输出","权重","有效条件 > 0"]
    function channels() {
        return roles.reduce((a,k)=>a.concat(config[k]),[]).filter(Boolean)
    }
    function snapshot(){ return {config} }
    function reset(cfg){
        revision++
        result=null
        drafts={}
        previous=null
        selected=0
        status=""
        config=Object.assign({},defaults,cfg)
        plot.reset()
    }
    function restore(){ reset(initial.config) }
    function blank(){ reset({}) }
    function configure(patch){
        const next=Object.assign({},config)
        for (const k of Object.keys(defaults))
            if (patch[k]!==undefined) next[k]=patch[k]
        for (const k of ["input","output"])
            if (patch[k]!==undefined) next[k+"s"]=patch[k]?[patch[k]]:[]
        if (!types.includes(next.model) || !["inputs","outputs","states","disturbances","params","captureIds"].every(k=>Array.isArray(next[k])))
            throw Error("模型或变量列表无效")
        revision++
        config=next
        selected=0
        result=null
        status=""
        project.markAnalysisDirty()
    }
    function change(k,v){
        if (k==="input"||k==="output") k+="s"
        const p={}
        p[k]=Array.isArray(config[k]) && typeof v==="string" ? Array.from(new Set(config[k].concat(v))) : v
        configure(p)
    }
    function chooseModel(k){
        if(k===config.model)return
        drafts[config.model]={model:config.model,solver:config.solver,params:config.params,expr:config.expr,code:config.code,robust:config.robust}
        if(drafts[k]){configure(drafts[k]);return}
        const p={model:k,robust:false,solver:"lm",expr:"",params:[],code:""}
        if (k==="grey"||k==="custom"||["cpp","python"].includes(k)){
            p.params=[{name:"k",initial:1}]
            if(k==="grey"){
                p.expr="(k*x1-y)/tau"
                p.params.push({name:"tau",initial:0.1,min:0.0001,log:true})
            }else if(k==="custom")p.expr="k*x1"
            else if(k==="cpp")p.code="void init() {}\nvoid step(const Input& in, Output& out, double dt) {\n    out.y = in.k * in.x1;\n}"
            else p.code="def step(x, t, dt):\n    return x.k * x.x1"
        }
        configure(p)
    }
    function run(exporting){
        if(busy)return
        const q=project.identificationRequest(config)
        if(!config.inputs.length||!config.outputs.length){status="请添加输入和输出";return}
        const seq=revision
        busy=true
        status=""
        const err=project.recording.analyzeLab(JSON.stringify(q),raw=>{
            busy=false
            if(seq!==revision)return
            const data=JSON.parse(raw)
            if(!data.ok){status=data.error;return}
            result=data
            selected=0
            plot.reset()
        })
        if(err){busy=false;status=err}
    }
    function publish(name){
        if(!simple||!fit||!name)throw Error("请先辨识静态模型并填写通道名称")
        return project.publishModel(result.inputs,name,fit.formula)
    }
    function fmt(v){return Number.isFinite(v)?String(+v.toPrecision(5)):"—"}
    component Caption: Label {
        color:Theme.fg
        font.pixelSize:12
        textFormat:Text.PlainText
        wrapMode:Text.Wrap
    }
    component NumberField: ThemedTextField {
        required property string field
        Layout.fillWidth:true
        text:root.config[field]===null?"":String(root.config[field])
        onEditingFinished:{
            const v=text.trim()===""?null:Number(text)
            if(Number.isFinite(v)||v===null && ["start","end"].includes(field))root.change(field,v)
            else {text=String(root.config[field]);root.status="请输入有效数字"}
        }
    }
    ColumnLayout {
        anchors.fill:parent
        anchors.margins:10
        RowLayout {
            PillButton { compact:true; text:setup.visible?"收起配置":"配置"; onClicked:setup.visible=!setup.visible }
            ThemedComboBox {
                Layout.fillWidth:true
                model:["线性回归","多项式 · 含交叉项","谐波 · 弧度","自定义函数","ARX · 离散系统","灰箱 · 微分方程","C++ · WASM","Python · 隔离执行"]
                currentIndex:root.types.indexOf(root.config.model)
                onActivated:i=>root.chooseModel(root.types[i])
            }
            PillButton { compact:true; text:"激励"; onClicked:excitation.open() }
            PillButton { compact:true; text:"模型设置"; onClicked:editor.open() }
            PillButton { compact:true; text:root.busy?"辨识中…":"开始辨识"; variant:"primary";enabled:!root.busy; onClicked:root.run(false) }
            PillButton { compact:true; text:"结果"; onClicked:report.visible=!report.visible }
        }
        SplitView {
            Layout.fillWidth:true
            Layout.fillHeight:true
            handle:Rectangle { implicitWidth:5;color:SplitHandle.hovered?Theme.primary:Theme.grid }
            ScrollView {
                id:setup
                SplitView.preferredWidth:250
                SplitView.minimumWidth:180
                contentWidth:availableWidth
                clip:true
                ColumnLayout {
                    width:setup.availableWidth-12
                    Caption { text:"变量角色";font.bold:true }
                    RowLayout {
                        ThemedComboBox { id:role; model:root.labels; Layout.fillWidth:true }
                        PillButton {
                            compact:true; text:"+ 添加";enabled:source.currentIndex>=0
                            onClicked:root.change(root.roles[role.currentIndex],source.currentText)
                        }
                    }
                    ThemedComboBox { id:source; model:root.choices; Layout.fillWidth:true; popupMinWidth:280 }
                    Repeater {
                        model:root.roles
                        delegate:ColumnLayout {
                            required property string modelData
                            required property int index
                            id:group
                            Layout.fillWidth:true
                            spacing:2
                            Repeater {
                                model:[].concat(root.config[group.modelData]).filter(Boolean)
                                delegate:RowLayout {
                                    required property string modelData
                                    required property int index
                                    Caption {
                                        Layout.fillWidth:true
                                        text:root.labels[group.index]+"  "+(group.index<3?"x"+(1+index+root.roles.slice(0,group.index).reduce((s,k)=>s+root.config[k].length,0))+"  ":"")+modelData
                                    }
                                    PillButton {
                                        compact:true;variant:"ghost";text:"×"
                                        onClicked:root.change(group.modelData,group.index<4?root.config[group.modelData].filter(n=>n!==modelData):"")
                                    }
                                }
                            }
                        }
                    }
                    Caption { text:"数据区间  ·  秒";font.bold:true }
                    RowLayout {
                        NumberField { field:"start";placeholderText:"起点" }
                        NumberField { field:"end";placeholderText:"终点" }
                    }
                    GridLayout {
                        columns:2
                        Caption { text:"最近时长" }
                        NumberField { field:"seconds" }
                        Caption { text:"采样 Hz · 0 自动" }
                        NumberField { field:"fs" }
                        Caption { text:"每 N 点取一" }
                        NumberField { field:"stride" }
                        Caption { text:"训练比例" }
                        NumberField { field:"trainRatio" }
                    }
                    Caption { text:"按时间留出末段验证。滤波、延迟补偿或条件筛选可选用 F(x) 通道。";color:Theme.muted;Layout.fillWidth:true }
                    PillButton {
                        text:"选择黑匣子实验";compact:true
                        onClicked:{
                            root.captures=JSON.parse(root.project.recording.blackboxCommand('{"action":"list"}')).items||[]
                            experiments.open()
                        }
                    }
                    Caption { Layout.fillWidth:true;text:root.config.captureIds.length?"已选择 "+root.config.captureIds.length+" 个实验，使用完整记录":"当前采集 / 回放";color:Theme.primary }
                }
            }
            LabPlot {
                id:plot
                SplitView.fillWidth:true
                result:root.fit
                heat:false
                logAxis:false
                graphs:root.fit?[{title:"实测 / 预测",rows:root.fit.points,cols:[1,2],unit:root.config.captureIds.length>1?"点":"s"},
                    {title:"残差 · 实测 − 预测",rows:root.fit.points,cols:[3],unit:root.config.captureIds.length>1?"点":"s"}]:[]
                Caption {
                    anchors.centerIn:parent
                    width:parent.width*0.88
                    horizontalAlignment:Text.AlignHCenter
                    visible:!root.fit
                    text:root.busy?"正在拟合与验证…":"左侧添加变量，或拖入图表左右两侧\n左侧为输入，右侧为输出"
                    color:Theme.muted
                }
            }
            ScrollView {
                id:report
                SplitView.preferredWidth:245
                SplitView.minimumWidth:155
                contentWidth:availableWidth
                clip:true
                ColumnLayout {
                    width:report.availableWidth-12
                    visible:!!root.fit
                    ThemedComboBox { model:root.result?.outputs||[];Layout.fillWidth:true;currentIndex:root.selected;onActivated:i=>root.selected=i }
                    Caption { text:"验证起点  "+root.fmt(root.fit?.validationStart);color:Theme.muted }
                    GridLayout {
                        columns:3
                        Caption {text:"指标"}
                        Caption {text:"训练"}
                        Caption {text:"验证";color:Theme.primary}
                        Repeater {
                            model:21
                            delegate:Caption {
                                required property int index
                                property int r:Math.floor(index/3)
                                property string keyName:["count","r2","rmse","mae","fit","bias","peak"][r]
                                text:index%3===0?["点数","R²","RMSE","MAE","FIT %","偏差","峰值"][r]:root.fmt(root.fit?.[index%3===1?"training":"validation"][keyName])
                                color:index%3===2?Theme.primary:Theme.fg
                                Layout.fillWidth:true
                            }
                        }
                    }
                    Caption { Layout.fillWidth:true;text:root.fit?.warnings.join("\n")||"";color:Theme.warn }
                    PillButton { compact:true;text:"保留本次对照";onClicked:root.previous={output:root.fit.output,model:root.result.model,rmse:root.fit.validation.rmse} }
                    Caption { Layout.fillWidth:true;text:root.previous?"上次 "+root.previous.model+" · "+root.previous.output+"  RMSE "+root.fmt(root.previous.rmse):"" }
                    Caption { text:"模型参数";font.bold:true }
                    Repeater {
                        model:Object.keys(root.fit?.parameters||{})
                        delegate:Caption { required property string modelData;text:modelData+"   "+root.fmt(root.fit.parameters[modelData]);Layout.fillWidth:true }
                    }
                    Caption { text:root.fit?.formula||"";Layout.fillWidth:true;color:Theme.muted }
                    RowLayout {
                        visible:root.simple
                        ThemedTextField { id:channel;Layout.fillWidth:true;placeholderText:"通道名" }
                        PillButton { text:"生成 F(x)";compact:true;onClicked:{try{const r=root.publish(channel.text);root.status=r.error||"已生成 "+channel.text}catch(e){root.status=String(e)}} }
                    }
                    PillButton {
                        text:"打开影子验证";compact:true
                        visible:root.simple
                        enabled:!!channel.text
                        onClicked:try{root.project.showModelShadow(root.fit.output,channel.text)}catch(e){root.status=String(e)}
                    }
                    RowLayout {
                        ThemedComboBox { id:file;model:Object.keys(root.fit?.files||{});Layout.fillWidth:true }
                        PillButton { text:"导出";compact:true;onClicked:{save.payload=root.fit.files[file.currentText];save.open()} }
                    }
                }
            }
        }
        Caption { Layout.fillWidth:true;text:root.status||plot.readout||"青色为实测，黄色为预测。验证样本不参与拟合。";color:root.status?Theme.warn:Theme.muted }
    }
    ThemedFileDialog {
        id:save
        property string payload:""
        backend:root.project.recording
        title:"导出辨识结果"
        saveMode:true
        defaultName:file.currentText
        defaultSuffix:file.currentText.split(".").pop()||""
        onFileAccepted:p=>root.status=root.project.recording.saveTextFile(p,payload)
    }
    component Sheet: Popup {
        parent:Overlay.overlay
        anchors.centerIn:parent
        modal:true
        focus:true
        width:Math.min(870,parent.width-36)
        height:Math.min(700,parent.height-36)
        padding:18
        background:Rectangle { radius:16;color:Theme.winBg;border.color:Theme.grid }
    }
    Sheet {
        id:experiments
        property var ids:[]
        onOpened:ids=root.config.captureIds.slice()
        contentItem:ColumnLayout {
            Caption { text:"黑匣子实验  ·  空选恢复当前数据。多个静态实验按选择顺序合并，最后一个用于验证。";Layout.fillWidth:true }
            ListView {
                Layout.fillWidth:true;Layout.fillHeight:true;clip:true;model:root.captures
                delegate:PillButton {
                    required property var modelData
                    property int pos:experiments.ids.indexOf(modelData.id)
                    text:(pos>=0?"✓ "+(pos+1)+"   ":"")+new Date(modelData.created_ms).toLocaleString()+"   "+modelData.source+"   "+modelData.frames+" 点"
                    variant:pos>=0?"primary":"tonal"
                    onClicked:experiments.ids=pos>=0?experiments.ids.filter(x=>x!==modelData.id):experiments.ids.concat(modelData.id)
                }
                Caption { anchors.centerIn:parent;visible:!root.captures.length;text:"暂无黑匣子记录" }
            }
            RowLayout {
                PillButton {text:"清空";onClicked:experiments.ids=[]}
                PillButton {text:"取消";onClicked:experiments.close()}
                PillButton {text:"应用";variant:"primary";onClicked:{root.change("captureIds",experiments.ids);experiments.close()}}
            }
        }
    }
    Sheet {
        id:editor
        property string error:""
        onOpened:{
            error=""
            code.text=root.script?root.config.code:root.config.expr
            parameters.text=JSON.stringify(root.config.params,null,2)
            power.text=String(root.config.model==="arx"?root.config.order:root.config.degree)
            lag.text=String(root.config.delay)
            autoOrder.checked=root.config.auto
            solver.currentIndex=solver.keys.indexOf(root.config.solver)
            robust.checked=root.config.robust
        }
        contentItem:ColumnLayout {
            spacing:10
            Caption {text:"模型设置  ·  "+root.config.model;font.pixelSize:17;font.bold:true}
            Caption {Layout.fillWidth:true;text:root.channels().join("   ·   ");color:Theme.primary}
            RowLayout {
                visible:!root.script&&!root.equation
                Caption {text:"阶数";visible:root.config.model!=="linear"}
                ThemedTextField {id:power;visible:root.config.model!=="linear";Layout.preferredWidth:76}
                Caption {text:"延迟点数";visible:root.config.model==="arx"}
                ThemedTextField {id:lag;visible:root.config.model==="arx";Layout.preferredWidth:76}
                ThemedCheckBox {id:autoOrder;text:"以上限自动选阶与延迟";visible:root.config.model==="arx"}
            }
            ThemedComboBox {
                id:solver
                visible:root.simple
                Layout.fillWidth:true
                readonly property var keys:["lm","rls","de","pso"]
                model:["加权 LM · 局部求解","递推最小二乘 · 无约束系数","差分进化 + LM · 需指定上下界","粒子群 + LM · 需指定上下界"]
            }
            ThemedCheckBox {id:robust;text:"鲁棒拟合 · 降低离群点影响";visible:root.simple}
            Caption {
                Layout.fillWidth:true
                text:root.script?"沿用 F(x) 代码接口，x1、x2… 和参数均为输入，单输出 y。初值在下方设置。":
                    root.config.model==="grey"?"填写 dy/dt 右端。y 为状态，x1、x2… 为输入，t 单位秒。首点实测初始化。":
                    root.equation?"填写函数右端，例如 k*sin(x1)+b。x1、x2… 按输入、已测状态、扰动排序。":
                    root.simple?"可留空自动生成系数，首项为常数。多项式包含交叉项，谐波按各输入的正弦、余弦展开。":"ARX 使用训练段选择模型，以实测历史初始化后自由仿真。"
            }
            ScrollView {
                Layout.fillWidth:true;Layout.fillHeight:true;visible:root.script||root.equation;clip:true
                TextArea { id:code;color:Theme.fg;font.family:"monospace";font.pixelSize:15;selectByMouse:true;background:Rectangle{color:Theme.plotBg;radius:8} }
            }
            Caption {visible:root.config.model!=="arx";Layout.fillWidth:true;text:'参数 JSON  ·  [{"name":"k","initial":1,"min":0,"max":10,"fixed":false}]  ·  函数及灰箱可加 log'}
            ScrollView {
                visible:root.config.model!=="arx"
                Layout.fillWidth:true;Layout.fillHeight:!root.script&&!root.equation;Layout.preferredHeight:155;clip:true
                TextArea {id:parameters;color:Theme.fg;font.family:"monospace";selectByMouse:true;background:Rectangle{color:Theme.plotBg;radius:8}}
            }
            Item {visible:root.config.model==="arx";Layout.fillHeight:true}
            RowLayout {
                Caption {text:editor.error;color:Theme.warn;Layout.fillWidth:true}
                PillButton {text:"取消";onClicked:editor.close()}
                PillButton {text:"应用";variant:"primary";onClicked:{
                    try{
                        const patch={solver:solver.keys[solver.currentIndex],params:JSON.parse(parameters.text),robust:robust.checked,auto:autoOrder.checked}
                        if(root.script)patch.code=code.text
                        if(root.equation)patch.expr=code.text
                        if(root.config.model==="arx"){patch.order=Number(power.text);patch.delay=Number(lag.text)}
                        else patch.degree=Number(power.text)
                        root.configure(patch)
                        editor.close()
                    }catch(e){editor.error=String(e)}
                }}
            }
        }
    }
    Sheet {
        id:excitation
        property var preview:null
        property string message:""
        property string verified:""
        readonly property var kinds:["chirp","sine","triangle","square","step"]
        readonly property var fields:["amp","offset","min","max","safe_value","duration_s","rate_hz","f0_hz","f1_hz"]
        readonly property var titles:["幅值","偏置","下限","上限","结束安全值","时长 s","速率 Hz","起始 Hz","截止 Hz"]
        function execute(check,write){
            try{
                const q={kind:kinds[shape.currentIndex],target:target.currentText}
                fields.forEach((key,i)=>{
                    const s=entries.itemAt(i).value.trim()
                    if(!s||!Number.isFinite(Number(s)))throw Error("请检查 "+titles[i])
                    q[key]=Number(s)
                })
                const signature=JSON.stringify(q)
                if(!check&&verified!==signature)throw Error("请先预览当前参数")
                q.preview=check
                q.write=write
                if(write){
                    q.confirm=confirmTarget.text
                    q.context=root.project.aiContext("ld_inject_signal",q)
                }
                const data=JSON.parse(root.project.recording.guiBridgeExperiment(JSON.stringify(q)))
                if(!data.ok)throw Error(data.error)
                if(check){
                    verified=signature
                    preview=data
                    message="预览使用理论时间轴。确认设备限值及安全值后再启动。"
                }else{
                    verified=""
                    confirmTarget.clear()
                    message=(write?"真机":"影子")+"实验已启动 · 参考信号 ai.identify.ref · "+q.duration_s+" 秒后自动结束"
                }
            }catch(e){message=String(e)}
        }
        onOpened:{verified="";preview=null;message="默认影子模式，仅生成参考信号。";confirmTarget.clear()}
        contentItem:ColumnLayout {
            RowLayout {
                Caption {text:"激励实验";font.pixelSize:17;font.bold:true}
                ThemedComboBox {id:shape;model:["线性扫频","正弦","三角波","方波","阶跃"];Layout.fillWidth:true}
                Caption {text:"真机目标"}
                ThemedComboBox {id:target;model:root.project.names;Layout.fillWidth:true}
            }
            GridLayout {
                columns:3
                Repeater {
                    id:entries
                    model:[0.1,0,-1,1,0,5,1000,1,10]
                    delegate:RowLayout {
                        required property int index
                        required property real modelData
                        property alias value:field.text
                        Caption {text:excitation.titles[index]}
                        ThemedTextField {id:field;Layout.fillWidth:true;text:String(modelData)}
                    }
                }
            }
            LabPlot {
                Layout.fillWidth:true;Layout.fillHeight:true
                result:excitation.preview
                heat:false;logAxis:false
                graphs:result?[{title:"理论激励 · s",rows:result.points,cols:[1],unit:"s"}]:[]
            }
            Caption {text:excitation.message;Layout.fillWidth:true;color:Theme.primary}
            RowLayout {
                PillButton { text:"预览";onClicked:excitation.execute(true,false) }
                PillButton { text:"启动影子实验";variant:"primary";onClicked:excitation.execute(false,false) }
                PillButton { text:"急停全部并锁定";variant:"danger";onClicked:{root.project.recording.guiBridgeEmergencyStop();excitation.message="已请求急停全部注入并锁定写入"} }
                Item { Layout.fillWidth:true }
                PillButton { text:"关闭";onClicked:excitation.close() }
            }
            Caption {Layout.fillWidth:true;color:Theme.warn;text:"真机写入会驱动设备。请先确认机械限位和独立急停，解锁 AI 写入并输入目标全名。关闭面板不会提前结束实验。"}
            RowLayout {
                ThemedTextField {id:confirmTarget;placeholderText:"手动输入真机目标全名";Layout.fillWidth:true}
                PillButton {text:"确认写入真机";variant:"danger";enabled:!!confirmTarget.text&&target.currentText===confirmTarget.text&&!!excitation.verified;onClicked:excitation.execute(false,true)}
            }
        }
    }
}
