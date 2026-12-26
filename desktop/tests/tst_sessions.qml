import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 960
    height: 680
    HistoryDialog {
        id: history
        backend: QtObject {
            id: mock
            signal historyCsvFinished(string message)
            property var last
            function cwdDir() { return "/tmp" }
            function listDirectory(dir, filters) { return JSON.stringify({dir:dir, parent:"/", places:[], entries:[]}) }
            property var saved
            property bool hold: false
            property var pending
            property bool fail: false
            function saveUiConfig(json) {
                saved = JSON.parse(json)
                return JSON.stringify(fail ? {ok:false,error:"无法保存"} : {ok:true,config:saved})
            }
            function sessionRequest(json, callback) {
                const q = JSON.parse(json)
                last = q
                if (hold) { pending = callback; return }
                const item = {id:"abc", label:"采样", created:1700000000, rows:101, bytes:2000,
                              start:0, end:10, names:["x","y","z"], favorite:false, active:true, recovered:false}
                let result = {ok:true}
                if (fail) result = {ok:false,error:"读取失败"}
                else if (q.op === "list") Object.assign(result, {sessions:[item],used:2000,root:"/tmp"})
                else if (q.op === "page") result.rows = [{index:q.offset,t:q.offset/10,values:[0,null,10]}]
                else if (q.op === "export") result.rows = 6
                else if (q.op === "replay") result.path = "/tmp/replay.csv"
                Qt.callLater(() => callback(JSON.stringify(result)))
            }
        }
    }
    SignalSpy { id: replay; target: history; signalName: "replaySession" }
    SignalSpy { id: changed; target: history; signalName: "sessionSettingsChanged" }
    TestCase {
        name: "Sessions"
        when: windowShown
        property var popup
        property var original
        function field(name) { return findChild(popup, name) }
        function init() {
            original = Theme.config
            mock.saved = null
            mock.fail = false
            mock.hold = false
            changed.clear()
            replay.clear()
            history.openSessions()
            popup = findChild(history, "sessions")
            tryCompare(popup, "opened", true)
            tryCompare(popup, "busy", false)
            compare(popup.current.id, "abc")
        }
        function cleanup() {
            popup.close()
            tryCompare(popup, "visible", false)
            Theme.config = original
        }
        function test_pageAndFavorite() {
            compare(mock.last, {op:"page",id:"abc",offset:0,limit:100})
            field("next").clicked()
            tryCompare(popup, "offset", 100)
            compare(popup.frames[0].index, 100)
            verify(!field("next").enabled)
            field("favorite").clicked()
            compare(mock.last, {op:"favorite",id:"abc",value:true})
            tryCompare(popup, "busy", false)
            verify(popup.recent[0].favorite)
            compare(popup.offset, 100)
            mock.fail = true
            popup.page(0)
            tryCompare(popup, "message", "读取失败")
            compare(popup.offset, 100)
        }
        function test_transfer() {
            field("from").text = "11"
            verify(!field("replay").enabled)
            field("from").text = "1.25"
            field("to").text = "4"
            mouseClick(field("channels").itemAtIndex(1))
            compare(popup.names, ["x","z"])
            field("sessionExport").clicked()
            tryCompare(field("sessionFile"), "opened", true)
            field("sessionFile").close()
            tryCompare(field("sessionFile"), "visible", false)
            field("sessionFile").fileAccepted("/tmp/data.csv")
            compare(mock.last, {op:"export",id:"abc",path:"/tmp/data.csv",from:1.25,to:4,names:["x","z"]})
            tryCompare(popup, "busy", false)
            verify(popup.message.includes("6 帧"))
            mouseClick(field("channels").itemAtIndex(1))
            field("replay").clicked()
            compare(mock.last, {op:"replay",id:"abc",from:1.25,to:4,names:[]})
            tryCompare(replay, "count", 1)
            compare(replay.signalArguments[0][0], "/tmp/replay.csv")
        }
        function test_settings() {
            compare(field("capacity").text, "5")
            compare(field("expiry").text, "30")
            for (const pair of [[0,30],[101,30],[1,-1],[1,3651],[1,0.5],[1,""]]) {
                field("capacity").text = String(pair[0])
                field("expiry").text = String(pair[1])
                popup.saveSettings()
                compare(mock.saved, null)
            }
            field("capacity").text = "0.1"
            field("expiry").text = "0"
            field("cache").checked = false
            mock.fail = true
            popup.saveSettings()
            compare(changed.count, 0)
            compare(popup.message, "无法保存")
            mock.fail = false
            popup.saveSettings()
            compare(changed.count, 1)
            compare(mock.saved, {session_enabled:false, session_gb:0.1, session_days:0})
            compare(Theme.config.session_days, 0)
            compare(Theme.config.session_enabled, false)
        }
        function test_lateReplay() {
            mock.hold = true
            field("replay").clicked()
            popup.close()
            tryCompare(popup, "visible", false)
            mock.hold = false
            history.openSessions()
            tryCompare(popup, "opened", true)
            mock.pending('{"ok":true,"path":"/tmp/old.csv"}')
            compare(replay.count, 0)
            verify(popup.opened)
        }
    }
}
