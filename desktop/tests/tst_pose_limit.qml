import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: host
    width: 720
    height: 680
    property Item projectWindow: host
    property Item workspaceStage: host
    property Item dropCanvas: host
    property var paletteDialog: null
    property var poseEditor: editor
    property var recording: QtObject { function retainTrail(s) {} }
    property var watches: []
    property var names: ["att[0]", "att[1]", "att[2]", "att[3]"]
    property var currentMeshes: ({})
    property var stateData: ({})
    property var poseEdits: []
    property bool live: true
    property bool pose: false
    property int index: 0
    property int tick: 0
    property real fraction: 0
    function storeCamera() {}
    function updatePose(objects) { poseEdits = objects }

    PoseDialog { id: editor; projectWindow: host; workspaceStage: host }
    Item { PoseView { id: view; hostPanel: host } }

    TestCase {
        name: "PoseLimit"
        when: windowShown
        function init() {
            host.poseEdits = []
            editor.objects = []
            editor.slot = 0
            view.poseSlot = 0
        }
        function test_removeFollowAndLegacyModes() {
            host.updatePose([{}, {mode:"旋转矩阵 (9 个 f32)"}, {mode:"4×4 齐次矩阵 HTM (16 个 f32)",trail:"0"}, {}])
            const remove = findChild(view.drawer,"removePoseObject")
            const mode = findChild(view.drawer,"poseMode")
            view.viewport.follow = 2
            view.viewport.rotateWith = true
            remove.clicked()
            compare(view.viewport.follow, 1)
            compare(mode.currentIndex, 4)
            view.poseSlot = 1
            compare(mode.currentIndex, 5)
            compare(view.viewport.bindings[1].trail, 0)
            remove.clicked()
            compare(view.viewport.follow, -1)
            verify(!view.viewport.rotateWith)
        }
        function test_thirtiethObject() {
            const dialogAdd = findChild(editor.contentItem, "addPoseObject")
            const drawerAdd = findChild(view.drawer, "addPoseObject")
            for (let i = 0; i < 30; ++i) {
                verify(dialogAdd.enabled)
                verify(drawerAdd.enabled)
                dialogAdd.clicked()
                drawerAdd.clicked()
            }
            compare(editor.objects.length, 30)
            compare(editor.slot, 29)
            compare(view.poseSlot, 29)
            compare(view.viewport.bindings.length, 30)
            verify(!dialogAdd.enabled)
            verify(!drawerAdd.enabled)
            editor.edit("q", "att")
            host.updatePose(editor.objects)
            compare(view.viewport.bindings[29].indices, [0, 1, 2, 3])
            host.updatePose(editor.objects.concat([{}]))
            compare(view.viewport.bindings.length, 30)
        }

        function test_longTrailInBothEditors() {
            editor.objects = [{mode:"齐次矩阵 (4×4)", trail:"60"}]
            const dialogSpin = findChild(editor.contentItem, "dialogTrailSpin")
            dialogSpin.stepBy(3540.25)
            compare(editor.objects[0].trail, "3600.25")
            host.updatePose(editor.objects)
            const drawerSpin = findChild(view.drawer, "poseTrailSpin")
            compare(drawerSpin.value, 3600.25)
            compare(view.viewport.trailSeconds, 3600.25)
            drawerSpin.stepBy(123)
            compare(view.viewport.trailSeconds, 3723.25)
            drawerSpin.stepBy(-5000)
            compare(view.viewport.trailSeconds, 0)
        }

        function test_switchObjectUpdatesSizeAndTrail() {
            host.updatePose([
                {mode: "齐次矩阵 (4×4)", model: "正方体", fill: "实心", size: "0.5", trail: "1.0"},
                {mode: "齐次矩阵 (4×4)", model: "球", fill: "实心", size: "1.2", trail: "3.5"}
            ])
            view.poseSlot = 0
            const sizeSpin = findChild(view.drawer, "poseSizeSpin")
            const trailSpin = findChild(view.drawer, "poseTrailSpin")
            verify(!!sizeSpin)
            verify(!!trailSpin)
            compare(sizeSpin.value, 0.5)
            compare(trailSpin.value, 1.0)

            // Edit object 1 via stepBy (must not break binding to poseCurObj)
            sizeSpin.stepBy(-0.48)
            trailSpin.stepBy(1.5)
            fuzzyCompare(sizeSpin.value, 0.02, 1e-6)
            fuzzyCompare(trailSpin.value, 2.5, 1e-6)
            fuzzyCompare(Number(host.poseEdits[0].size), 0.02, 1e-6)
            fuzzyCompare(Number(host.poseEdits[0].trail), 2.5, 1e-6)

            // Switch to object 2 -> spinboxes must reflect object 2's values
            view.poseSlot = 1
            fuzzyCompare(sizeSpin.value, 1.2, 1e-6)
            fuzzyCompare(trailSpin.value, 3.5, 1e-6)

            // Switch back to object 1 -> spinboxes must restore object 1's edited values
            view.poseSlot = 0
            fuzzyCompare(sizeSpin.value, 0.02, 1e-6)
            fuzzyCompare(trailSpin.value, 2.5, 1e-6)
        }
    }
}
