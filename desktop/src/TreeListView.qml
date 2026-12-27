import QtQuick

// Fixed-height flattened trees. Keep selection separate from Qt's currentItem,
// which otherwise scrolls back to index zero when a JS array gets replaced.
ListView {
    id: tree
    required property var rows
    required property int rowHeight
    property string resetKey: ""
    property int anchorIndex: -1
    property var sameRow: null
    property bool ready: false
    currentIndex: -1
    keyNavigationEnabled: false
    clip: true

    function installRows() {
        if (!ready) return
        const next = rows
        cancelFlick()
        const stride = rowHeight + spacing
        let offset = Math.max(0, contentY - originY)
        // A member can occur both as a standalone watch and inside its parent.
        // Expanding both copies can move the clicked occurrence by many rows.
        const anchor = anchorIndex >= 0 && model ? model[anchorIndex] : null
        if (anchor && sameRow) {
            const i = next.findIndex(r => sameRow(anchor, r))
            if (i >= 0) offset += (i - anchorIndex) * stride
        }
        model = next
        forceLayout()
        const extent = next.length * stride - spacing
        contentY = originY + Math.max(0, Math.min(offset, extent - height))
    }
    onRowsChanged: installRows()
    onResetKeyChanged: if (ready) positionViewAtBeginning()
    Component.onCompleted: {
        ready = true
        installRows()
    }
}
