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
        let n = 1
        while (project.mathRows.some(m => m.name === "M"+n) || project.analysisSources.includes("M"+n) || project.mathDrafts?.includes("M"+n)) ++n
        draft = {name:"M"+n, inputs, draft:true, math:true, virtual:true, dtype:"f64", count:1}
    }
    onHideRequested: shown = false
    onOpenSymbolPalette: create([])
    onMathRequested: w => project.showMath(w.draft ? "" : w.name, w.inputs, capsule, w.draft ? w.name : "")
    onSetTrigger: w => project.showTrigger(w.name)
    onWatchColorPicked: (w, color) => project.editMathStyle(w, {color})
    onVisibilityToggled: w => project.editMathStyle(w, {visible:w.visible === false})
    onRemoveRequested: w => {
        if (w.draft) { draft = null; return }
        const config = Object.assign({}, project.analysisConfig, {math:project.analysisConfig.math.filter(m => m.name !== w.name)})
        const err = project.applyAnalysis(config)
        if (err) project.notify(err, "warn")
    }
}
