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
    onGraphsChanged: canvas.requestPaint()
    onResultChanged: canvas.requestPaint()
    onLogAxisChanged: {
        reset();
        canvas.requestPaint();
    }
    onPanChanged: canvas.requestPaint()
    onZoomChanged: canvas.requestPaint()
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
    Canvas {
        id: canvas
        anchors.fill: parent
        antialiasing: true
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
        onPaint: {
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
                let lo = Infinity, hi = -Infinity;
                for (const p of rows)
                    for (const k of g.cols)
                        if (Number.isFinite(p[k])) {
                            lo = Math.min(lo, p[k]);
                            hi = Math.max(hi, p[k]);
                        }
                if (g.bars)
                    lo = 0;
                if (!Number.isFinite(hi)) {
                    lo = 0;
                    hi = 1;
                }
                if (hi === lo) {
                    hi += 0.5;
                    lo -= 0.5;
                }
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
                if (g.valid) {
                    ctx.fillStyle = Theme.withAlpha(Theme.muted, 0.19);
                    rows.forEach((r, j) => {
                        if (!r[4])
                            ctx.fillRect(X(r[0]), top, Math.max(1, X(rows[j + 1]?.[0] ?? r[0]) - X(r[0])), h);
                    });
                }
                g.cols.forEach((k, j) => {
                    ctx.strokeStyle = [Theme.primary, Theme.warn, Theme.ok][j];
                    ctx.fillStyle = Theme.primary;
                    ctx.lineWidth = 1.4;
                    ctx.beginPath();
                    let active = false;
                    for (const r of rows) {
                        if (!Number.isFinite(r[k])) {
                            active = false;
                            continue;
                        }
                        const x = X(r[0]), y = Y(r[k]);
                        if (g.bars) {
                            ctx.fillRect(x, y, Math.max(2, pw / rows.length - 1), top + h - y);
                            continue;
                        }
                        if (active)
                            ctx.lineTo(x, y);
                        else
                            ctx.moveTo(x, y);
                        active = true;
                    }
                    ctx.stroke();
                });
                ctx.restore();
            });
        }
    }
    Repeater {
        model: [chart.hover, chart.markA, chart.markB]
        Rectangle {
            required property real modelData
            required property int index
            x: chart.pixel(modelData)
            width: 1
            height: chart.height
            visible: modelData >= chart.pan && modelData <= chart.pan + 1 / chart.zoom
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
                let a = 0, b = rows.length - 1;
                while (a < b) {
                    const m = (a + b) >> 1;
                    if (rows[m][0] < v)
                        a = m + 1;
                    else
                        b = m;
                }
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
            const u = chart.fraction(w.x);
            zoom = Math.max(1, Math.min(64, zoom * (w.angleDelta.y > 0 ? 1.35 : 1 / 1.35)));
            pan = Math.max(0, Math.min(1 - 1 / zoom, u - (w.x - 62) / pw / zoom));
        }
    }
}
