import QtQuick
import LiveDebug 1.0

Canvas {
    id: plot
    required property var rows
    required property var selected
    required property bool normalized
    required property bool annotations
    clip: true
    antialiasing: true
    onRowsChanged: requestPaint()
    onSelectedChanged: requestPaint()
    onNormalizedChanged: requestPaint()
    onAnnotationsChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()
    function colorAt(i) {
        return Qt.hsla((0.49 + i * 0.618) % 1, 0.72, Theme.isDark ? 0.68 : 0.38, 1);
    }
    onPaint: {
        const ctx = getContext("2d");
        ctx.reset();
        ctx.fillStyle = Theme.plotBg;
        ctx.fillRect(0, 0, width, height);
        const w = width - 78, h = height - 56;
        if (w < 60 || h < 20)
            return;
        const value = (e, v) => normalized ? (v - e.from) / (e.to - e.from) : v;
        let left = 0, right = 0, lo = Infinity, hi = -Infinity;
        for (const e of rows)
            if (e.shown)
                for (const p of e.points) {
                    left = Math.min(left, p[0] + e.offset);
                    right = Math.max(right, p[0] + e.offset);
                    lo = Math.min(lo, value(e, p[1]), value(e, p[2]));
                    hi = Math.max(hi, value(e, p[1]), value(e, p[2]));
                }
        ctx.font = "12px sans-serif";
        ctx.fillStyle = Theme.muted;
        if (!(right > left && hi > lo)) {
            ctx.textAlign = "center";
            ctx.fillText("选择目标与反馈通道，捕获阶跃或截取历史记录", width / 2, height / 2);
            return;
        }
        const pad = (hi - lo) * 0.08;
        lo -= pad;
        hi += pad;
        const X = t => 56 + (t - left) * w / (right - left), Y = v => 22 + (hi - v) * h / (hi - lo);
        function line(x, y, a, b) {
            ctx.beginPath();
            ctx.moveTo(x, y);
            ctx.lineTo(a, b);
            ctx.stroke();
        }
        ctx.strokeStyle = Theme.glassBorder;
        for (let i = 0; i <= 4; i++) {
            const x = 56 + w * i / 4, y = 22 + h * i / 4;
            line(x, 22, x, 22 + h);
            line(56, y, 56 + w, y);
            ctx.textAlign = "right";
            ctx.fillText(String(+(hi - (hi - lo) * i / 4).toPrecision(4)), 51, y + 4);
            ctx.textAlign = "center";
            ctx.fillText(+(left + (right - left) * i / 4).toFixed(3) + "s", x, 41 + h);
        }
        ctx.textAlign = "left";
        ctx.fillText("目标 · 虚线     反馈 · 实线", 56, 14);
        rows.forEach((e, i) => {
            if (!e.shown)
                return;
            const color = colorAt(i);
            ctx.strokeStyle = color;
            const x = t => X(t + e.offset), y = v => Y(value(e, v));
            if (annotations && e === selected) {
                const d = Math.abs(e.to - e.from) * e.config.band;
                ctx.fillStyle = Theme.withAlpha(color, 0.14);
                ctx.fillRect(x(0), y(e.to - d), x(e.end - e.trigger) - x(0), y(e.to + d) - y(e.to - d));
                const m = e.metrics;
                ctx.fillStyle = color;
                for (const [name, t] of [["峰值", m.peakTime], ["调节", m.settling], ["10%", m.delay], ["90%", m.rise === null ? null : m.delay + m.rise]]) {
                    if (!Number.isFinite(t))
                        continue;
                    line(x(t), 22, x(t), 22 + h);
                    ctx.fillText(name, x(t) + 3, name.endsWith("%") ? h + 15 : 36);
                }
            }
            for (const col of [1, 2]) {
                ctx.setLineDash(col === 1 ? [5, 5] : []);
                ctx.globalAlpha = col === 1 ? 0.4 : 1;
                ctx.lineWidth = col === 2 && e === selected ? 2 : 1;
                ctx.beginPath();
                e.points.forEach((p, j) => {
                    if (j && (!e.plotPeriod || p[0] - e.points[j-1][0] <= 3*e.plotPeriod))
                        ctx.lineTo(x(p[0]), y(p[col]));
                    else
                        ctx.moveTo(x(p[0]), y(p[col]));
                });
                ctx.stroke();
                ctx.globalAlpha = 1;
            }
        });
    }
}
