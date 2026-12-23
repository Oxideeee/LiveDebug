//! Qt- and Python-independent waveform kernel. Caller validates column lengths.
pub fn reduce(
    ts: &[f64],
    mn: &[f64],
    mx: &[f64],
    ls: &[f64],
    (lo, span, width): (f64, f64, usize),
    line: bool,
) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = ts.len();
    assert!(width > 0 && [mn.len(), mx.len(), ls.len()] == [n; 3]);
    let cap = width.min(n);
    let mut t = Vec::with_capacity(if line { 2 * cap } else { cap });
    let mut y = Vec::with_capacity(t.capacity());
    let mut max = Vec::with_capacity(if line { 0 } else { cap });
    let mut end = Vec::with_capacity(max.capacity());
    let pixel = |time: f64| {
        // Keep NumPy's operation order at pixel boundaries. Non-finite
        // and overflowing int64 conversions are clipped to pixel zero.
        let x = (time - lo) / span * width as f64;
        if x >= i64::MAX as f64 {
            0
        } else {
            (x as i64).clamp(0, width as i64 - 1)
        }
    };
    let mut i = 0;
    while i < n {
        let bucket = pixel(ts[i]);
        if !line {
            let (mut min_val, mut max_val) = (mn[i], mx[i]);
            i += 1;
            while i < n && pixel(ts[i]) == bucket {
                if mn[i] <= min_val || mn[i].is_nan() {
                    min_val = mn[i];
                }
                if mx[i] >= max_val || mx[i].is_nan() {
                    max_val = mx[i];
                }
                i += 1;
            }
            t.push(ts[i - 1]);
            y.push(min_val);
            max.push(max_val);
            end.push(ls[i - 1]);
            continue;
        }
        let (mut a, mut b) = (i, i);
        i += 1;
        while i < n && pixel(ts[i]) == bucket {
            // argmin/argmax keep the first tie and the first NaN.
            if mn[i] < mn[a] || (mn[i].is_nan() && !mn[a].is_nan()) {
                a = i;
            }
            if mx[i] > mx[b] || (mx[i].is_nan() && !mx[b].is_nan()) {
                b = i;
            }
            i += 1;
        }
        if a == b {
            t.push(ts[i - 1]);
            y.push(ls[i - 1]);
        } else {
            t.extend([ts[a.min(b)], ts[a.max(b)]]);
            y.extend(if a < b {
                [mn[a], mx[b]]
            } else {
                [mx[b], mn[a]]
            });
        }
    }
    (t, y, max, end)
}

#[test]
fn preserves_peak_order_and_last_sample() {
    let t = [0., 0.1, 0.2, 1.];
    let v = [5., -2., 1., 4.];
    let run = |line| reduce(&t, &v, &v, &v, (0., 1., 2), line);
    assert_eq!(run(true).1, [5., -2., 4.]);
    assert_eq!(
        run(false),
        (vec![0.2, 1.], vec![-2., 4.], vec![5., 4.], vec![1., 4.])
    );
}
