import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: stage
    width: 700
    height: 680
    QtObject {
        id: backend
        property var analysisSources: ["x","y","z"]
        property var analysisConfig: ({math:[{name:"sum", unit:"V", color:"#abcdef",
            expr:"A+B", inputs:["x","y"], visible:true}], trigger:{source:"x", mode:"auto"}})
        property bool delay: false
        property var callback
        property var recording: backend
        function editorTrial(request,done) {
            if (delay) { callback=done; return }
            const spec=JSON.parse(request).spec
            done(JSON.stringify({spec,values:spec.outputs.map(()=>4)}))
        }
        function validateScope() { return "" }
        property var applied
        property var picked: []
        property bool replay: false
        function pickMathInput(cb) { cb({name:"motor.speed",size:4,dtype:"f32"}, "f32") }
        function applyWithInputs(config,pending) { picked = pending; applied = config; return "" }
        property string failure
        function applyAnalysis(config) { applied = config; return failure }
        function previewAnalysis(config, name) { return name + " = " + config.math[1].expr }
    }
    AnalysisDialog { id: panel; project: backend }

    TestCase {
        name: "Analysis"
        when: windowShown
        function control(name) {
            const item = findChild(panel.contentItem, name)
            verify(!!item, name)
            return item
        }
        function edit(name, value) {
            const field = control(name)
            field.forceActiveFocus()
            field.selectAll()
            for (const ch of value) keyClick(ch)
            compare(field.text, value)
        }
        function cleanup() {
            panel.close()
            tryCompare(panel, "visible", false)
            backend.failure = ""
            backend.applied = null
        }
        function test_independentInput() {
            const old = backend.analysisConfig
            backend.analysisSources = []
            backend.analysisConfig = {}
            panel.editMath("", [], 2, "M3")
            tryCompare(panel,"opened",true)
            mouseClick(control("inputs"))
            compare(panel.channel.inputs, ["motor.speed"])
            compare(backend.picked.length,0)
            mouseClick(control("cancel"))
            tryCompare(panel,"visible",false)
            compare(backend.picked.length,0)
            panel.editMath("", [], 2, "M3")
            tryCompare(panel,"opened",true)
            mouseClick(control("inputs"))
            mouseClick(control("apply"))
            compare(backend.picked[0].dtype,"f32")
            compare(backend.applied.math[0].capsule,2)
            compare(backend.applied.math[0].name,"M3")
            backend.analysisConfig = old
            backend.analysisSources = ["x","y","z"]
        }
        function test_codeLanguages() {
            panel.editMath("",["x"])
            tryCompare(panel,"opened",true)
            const selector=control("template")
            const n=panel.templates.length
            selector.activated(n+1)
            verify(control("program").visible)
            verify(panel.source.includes("in->A"))
            selector.activated(n+2)
            verify(panel.source.includes("in.A"))
            selector.activated(n+3)
            verify(panel.source.includes("x.A"))
            const area=control("program")
            area.forceActiveFocus()
            area.selectAll()
            keyClick("z")
            compare(panel.source,"z")
            selector.activated(n+1)
            verify(panel.source.includes("in->A"))
            selector.activated(n+3)
            compare(area.text,"z")
            panel.sample="1,2"
            panel.submit(true)
            verify(!!panel.error)
            panel.sample="2"
            panel.submit(true)
            verify(panel.preview.includes("value = 4"))
            verify(!backend.applied)
            panel.submit(false)
            compare(backend.applied.algorithms.fx1.code,"z")
            compare(backend.applied.math[1].output,"value")
        }
        function test_sharedCode() {
            const previous=backend.analysisConfig
            backend.analysisConfig={math:["p","i"].map(o=>({name:o,output:o,algorithm:"pid",inputs:["x"],expr:"WASM · pid"})),
                algorithms:{pid:{language:"cpp",code:"existing",inputs:["angle"],outputs:["p","i"],params:{gain:5}}}}
            panel.editMath("p",[])
            tryCompare(panel,"opened",true)
            compare(panel.source,"existing")
            compare(panel.inputFields,["angle"])
            compare(panel.sharedRows,["p","i"])
            panel.toggleInput("y")
            panel.submit(false)
            compare(backend.applied.math[1].inputs,["x","y"])
            compare(backend.applied.algorithms.pid.params.gain,5)
            backend.analysisConfig=previous
        }
        function test_cancelCode() {
            panel.editMath("",["x"])
            tryCompare(panel,"opened",true)
            panel.choose(panel.templates.length+3)
            backend.delay=true
            panel.submit(false)
            verify(panel.busy)
            panel.close()
            tryCompare(panel,"visible",false)
            backend.callback('{"error":"late"}')
            verify(!backend.applied)
            verify(!panel.busy)
            backend.delay=false
        }
        function test_custom() {
            panel.editMath("", ["x","y"])
            tryCompare(panel, "opened", true)
            control("template").activated(1)
            compare(panel.channel.expr,"A-B")
            verify(!control("code").visible)
            control("template").activated(panel.templates.length)
            const code = control("code")
            verify(code.visible)
            code.forceActiveFocus()
            code.text = "A +\n B"
            mouseClick(control("apply"))
            compare(backend.applied.math[1].expr, "A +\n B")
            compare(backend.applied.trigger.source,"x")
        }
        function test_math() {
            panel.editMath("", ["x","y"])
            tryCompare(panel, "opened", true)
            compare(panel.channel.inputs, ["x","y"])
            edit("name", "delta")
            control("template").activated(0)
            mouseClick(control("preview"))
            compare(panel.preview, "delta = wrap180(A-B)")
            verify(!backend.applied)
            verify(panel.sources.includes("sum"))
            verify(!panel.sources.includes("delta"))
            mouseClick(control("inputs"))
            const popup = control("choices")
            tryCompare(popup, "opened", true)
            const list = popup.contentItem
            tryVerify(() => !!list.itemAtIndex(3))
            mouseClick(list.itemAtIndex(3))
            keyClick(Qt.Key_Escape)
            compare(panel.channel.inputs, ["x","y","sum"])
            verify(!panel.preview)
            backend.failure = "公式无效"
            mouseClick(control("apply"))
            compare(panel.error, backend.failure)
            verify(panel.opened)
            backend.failure = ""
            mouseClick(control("apply"))
            compare(backend.applied.math[1].name, "delta")
            tryCompare(panel, "visible", false)
        }
        function test_cancel() {
            panel.editMath("sum", [])
            tryCompare(panel, "opened", true)
            edit("unit", "mv")
            mouseClick(control("cancel"))
            tryCompare(panel, "visible", false)
            verify(!backend.applied)
            panel.open()
            tryCompare(panel, "opened", true)
            compare(panel.channel.unit, "V")
            compare(panel.channel.name, "sum")
        }
        function test_trigger() {
            panel.editTrigger("")
            tryCompare(panel, "opened", true)
            compare(panel.trigger.source, "x")
            verify(!panel.handleDrag(stage, Qt.point(0,0), "sum", true))
            verify(panel.handleDrag(stage, Qt.point(300,300), "sum", true))
            control("mode").activated(3)
            control("kind").activated(3)
            edit("low", "-2")
            edit("holdoff", "0.025")
            mouseClick(control("apply"))
            const t = backend.applied.trigger
            compare(t.source, "sum")
            compare(t.mode, "single")
            compare(t.kind, "enter")
            compare(t.low, -2)
            compare(t.level, 5)
            compare(t.holdoff, 0.025)
            compare(backend.analysisConfig.trigger.source, "x")
        }
        function test_rename() {
            panel.editMath("", ["sum"])
            tryCompare(panel, "opened", true)
            panel.select(0, false)
            edit("name", "total")
            mouseClick(control("apply"))
            compare(backend.applied.math[1].inputs, ["total"])
        }
        function test_manyInputsCodePane() {
            const oldWidth=panel.width, oldHeight=panel.height
            const inputs=Array.from({length:12},(_,i)=>"imu.sensor_"+i)
            panel.width=1050
            panel.height=650
            panel.editMath("",inputs)
            tryCompare(panel,"opened",true)
            panel.choose(panel.templates.length+2)
            const pane=control("sourcePane")
            const settings=control("scroll")
            tryVerify(()=>pane.visible && pane.height>320 && settings.visible)
            const h=pane.height, w=pane.width
            tryVerify(()=>settings.contentHeight>settings.height)
            settings.contentItem.contentY=settings.contentHeight-settings.height
            compare(pane.height,h)
            control("toggleSettings").clicked()
            tryVerify(()=>!settings.visible && pane.width>w)
            panel.width=620
            tryVerify(()=>pane.visible && !settings.visible)
            control("toggleSettings").clicked()
            tryVerify(()=>settings.visible && !pane.visible)
            control("toggleSettings").clicked()
            tryVerify(()=>pane.visible && control("apply").visible)
            panel.close()
            tryCompare(panel,"visible",false)
            panel.width=oldWidth
            panel.height=oldHeight
        }
        function test_smallWindow() {
            panel.height = 320
            panel.width = 360
            const inputs = Array.from({length:16}, (_, i) => "sensor" + i)
            panel.editMath("", inputs)
            tryCompare(panel, "opened", true)
            const scroll = control("scroll")
            tryVerify(() => scroll.contentHeight > scroll.height)
            verify(control("apply").visible)
            mouseClick(control("cancel"))
            tryCompare(panel, "visible", false)
            panel.width = 600
            panel.height = 610
        }
        function test_invalidNumber() {
            panel.editTrigger("x")
            tryCompare(panel, "opened", true)
            edit("dwell", "-")
            mouseClick(control("apply"))
            verify(!backend.applied)
            verify(!!panel.error)
            edit("dwell", "0.01")
            mouseClick(control("apply"))
            compare(backend.applied.trigger.dwell, 0.01)
        }
        function test_expression() {
            panel.editTrigger("y")
            tryCompare(panel, "opened", true)
            compare(panel.trigger.source, "y")
            control("kind").activated(8)
            for (const s of ["x","sum","x"]) panel.handleDrag(stage, Qt.point(300,300), s, true)
            mouseClick(control("apply"))
            compare(backend.applied.trigger.inputs, ["x","sum"])
            compare(backend.applied.trigger.expr, "abs(A)>5")
        }
    }
}
