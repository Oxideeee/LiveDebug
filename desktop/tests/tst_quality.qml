import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 900
    height: 680
    HistoryDialog {
        id: history
        backend: QtObject {
            signal historyCsvFinished(string message)
            function historySummary() { return '{"exportable":false,"rows":0,"columns":[]}' }
        }
    }
    SignalSpy { id: seek; target: history; signalName: "locate" }
    TestCase {
        name: "SamplingQuality"
        when: windowShown
        function test_event_navigation() {
            const a = {kind:"overflow", from:0.7, to:0.8, count:3, source:"host"}
            const b = {kind:"late", from:1, to:1.01, count:null, source:"host"}
            const c = {kind:"late", from:1.6, to:1.7, count:null, source:"host"}
            history.quality = {source:"host", events:[a,b], period_ms:1,
                interval_stats:{min_ms:0.5, max_ms:10, mean_ms:1, max_change_ms:9.5}}
            history.open()
            tryCompare(history, "opened", true)
            verify(findChild(history, "intervalStats").text.includes("9.500"))
            verify(history.describe(history.selectedEvent).includes("未知"))
            history.moveEvent(-1)
            verify(history.describe(history.selectedEvent).includes("丢帧 3"))
            history.quality = {source:"host", events:[b,c]}
            compare(history.selectedEvent.to, 0.8)
            history.moveEvent(1)
            compare(history.selectedEvent.to, 1.01)
            findChild(history, "locateEvent").clicked()
            compare(seek.count, 1)
            compare(seek.signalArguments[0][0], 1.01)
            history.quality = ({})
            compare(history.pinnedEvent, null)
            tryCompare(history, "visible", false)
        }
    }
}
