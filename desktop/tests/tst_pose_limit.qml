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
    property var recording: QtObject {}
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
    function updatePose(objects) { poseEdits = objects }

    PoseDialog { id: editor; projectWindow: host; workspaceStage: host }
    Item { PoseView { id: view; hostPanel: host } }

    TestCase {
        name: "PoseLimit"
        when: windowShown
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
    }
}
