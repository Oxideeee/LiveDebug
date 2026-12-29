import QtQuick

QtObject {
    // Stored timestamps are already relative to each experiment's trigger.
    function comparePair(e, b, labels, summaryOnly) {
        const report = {
            baseline: b.id,
            id: e.id,
            alignment: "trigger",
            delta: {},
            missing: {},
            waveform: [],
            fft: [],
            gain: [],
            phase: []
        };
        for (const k of Object.keys(labels)) {
            const x = e.metrics?.[k], y = b.metrics?.[k];
            const valid = Number.isFinite(x) && Number.isFinite(y);
            report.delta[k] = valid ? x - y : null;
            if (!valid)
                report.missing[k] = [!Number.isFinite(x) ? "当前" : "", !Number.isFinite(y) ? "基准" : ""].filter(Boolean).join("、") + "缺少指标";
            else if (!y)
                report.missing[k] = "基准为零，无百分比";
        }
        if (summaryOnly) {
            report.missing.curves = "指定单个实验 ids 获取波形与频谱";
            return report;
        }
        function fail(reason) {
            report.missing.spectrum = reason;
            if (!report.waveform.length)
                report.missing.waveform = reason;
            return report;
        }
        const traces = [e, b];
        const periods = [];
        for (const t of traces) {
            const p = t.points;
            if (!p || p.length < 2)
                return fail("缺少历史波形");
            const steps = [];
            for (let i = 0; i < p.length; ++i) {
                if (![p[i][0], p[i][1], p[i][2]].every(Number.isFinite) || (i && p[i][0] <= p[i - 1][0]))
                    return fail("时间戳或通道数据无效");
                if (i)
                    steps.push(p[i][0] - p[i - 1][0]);
            }
            periods.push(t.plotPeriod || steps.sort((a, b) => a - b)[Math.floor(steps.length / 2)]);
        }
        const dt = Math.max(...periods);
        const first = Math.ceil(Math.max(...traces.map(t => t.points[0][0])) / dt - 1e-8);
        const last = Math.floor(Math.min(...traces.map(t => t.points[t.points.length - 1][0])) / dt + 1e-8);
        if (!(dt > 0) || first > 0 || last < 0 || last - first < 1)
            return fail("没有覆盖触发点的共同时间窗");
        const cursor = [1, 1];
        function sample(j, time) {
            const p = traces[j].points;
            while (cursor[j] < p.length - 1 && p[cursor[j]][0] < time)
                ++cursor[j];
            const a = p[cursor[j] - 1], z = p[cursor[j]], span = z[0] - a[0];
            const f = Math.max(0, Math.min(1, (time - a[0]) / span));
            if (span > 3 * periods[j] && f > 1e-8 && f < 1 - 1e-8)
                return null;
            return [a[1] + f * (z[1] - a[1]), a[2] + f * (z[2] - a[2])];
        }
        const input = [[], []], output = [[], []];
        let gap = false;
        // Bound work for long or imported histories, keeping the event in frame.
        const start = Math.max(first, Math.min(-1024, last - 4095));
        for (let i = start; i <= Math.min(last, start + 4095); ++i) {
            const time = i * dt, x = sample(0, time), y = sample(1, time);
            if (!x || !y) {
                gap = true;
                report.waveform.push([time, null, null, null]);
                continue;
            }
            report.waveform.push([time, x[1], y[1], x[1] - y[1]]);
            input[0].push(x[0]);
            input[1].push(y[0]);
            output[0].push(x[1]);
            output[1].push(y[1]);
        }
        report.period = dt;
        if (gap || e.gaps || b.gaps)
            return fail("记录有断点，未计算频谱与频响");
        if (Math.abs(periods[0] - periods[1]) > 1e-6 * dt)
            return fail("采样周期不同，仅显示对齐波形，避免降采样混叠造成错误频谱");
        if (output[0].length < 16)
            return fail("共同样本不足 16 点");
        const n = 2 ** Math.floor(Math.log2(output[0].length));
        const offset = Math.min(Math.max(0, -start - Math.floor(n / 4)), output[0].length - n);
        report.fftSamples = n;
        report.fftStart = (start + offset) * dt;
        const X = input.map(v => transform(v.slice(offset, offset + n)));
        const Y = output.map(v => transform(v.slice(offset, offset + n)));
        const floor = X.map(v => Math.max(...v.map(c => c.mag)) * 1e-6);
        let valid = 0;
        for (let k = 1; k <= n / 2; ++k) {
            const hz = k / (n * dt), scale = (k === n / 2 ? 1 : 2) / n;
            const a = Y[0][k].mag * scale, z = Y[1][k].mag * scale;
            report.fft.push([hz, a, z, a - z]);
            const gain = [hz], phase = [hz];
            for (let j = 0; j < 2; ++j) {
                const u = X[j][k], v = Y[j][k];
                const ok = u.mag > floor[j] && v.mag > 0;
                gain.push(ok ? 20 * Math.log10(v.mag / u.mag) : null);
                phase.push(ok ? wrap(v.angle - u.angle) : null);
            }
            const both = gain.slice(1).every(Number.isFinite);
            if (both)
                ++valid;
            gain.push(both ? gain[1] - gain[2] : null);
            phase.push(both ? wrap(phase[1] - phase[2]) : null);
            report.gain.push(gain);
            report.phase.push(phase);
        }
        if (valid < n / 2)
            report.missing.response = valid ? "部分频点激励或响应不足" : "缺少共同有效激励或响应";
        return report;
    }
    function wrap(degrees) {
        return (degrees + 540) % 360 - 180;
    }
    // Radix-2 FFT, remove DC before estimating the feedback/target ratio.
    function transform(r) {
        const n = r.length, im = Array(n).fill(0), mean = r.reduce((a, b) => a + b, 0) / n;
        for (let i = 0; i < n; ++i)
            r[i] -= mean;
        for (let i = 0, j = 0; i < n; ++i) {
            if (i < j) {
                const tmp = r[i];
                r[i] = r[j];
                r[j] = tmp;
            }
            let bit = n >> 1;
            while (bit && (j & bit)) {
                j ^= bit;
                bit >>= 1;
            }
            j ^= bit;
        }
        for (let size = 2; size <= n; size *= 2)
            for (let k = 0; k < size / 2; ++k) {
                const angle = -2 * Math.PI * k / size, c = Math.cos(angle), s = Math.sin(angle);
                for (let i = k; i < n; i += size) {
                    const j = i + size / 2, x = c * r[j] - s * im[j], y = s * r[j] + c * im[j];
                    r[j] = r[i] - x;
                    im[j] = im[i] - y;
                    r[i] += x;
                    im[i] += y;
                }
            }
        return r.slice(0, n / 2 + 1).map((x, i) => ({
                    mag: Math.hypot(x, im[i]),
                    angle: Math.atan2(im[i], x) * 180 / Math.PI
                }));
    }
}
