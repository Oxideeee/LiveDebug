import QtQuick
import LiveDebug 1.0

Item {
    id: chart
    required property var result
    required property var graphs
    required property bool logAxis
    required property bool heat
    property real zoom: 1
    property real pan: 0
    property real markA: -1
    property real markB: -1
    property real hover: -1
    property real frequency: 0
    property string readout: ""
    signal locate(real seconds)
    clip: true
    function reset() {
        zoom = 1;
        pan = 0;
        markA = -1;
        markB = -1;
        hover = -1;
        frequency = 0;
        readout = "";
    }
    onGraphsChanged: if (!accelerated) canvas.requestPaint()
    onResultChanged: if (!accelerated) canvas.requestPaint()
    onLogAxisChanged: {
        reset();
        if (!accelerated) canvas.requestPaint();
    }
    onPanChanged: if (!accelerated) canvas.requestPaint()
    onZoomChanged: if (!accelerated) canvas.requestPaint()
    function fmt(x) {
        return Number.isFinite(x) ? String(+x.toPrecision(4)) : "—";
    }
    function axis(rows) {
        const log = logAxis && rows[0][0] > 0;
        const fn = v => log ? Math.log(v) : v;
        const first = fn(rows[0][0]), span = fn(rows[rows.length - 1][0]) - first || 1;
        return {
            u: v => (fn(v) - first) / span,
            v: u => log ? Math.exp(first + span * u) : first + span * u
        };
    }
    readonly property real pw: width - 80
    function pixel(u) {
        return 62 + (u - pan) * zoom * pw;
    }
    function fraction(px) {
        return Math.max(0, Math.min(1, pan + (px - 62) / pw / zoom));
    }
    // Include one neighbour on each side so lines cross the viewport boundary.
    function lowerBound(rows, value) {
        let a = 0, b = rows.length;
        while (a < b) {
            const m = (a + b) >> 1;
            if (rows[m][0] < value)
                a = m + 1;
            else
                b = m;
        }
        return a;
    }
    // The full-data scale stays fixed as the viewport moves.
    readonly property var ranges: graphs.map(g => {
        let lo = g.bars ? 0 : Infinity, hi = -Infinity;
        const rows = g.rows || [], cols = g.cols;
        for (let j = 0; j < rows.length; ++j) {
            const row = rows[j];
            for (let c = 0; c < cols.length; ++c) {
                const value = row[cols[c]];
                if (Number.isFinite(value)) {
                    lo = Math.min(lo, value);
                    hi = Math.max(hi, value);
                }
            }
        }
        if (!Number.isFinite(hi))
            return {lo: 0, hi: 1};
        return hi === lo ? {lo: lo - 0.5, hi: hi + 0.5} : {lo, hi};
    })
    readonly property bool accelerated: !heat && GraphicsInfo.api !== GraphicsInfo.Software
                                       && !graphs.some(g => g.bars)
    Rectangle {
        anchors.fill: parent
        color: Theme.plotBg
        visible: chart.accelerated
        Repeater {
            model: chart.accelerated && chart.result ? chart.graphs.length : 0
            Item {
                id: panel
                required property int index
                readonly property var graph: chart.graphs[index]
                readonly property var bounds: chart.ranges[index]
                readonly property var scaleX: graph?.rows?.length ? chart.axis(graph.rows) : null
                readonly property real areaHeight: height - 43
                width: chart.pw
                height: chart.height / Math.max(1, chart.graphs.length)
                x: 62
                y: index * height
                visible: width >= 30 && height >= 54 && !!scaleX
                Text {
                    text: panel.graph?.title || ""
                    font.pixelSize: 11
                    color: Theme.fg
                }
                Repeater {
                    model: 5
                    Rectangle {
                        required property int index
                        x: Math.round(panel.width * index / 4)
                        y: 21
                        width: 1
                        height: panel.areaHeight
                        color: Theme.glassBorder
                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            y: parent.height + 2
                            font.pixelSize: 11
                            color: Theme.muted
                            text: panel.scaleX ? chart.fmt(panel.scaleX.v(chart.pan + parent.index / (4 * chart.zoom))) : ""
                        }
                    }
                }
                Repeater {
                    model: 3
                    Rectangle {
                        required property int index
                        y: 21 + Math.round(panel.areaHeight * index / 2)
                        width: panel.width
                        height: 1
                        color: Theme.glassBorder
                        Text {
                            width: 55
                            horizontalAlignment: Text.AlignRight
                            fontSizeMode: Text.HorizontalFit
                            minimumPixelSize: 8
                            anchors.right: parent.left
                            anchors.rightMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            font.pixelSize: 11
                            color: Theme.muted
                            text: panel.bounds ? chart.fmt(panel.bounds.hi - (panel.bounds.hi - panel.bounds.lo) * parent.index / 2) : ""
                        }
                    }
                }
                Item {
                    y: 21
                    width: panel.width
                    height: panel.areaHeight
                    clip: true
                    LabCurve {
                        objectName: "labCurve" + panel.index
                        width: 1
                        height: 1
                        x: -chart.pan * panel.width * chart.zoom
                        transform: Scale {
                            xScale: panel.width * chart.zoom
                            yScale: panel.areaHeight
                        }
                        readonly property var inputs: [panel.graph, panel.bounds, chart.logAxis,
                            [Theme.primary, Theme.warn, Theme.ok], Theme.withAlpha(Theme.muted, 0.19)]
                        onInputsChanged: Qt.callLater(refresh)
                        function refresh() {
                            if (panel.graph && panel.bounds)
                                load(panel.graph, panel.bounds.lo, panel.bounds.hi, inputs[2], inputs[3], inputs[4])
                        }
                    }
                }
            }
        }
    }
    Canvas {
        visible: !chart.accelerated
        onVisibleChanged: if (visible) requestPaint()
        id: canvas
        renderStrategy: Canvas.Threaded
        anchors.fill: parent
        // A one-pixel aliased pen uses Qt's fast raster path for dense traces.
        antialiasing: !heat && graphs.every(g => (g.rows?.length || 0) < 512)
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
        onPaint: {
            if (chart.accelerated) return;
            const ctx = getContext("2d");
            ctx.reset();
            ctx.fillStyle = Theme.plotBg;
            ctx.fillRect(0, 0, width, height);
            if (!result || pw < 30 || !graphs.length)
                return;
            ctx.font = "11px sans-serif";
            const stride = height / graphs.length;
            if (stride < 54)
                return;
            function line(x, y, a, b) {
                ctx.beginPath();
                ctx.moveTo(x, y);
                ctx.lineTo(a, b);
                ctx.stroke();
            }
            graphs.forEach((g, i) => {
                const rows = g.rows;
                const top = stride * i + 21, h = stride - 43;
                ctx.fillStyle = Theme.fg;
                ctx.textAlign = "left";
                ctx.fillText(g.title, 62, top - 7);
                if (!rows?.length)
                    return;
                const ax = chart.axis(rows), X = t => pixel(ax.u(t));
                ctx.strokeStyle = Theme.glassBorder;
                ctx.fillStyle = Theme.muted;
                for (let j = 0; j <= 4; j++) {
                    const xx = 62 + pw * j / 4;
                    line(xx, top, xx, top + h);
                    ctx.textAlign = "center";
                    ctx.fillText(fmt(ax.v(pan + j / (4 * zoom))), xx, top + h + 15);
                }
                ctx.textAlign = "right";
                if (heat) {
                    const z = result.power, ts = result.times;
                    let max = -Infinity;
                    for (const row of z)
                        for (const v of row)
                            max = Math.max(max, v);
                    const palette = Array.from({
                        length: 101
                    }, (_, k) => Qt.hsla(0.64 - 0.61 * k / 100, 0.78, 0.10 + 0.55 * k / 100, 1));
                    const xs = rows.map(r => X(r[0]));
                    for (let j = 0; j < ts.length; j++) {
                        const yy = top + h * (1 - (j + 1) / ts.length);
                        for (let k = 0; k < xs.length; k++) {
                            const x = Math.max(62, k ? (xs[k - 1] + xs[k]) / 2 : 62);
                            const right = Math.min(width - 18, k + 1 === xs.length ? width - 18 : (xs[k] + xs[k + 1]) / 2);
                            if (right <= x)
                                continue;
                            ctx.fillStyle = palette[Math.round(Math.max(0, 100 + z[j][k] - max))];
                            ctx.fillRect(x, yy, right - x + 0.5, h / ts.length + 0.5);
                        }
                        if (j % Math.max(1, Math.ceil(ts.length / 6)) === 0) {
                            ctx.fillStyle = Theme.muted;
                            ctx.fillText(fmt(ts[j]) + "s", 57, yy + h / ts.length);
                        }
                        const peak = X(result.peaks[j][1]);
                        if (peak >= 62 && peak <= width - 18) {
                            ctx.fillStyle = Theme.fg;
                            ctx.fillRect(peak, yy + h / ts.length / 2, 2, 2);
                        }
                    }
                    ctx.fillStyle = Theme.muted;
                    ctx.fillText(fmt(max - 100) + " … " + fmt(max) + " dB", width - 18, top - 7);
                    return;
                }
                const {lo, hi} = ranges[i];
                const Y = y => top + h * (hi - y) / (hi - lo);
                for (let j = 0; j <= 2; j++) {
                    const yy = top + h * j / 2;
                    line(62, yy, width - 18, yy);
                    ctx.fillText(fmt(hi - (hi - lo) * j / 2), 56, yy + 4);
                }
                ctx.save();
                ctx.beginPath();
                ctx.rect(62, top, pw, h);
                ctx.clip();
                const first = Math.max(0, lowerBound(rows, ax.v(pan)) - 1);
                const end = Math.min(rows.length, lowerBound(rows, ax.v(pan + 1 / zoom)) + 1);
                const xs = [];
                for (let j = first; j < end; ++j)
                    xs.push(X(rows[j][0]));
                if (g.valid) {
                    ctx.fillStyle = Theme.withAlpha(Theme.muted, 0.19);
                    for (let j = first; j < end;) {
                        if (rows[j][4]) {
                            ++j;
                            continue;
                        }
                        const left = xs[j - first];
                        while (j < end && !rows[j][4])
                            ++j;
                        const right = xs[Math.min(j, end - 1) - first];
                        ctx.fillRect(left, top, Math.max(1, right - left), h);
                    }
                }
                g.cols.forEach((k, j) => {
                    ctx.strokeStyle = [Theme.primary, Theme.warn, Theme.ok][j];
                    ctx.fillStyle = Theme.primary;
                    ctx.lineWidth = canvas.antialiasing ? 1.4 : 1;
                    ctx.beginPath();
                    let active = false;
                    let segments = 0;
                    for (let i = first; i < end; ++i) {
                        const r = rows[i];
                        if (!Number.isFinite(r[k])) {
                            active = false;
                            continue;
                        }
                        const x = xs[i - first], y = Y(r[k]);
                        if (g.bars) {
                            ctx.fillRect(x, y, Math.max(2, pw / rows.length - 1), top + h - y);
                            continue;
                        }
                        if (active)
                            ctx.lineTo(x, y);
                        else
                            ctx.moveTo(x, y);
                        active = true;
                        // Bound the rasterizer's work on dense, self-overlapping strokes.
                        if (++segments === 128) {
                            ctx.stroke();
                            ctx.beginPath();
                            ctx.moveTo(x, y);
                            segments = 0;
                        }
                    }
                    ctx.stroke();
                });
                ctx.restore();
            });
        }
    }
    Repeater {
        model: 3
        Rectangle {
            readonly property real position: index === 0 ? chart.hover : index === 1 ? chart.markA : chart.markB
            required property int index
            x: chart.pixel(position)
            width: 1
            height: chart.height
            visible: position >= chart.pan && position <= chart.pan + 1 / chart.zoom
            color: index === 0 ? Theme.muted : index === 1 ? Theme.warn : Theme.ok
        }
    }
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        property real origin
        property real originalPan
        function inspect(x, y) {
            if (!result || !graphs[0]?.rows?.length)
                return;
            hover = chart.fraction(x);
            const g = graphs[Math.max(0, Math.min(graphs.length - 1, Math.floor(y / height * graphs.length)))];
            if (!g?.rows?.length)
                return;
            const ax = chart.axis(g.rows), v = ax.v(hover);
            let labels = [fmt(v) + " " + g.unit];
            if (g.unit === "Hz")
                frequency = v;
            for (const layer of graphs) {
                const rows = layer.rows;
                if (!rows?.length || layer.unit !== g.unit)
                    continue;
                const a = Math.min(rows.length - 1, lowerBound(rows, v));
                if (heat) {
                    const j = Math.max(0, Math.min(result.times.length - 1, Math.floor((1 - (y - 21) / (height - 43)) * result.times.length)));
                    labels.push(fmt(result.times[j]) + "s", fmt(result.power[j][a]) + " dB");
                } else
                    labels.push(layer.cols.map(k => fmt(rows[a][k])).join(" / "));
            }
            if (markA >= 0 && markB >= 0)
                labels.push("Δ " + fmt(ax.v(markB) - ax.v(markA)) + " " + g.unit);
            readout = labels.join("   ·   ");
        }
        onPressed: m => {
            origin = m.x;
            originalPan = pan;
        }
        onPositionChanged: m => {
            if (pressed)
                pan = Math.max(0, Math.min(1 - 1 / zoom, originalPan - (m.x - origin) / pw / zoom));
            inspect(m.x, m.y);
        }
        onClicked: m => {
            if (Math.abs(m.x - origin) > 4 || !result)
                return;
            if (m.button === Qt.RightButton) {
                chart.reset();
                return;
            }
            if (markA < 0 || markB >= 0) {
                markA = chart.fraction(m.x);
                markB = -1;
            } else
                markB = chart.fraction(m.x);
            inspect(m.x, m.y);
            if (heat) {
                const j = Math.max(0, Math.min(result.times.length - 1, Math.floor((1 - (m.y - 21) / (height - 43)) * result.times.length)));
                chart.locate(result.start + result.times[j]);
            }
        }
        onWheel: w => {
            const delta = w.angleDelta.y || w.pixelDelta.y;
            if (!delta || pw <= 0)
                return;
            const u = chart.fraction(w.x);
            zoom = Math.max(1, Math.min(64, zoom * Math.pow(1.35, delta / 120)));
            pan = Math.max(0, Math.min(1 - 1 / zoom, u - (w.x - 62) / pw / zoom));
            inspect(w.x, w.y);
        }
    }
}
