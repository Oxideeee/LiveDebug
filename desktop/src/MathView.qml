import QtQuick
import LiveDebug 1.0

HudCapsule {
    id: capsule
    required property var project
    property int groupNumber: 1
    property bool shown: false
    readonly property var members: project.mathRows.filter(m => (m.capsule || 1) === groupNumber)
    property var draft: null
    mathMode: true
    titleText: groupNumber === 1 ? "F(x)" : "F(x) " + groupNumber
    visible: shown
    collapsed: false
    z: 52
    backend: project.recording
    watches: draft ? members.concat([draft]) : members
    symbols: []
    live: project.analysisReady
    hardwareConnected: false
    tick: project.slowTick
    formats: []
    typeFormatter: w => w.draft ? "右键设置" : w.expr
    valueFormatter: w => {
        if (w.draft) return "右键设置"
        const i = project.names.indexOf(w.name)
        const v = i < 0 ? NaN : backend.at(i, project.fraction)
        return isFinite(v) ? project.numberText(v) + (w.unit ? " " + w.unit : "") : "—"
    }
    function restore(profile) {
        draft = null
        const cfg = profile.math_hud || {}
        shown = cfg.shown ?? !!members.length
        collapsed = !!cfg.collapsed
        savedX = cfg.x ?? 348
        savedY = cfg.y ?? 44
    }
    function snapshot() {
        return {shown, collapsed, x:savedX, y:savedY}
    }
    function reveal() {
        shown = true
        collapsed = false
    }
    function create(inputs) {
        reveal()
        if (draft) {
            project.showMath("", draft.inputs, capsule, draft.name)
            return
        }
        draft = {name:nextName(), inputs, draft:true, math:true, virtual:true, dtype:"f64", count:1}
    }
    function nextName() {
        let n = 1
        while (project.mathRows.some(m => m.name === "M"+n) || project.analysisSources.includes("M"+n) || project.mathDrafts?.includes("M"+n)) ++n
        return "M"+n
    }
    onHideRequested: shown = false
    onOpenSymbolPalette: create([])
    onMathRequested: w => project.showMath(w.draft ? "" : w.name, w.inputs, capsule, w.draft ? w.name : "")
    onSetTrigger: w => project.showTrigger(w.name)
    onWatchColorPicked: (w, color) => project.editMathStyle(w, {color})
    onVisibilityToggled: w => project.editMathStyle(w, {visible:w.visible === false})
    mathTargets: (project.mathCapsules || []).filter(c => c !== capsule)
    onRemoveRequested: w => project.requestMathRemoval(w.name)
    onTransferRequested: (w, destination, copying) => {
        const err = transferOutput(w, destination, copying)
        if (err) project.notify(err, "warn")
    }
    function transferOutput(w, destination, copying) {
        const lock = project.mathEditError()
        if (lock) return lock
        if (!mathTargets.includes(destination)) return "目标胶囊不存在"
        if (w.draft) {
            if (draft?.name !== w.name || destination.draft) return "请先处理目标胶囊的草稿"
            if (copying) destination.create(w.inputs.slice())
            else {
                destination.draft = draft
                draft = null
            }
        } else {
            const rows = project.analysisConfig.math || []
            const source = rows.find(m => m.name === w.name && (m.capsule || 1) === groupNumber)
            if (!source) return "数学输出不存在"
            const next = Object.assign({}, source, {capsule:destination.groupNumber})
            if (copying) {
                next.name = nextName()
                const err = project.applyAnalysis(Object.assign({}, project.analysisConfig, {math:rows.concat([next])}))
                if (err) return err
            } else project.editMathStyle(source, {capsule:destination.groupNumber})
        }
        destination.reveal()
        return ""
    }
    function dependents(name) {
        const removed = new Set([name])
        const rows = project.mathRows.concat(project.mathCapsules.map(c => c.draft).filter(Boolean))
        for (const input of removed) {
            for (const row of rows) if (row.inputs.includes(input)) removed.add(row.name)
        }
        return Array.from(removed).slice(1)
    }
    function removalPlan(name) {
        const others = dependents(name)
        const names = [name].concat(others)
        const tr = project.analysisConfig.trigger || {}
        const reset = names.includes(tr.source) || (tr.inputs || []).some(n => names.includes(n))
        const warning = (others.length ? "同时删除依赖输出或草稿 " + others.join("、") : "")
                      + (reset ? (others.length ? "，并" : "") + "重置引用该输出的触发设置" : "")
        return {names, reset, warning}
    }
    function removeOutput(name, cascade) {
        const lock = project.mathEditError()
        if (lock) return lock
        if (!project.mathRows.some(m => m.name === name) && !project.mathDrafts.includes(name))
            return "数学输出不存在 · " + name
        const plan = removalPlan(name)
        if (plan.warning && !cascade) return "需要确认级联删除 · " + plan.warning
        const rows = project.analysisConfig.math || []
        const math = rows.filter(m => !plan.names.includes(m.name))
        if (math.length !== rows.length || plan.reset) {
            const config = Object.assign({}, project.analysisConfig, {math})
            if (plan.reset) config.trigger = project.freeTrigger()
            const err = project.applyAnalysis(config)
            if (err) return err
            project.unbindMath(plan.names)
        }
        for (const c of project.mathCapsules)
            if (c.draft && plan.names.includes(c.draft.name)) c.draft = null
        return ""
    }
    function unbindPanel(panel, names) {
        const canvas = panel.dropCanvas
        const vars = panel.bindingsList().filter(n => !names.includes(n))
        if (canvas.wave) {
            const mapping = Object.create(null)
            for (const n of vars) mapping[n] = panel.waveViewItem.paneFor(n)
            panel.plots = {subplot_count:canvas.panes, vars, channel_subplot:mapping}
        } else if (canvas.spectrum) {
            panel.fftEdits = Object.assign({}, panel.fftEdits, {vars})
        } else if (canvas.xy) {
            const edits = Object.assign({}, panel.xyEdits)
            for (const key of ["x_var","y_var"])
                if (names.includes(canvas.xyConfig[key])) edits[key] = ""
            panel.xyEdits = edits
        } else if (canvas.pose) {
            panel.poseEdits = (panel.poseEdits ?? canvas.stateData.pose_objects ?? []).map(obj => {
                const next = Object.assign({}, obj)
                for (const key of project.poseKeys) if (names.includes(next[key])) next[key] = ""
                return next
            })
        }
    }
}
