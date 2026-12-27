import QtQuick

// All mutations go through the same document and scope validation as the UI.
QtObject {
    id: tools
    required property var project
    required property var hud
    required property var defaults
    property var drafts: ({})
    readonly property var config: project.analysisConfig
    readonly property var rows: config.math || []
    function check(ok, message) { if (!ok) throw Error(message) }
    function apply(patch) {
        const busy=project.analysisEditBusy()
        check(!busy,busy)
        const err = project.applyAnalysis(Object.assign({math:[],trigger:defaults},config,patch))
        check(!err,err)
    }
    function groups(math) {
        return math ? project.mathCapsules : [hud].concat(project.extraCapsules.filter(c=>!c.mathMode))
    }
    function group(math,number) {
        const item = groups(math).find(c=>(c.groupNumber || 1)===number)
        check(item,"找不到胶囊 " + number)
        return item
    }
    function list() {
        const describe=math=>groups(math).map(c=>({
            kind:math?"math":"watch", number:c.groupNumber || 1, x:c.savedX, y:c.savedY,
            shown:math?c.shown:(c===hud?project.showHudCapsule:c.visible), collapsed:c.collapsed,
            members:math?c.members.map(r=>r.name):(c===hud?project.hudVarNames:c.members)
        }))
        return describe(false).concat(describe(true))
    }
    function capsule(a) {
        const action=a.action || "list"
        if (action!=="list") {
            check(["watch","math"].includes(a.kind),"需要指定胶囊类型")
            const math=a.kind==="math"
            if (action==="create") {
                check(groups(math).length<32,"同类胶囊最多 32 个")
                project.addCapsule(math,{})
            } else {
                const c=group(math,a.number)
                if (action==="move") {
                    check(Number.isFinite(a.x)&&Number.isFinite(a.y),"需要 x 和 y")
                    c.savedX=Math.max(0,a.x)
                    c.savedY=Math.max(0,a.y)
                } else if (action==="fold") c.collapsed=a.collapsed!==false
                else if (action==="show" || action==="close") {
                    const on=action==="show"
                    if (math) c.shown=on
                    else if (c===hud) project.showHudCapsule=on
                    else c.visible=on
                } else if (!math && action==="assign") {
                    check(Array.isArray(a.names)&&a.names.every(n=>project.watches.some(w=>project.watchName(w)===n)),"只能分配已添加的变量")
                    const members=Array.from(new Set(a.names))
                    if (c===hud) project.hudVarNames=members
                    else c.members=members
                } else throw Error("无效胶囊操作")
            }
            project.markAnalysisDirty()
        }
        return {ok:true,capsules:list()}
    }
    function math(a,preview) {
        const action=preview?"preview":a.action || "list"
        if (action==="list") return {ok:true,math:rows,sources:project.analysisSources}
        const existing=rows.find(r=>r.name===a.name)
        if (action==="delete") {
            check(existing || project.mathDrafts.includes(a.name),"找不到数学通道")
            const deps=project.mathDependents(a.name)
            if (deps.length && a.cascade!==true)
                return {ok:false,error:"删除会影响其他通道或触发器，请确认 cascade",dependencies:deps}
            const error=project.removeMath(a.name,a.cascade===true)
            check(!error,error)
            return {ok:true,math:config.math}
        }
        check(["create","update","duplicate","move","preview"].includes(action),"无效数学操作")
        if (action==="create") check(!existing,"通道已存在")
        else if (!preview) check(existing,"找不到数学通道")
        const row=Object.assign({visible:true,color:"#60efe4",unit:"",capsule:1,inputs:[]},existing,{name:a.name})
        if (action==="duplicate") row.name=a.new_name
        if (action==="move") check(a.capsule!==undefined,"需要目标胶囊")
        check(typeof row.name==="string" && row.name.length && !project.mathDrafts.includes(row.name),"无效名称或与草稿重名")
        check(!project.liveSymbols.some(s=>project.watchName(s)===row.name),"数学通道不能与目标符号重名")
        for (const key of ["inputs","expr","unit","visible","color","capsule"]) {
            if (a[key]===undefined) continue
            check(!row.algorithm || !["inputs","expr"].includes(key),"算法输入请使用 ld_bind_algorithm")
            row[key]=a[key]
        }
        check(typeof row.visible==="boolean" && typeof row.unit==="string" && typeof row.color==="string" && typeof row.expr==="string","无效显示选项或表达式")
        check(Array.isArray(row.inputs) && row.inputs.every(n=>typeof n==="string"),"无效输入")
        const target=group(true,row.capsule)
        const math=existing && action!=="duplicate"?rows.map(r=>r===existing?row:r):rows.concat([row])
        if (preview) {
            const next=Object.assign({},config,{math})
            const err=project.recording.validateScope(JSON.stringify(next),JSON.stringify(project.analysisSources))
            check(!err,err)
            if (!project.connected && !project.replay) return {ok:true,valid:true,samples:0}
            const stats=JSON.parse(project.recording.previewStats(JSON.stringify(next),row.name))
            check(!stats.error,stats.error)
            return Object.assign({ok:true,valid:true},stats)
        }
        apply({math})
        target.reveal()
        return {ok:true,channel:row}
    }
    function trigger(a) {
        const action=a.action || "get"
        if (action==="configure" || action==="rearm" || action==="disable") {
            const tr=Object.assign({},defaults,config.trigger)
            if (action==="configure") {
                for (const k of Object.keys(defaults)) {
                    if (a[k]===undefined) continue
                    check(typeof defaults[k]===typeof a[k] && (k!=="inputs" || Array.isArray(a[k])),"无效触发参数 "+k)
                    tr[k]=a[k]
                }
            } else if (action==="disable") tr.mode="free"
            apply({trigger:tr})
        } else if (action==="force") {
            check(project.collecting && project.triggering && ["armed","auto"].includes(project.triggerState.status),"当前不能强制触发")
            project.recording.scopeState("force")
        } else if (action==="locate") {
            const hits=project.triggerState.hits || []
            check(hits[a.index]!==undefined,"捕获不存在")
            project.locateTrigger(hits[a.index])
        } else check(action==="get","无效触发操作")
        return {ok:true,trigger:project.trigger,state:JSON.parse(project.recording.scopeState(""))}
    }
    function sameValue(a,b) {
        if (a===b) return true
        if (!a || !b || typeof a!=="object" || typeof b!=="object") return false
        const keys=Object.keys(a)
        return keys.length===Object.keys(b).length && keys.every(k=>sameValue(a[k],b[k]))
    }
    function algorithm(cmd,a) {
        const id=a.id
        check(typeof id==="string" && /^[A-Za-z][A-Za-z0-9_]{0,47}$/.test(id) && !(id in Object.prototype),"无效算法 id")
        const active=config.algorithms?.[id]
        const current=drafts[id] || active
        const spec=Object.assign({},current)
        if (cmd==="ld_create_algorithm") check(!current,"算法已存在")
        else check(current,"找不到算法")
        if (cmd==="_algorithm_source") return {ok:true,spec}
        if (cmd==="ld_create_algorithm" || cmd==="ld_update_algorithm") {
            for (const k of ["language","code","inputs","outputs","params"])
                if (a[k]!==undefined) spec[k]=a[k]
            check(["c","cpp"].includes(spec.language) && typeof spec.code==="string" && spec.code.length<=32768,"需要 C/C++ 源码")
            check(Array.isArray(spec.inputs)&&Array.isArray(spec.outputs)&&spec.outputs.length,"需要输入输出声明")
            check(spec.inputs.length<=26 && spec.outputs.length<=32,"最多 26 个输入和 32 个输出")
            check(current || Object.keys(drafts).length<16,"最多保留 16 个草稿")
            spec.params=spec.params || {}
            delete spec.wasm
            delete spec.bindings
        } else if (cmd==="_algorithm_compiled") {
            check(sameValue(a.spec,current),"编译期间源码已更改")
            spec.wasm=a.wasm
        } else if (cmd==="ld_bind_algorithm") {
            check(spec.wasm && Array.isArray(a.bindings) && a.bindings.length===spec.inputs.length &&
                  a.bindings.every(n=>project.analysisSources.includes(n)||rows.some(r=>r.name===n)),"请先编译并按输入顺序绑定同步变量")
            spec.bindings=a.bindings
            spec.capsule=a.capsule || 1
            group(true,spec.capsule)
        } else if (cmd==="ld_set_algorithm_params") {
            check(a.params && Object.keys(a.params).every(k=>Object.keys(spec.params).includes(k)&&Number.isFinite(a.params[k])),"参数未声明或不是数值")
            spec.params=Object.assign({},spec.params,a.params)
            if (active && !drafts[id]) apply({algorithms:Object.assign({},config.algorithms,{[id]:spec})})
        } else if (cmd==="ld_run_algorithm") {
            const action=a.action || "start"
            if (action==="status") return {ok:true,active:!!active,compiled:!!spec.wasm,bindings:spec.bindings,params:spec.params,outputs:spec.outputs,
                errors:JSON.parse(project.recording.scopeState("")).algorithm_errors}
            if (action==="discard") {
                delete drafts[id]
                return {ok:true,active:!!active}
            }
            if (action==="stop") {
                check(active,"算法未运行")
                const algorithms=Object.assign({},config.algorithms)
                delete algorithms[id]
                const removed=rows.filter(r=>r.algorithm===id).map(r=>r.name)
                const tr=project.trigger
                check(!removed.includes(tr.source) && !(tr.inputs || []).some(n=>removed.includes(n)),"请先解绑触发器")
                apply({math:rows.filter(r=>r.algorithm!==id),algorithms})
                project.unbindMath(removed)
            } else {
                check(action==="start" || action==="reset","无效算法操作")
                check(spec.wasm && spec.bindings,"请先编译并绑定")
                check(!active || action==="reset" || a.replace===true,"替换运行中的算法需要 replace=true")
                if (action==="reset") check(active && !drafts[id],"请先应用或丢弃草稿")
                const target=group(true,spec.capsule)
                spec.generation=(active?.generation || 0)+1
                const outputs=spec.outputs.map(o=>{
                    const name=id+"."+o
                    const old=rows.find(r=>r.algorithm===id && r.name===name)
                    return Object.assign({visible:true,color:"#60efe4",unit:""},old,
                        {name,expr:"WASM · "+id,algorithm:id,output:o,inputs:spec.bindings,capsule:spec.capsule})
                })
                const removed=rows.filter(r=>r.algorithm===id && !outputs.some(o=>o.name===r.name)).map(r=>r.name)
                check(!outputs.some(o=>project.mathDrafts.includes(o.name) || project.liveSymbols.some(s=>project.watchName(s)===o.name)),"算法输出重名")
                apply({math:rows.filter(r=>r.algorithm!==id).concat(outputs),algorithms:Object.assign({},config.algorithms,{[id]:spec})})
                if (removed.length) project.unbindMath(removed)
                target.reveal()
                delete drafts[id]
                return {ok:true,active:true,channels:outputs.map(r=>r.name)}
            }
        } else throw Error("未知算法操作")
        if (!(cmd==="ld_set_algorithm_params" && active && !drafts[id])) drafts[id]=spec
        return {ok:true,id,compiled:!!spec.wasm,bindings:spec.bindings,outputs:spec.outputs,params:spec.params}
    }
}
