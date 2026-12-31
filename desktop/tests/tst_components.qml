import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    id: host
    width: 800; height: 720
    QtObject {
        id: store
        property var saved: null
        function saveUiConfig(json) {
            saved = JSON.parse(json)
            return JSON.stringify({ok:true, config:saved})
        }
        function setPreferHss(value) {}
    }
    SettingsDialog { id: dialog; backend: store }
    Project.ComponentMenu { id: popup; canArrange: true }
    SignalSpy { id: selectSpy; target: popup; signalName: "selected" }
    SignalSpy { id: arrangeSpy; target: popup; signalName: "arrange" }
    TestCase {
        name: "Components"
        when: windowShown
        property var initial
        function initTestCase() { initial = Theme.config }
        function cleanup() {
            popup.close()
            tryCompare(popup, "visible", false)
            dialog.close()
            Theme.config = initial
            store.saved = null
        }
        function labels() {
            const result = []
            for (let i=0; i<popup.count; i++) {
                const row = popup.itemAt(i)
                if (row.visible && row.height>0) result.push(row.text)
            }
            return result
        }
        function test_defaultsAndSubmenu() {
            popup.open()
            tryCompare(popup,"opened",true)
            compare(labels(),["📈 波形图","＋ 变量胶囊"])
            verify(popup.height < 85)
            popup.itemAt(1).triggered()
            compare(selectSpy.signalArguments[0][0],"hud")
            popup.close()
            tryCompare(popup, "visible", false)
            Theme.applyConfig({add_components:["arrange","reload","unknown"]})
            popup.open()
            tryCompare(popup,"opened",true)
            compare(labels(),["🔄 立即热重载 ELF","📐 窗口分屏整理"])
            verify(!popup.itemAt(0).enabled)
            popup.canReload = true
            verify(popup.itemAt(0).enabled)
            mouseClick(popup.itemAt(1))
            tryCompare(popup.arrangeMenu, "opened", true)
            mouseClick(popup.arrangeMenu.itemAt(0))
            compare(arrangeSpy.signalArguments[0][0],"h")
        }
        function test_applyCancelAndReset() {
            dialog.currentTabIndex = 3
            dialog.open()
            tryCompare(dialog,"opened",true)
            const pose = findChild(dialog.contentItem, "component_pose")
            verify(pose && pose.visible)
            verify(!pose.checked)
            mouseClick(pose)
            verify(dialog.draftComponents.includes("pose"))
            verify(!popup.keys.includes("pose"))
            dialog.reject()
            tryCompare(dialog,"visible",false)
            dialog.open()
            tryCompare(dialog,"opened",true)
            verify(!pose.checked)
            mouseClick(pose)
            verify(dialog.commitDraft())
            compare(store.saved.add_components,["wave","hud","pose"])
            compare(popup.keys,["wave","hud","pose"])
            dialog.loadDraft({})
            compare(dialog.draftComponents,["wave","hud"])
            verify(!pose.checked)
            compare(popup.keys,["wave","hud","pose"])
        }
        function test_allAndEmpty() {
            const all = Theme.componentItems.map(item=>item.key)
            compare(new Set(all).size,25)
            Theme.applyConfig({add_components:all})
            popup.open()
            tryCompare(popup,"opened",true)
            compare(labels().length,25)
            verify(!labels().some(t => t.includes("工程")))
            popup.close()
            tryCompare(popup, "visible", false)
            Theme.applyConfig({add_components:[]})
            compare(popup.keys,[])
        }
    }
}
