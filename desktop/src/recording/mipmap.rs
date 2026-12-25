//! 64-sample L1 Min/Max mipmap pyramid and streaming pixel-bucket envelope reducer.
use super::archive;

pub(super) const MIP_STRIDE: usize = 64;

#[derive(Default)]
pub(super) struct MipMap {
    /// Index into `Channel::y` where block 0 begins (`0..MIP_STRIDE`).
    /// Keeping this phase offset lets `trim()` drop prefix blocks in O(trimmed / 64)
    /// without rebuilding surviving blocks, and keeps synced channels aligned to
    /// `Recording::shared_mip_t1`.
    pub head_offset: usize,
    pub lo: Vec<f64>,
    pub hi: Vec<f64>,
    /// Packed intra-block offsets: low byte = first argmin (`0..64`), high byte = first argmax (`0..64`).
    /// `0xFFFF` indicates a block containing no finite samples.
    pub idx: Vec<u16>,
}

#[inline]
fn compute_block(slice: &[f64]) -> (f64, f64, u16) {
    debug_assert_eq!(slice.len(), MIP_STRIDE);
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut i_lo = 0xFFu8;
    let mut i_hi = 0xFFu8;
    for (i, &v) in slice.iter().enumerate() {
        if !v.is_finite() {
            continue;
        }
        if v < lo {
            lo = v;
            i_lo = i as u8;
        }
        if v > hi {
            hi = v;
            i_hi = i as u8;
        }
    }
    (lo, hi, (i_lo as u16) | ((i_hi as u16) << 8))
}

impl MipMap {
    pub fn clear_with_head(&mut self, head_offset: usize) {
        debug_assert!(head_offset < MIP_STRIDE);
        self.head_offset = head_offset;
        self.lo.clear();
        self.hi.clear();
        self.idx.clear();
    }

    /// Incrementally append one block if `y` just completed the next 64-sample block.
    #[inline]
    pub fn on_push(&mut self, y: &[f64]) {
        let next_end = self.head_offset + (self.lo.len() + 1) * MIP_STRIDE;
        if y.len() == next_end {
            let (lo, hi, idx) = compute_block(&y[next_end - MIP_STRIDE..next_end]);
            self.lo.push(lo);
            self.hi.push(hi);
            self.idx.push(idx);
        }
    }

    /// Rebuild all full 64-sample blocks starting from `head_offset`.
    pub fn rebuild(&mut self, head_offset: usize, y: &[f64]) {
        debug_assert!(head_offset < MIP_STRIDE);
        self.head_offset = head_offset;
        self.lo.clear();
        self.hi.clear();
        self.idx.clear();
        if y.len() < head_offset + MIP_STRIDE {
            return;
        }
        let n_blocks = (y.len() - head_offset) / MIP_STRIDE;
        self.lo.reserve(n_blocks);
        self.hi.reserve(n_blocks);
        self.idx.reserve(n_blocks);
        for k in 0..n_blocks {
            let s = head_offset + k * MIP_STRIDE;
            let (lo, hi, idx) = compute_block(&y[s..s + MIP_STRIDE]);
            self.lo.push(lo);
            self.hi.push(hi);
            self.idx.push(idx);
        }
    }

    /// Update blocks after draining `..n` samples from `Channel::y`.
    pub fn trim_front(&mut self, n: usize, remaining_y: &[f64]) {
        if n == 0 {
            return;
        }
        if n <= self.head_offset {
            self.head_offset -= n;
            return;
        }
        let rem = n - self.head_offset;
        let drop_blocks = rem.div_ceil(MIP_STRIDE);
        let new_head = (self.head_offset + drop_blocks * MIP_STRIDE) - n;
        debug_assert!(new_head < MIP_STRIDE);
        if drop_blocks < self.lo.len() {
            self.lo.drain(..drop_blocks);
            self.hi.drain(..drop_blocks);
            self.idx.drain(..drop_blocks);
            self.head_offset = new_head;
        } else {
            self.rebuild(new_head, remaining_y);
        }
    }

    /// Return `(m0, m1)` of full blocks completely covered by raw range `[a..b]`.
    #[inline]
    pub fn covered_blocks(&self, a: usize, b: usize) -> (usize, usize) {
        if self.lo.is_empty() || b <= a {
            return (0, 0);
        }
        let m0 = if a <= self.head_offset {
            0
        } else {
            (a - self.head_offset).div_ceil(MIP_STRIDE)
        };
        let m1 = if b <= self.head_offset {
            0
        } else {
            ((b - self.head_offset) / MIP_STRIDE).min(self.lo.len())
        };
        if m0 < m1 {
            (m0, m1)
        } else {
            (0, 0)
        }
    }

    /// Exact finite `(min, max)` over raw slice `y[a..b]` using the L1 pyramid when large.
    pub fn bounds_range(&self, y: &[f64], a: usize, b: usize) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        if b.saturating_sub(a) < MIP_STRIDE * 4 || self.lo.is_empty() {
            for &v in &y[a..b] {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            return (lo, hi);
        }
        let (m0, m1) = self.covered_blocks(a, b);
        if m0 >= m1 {
            for &v in &y[a..b] {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            return (lo, hi);
        }
        let prefix_end = self.head_offset + m0 * MIP_STRIDE;
        let suffix_start = self.head_offset + m1 * MIP_STRIDE;
        for &v in &y[a..prefix_end] {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        for &v in &self.lo[m0..m1] {
            lo = lo.min(v);
        }
        for &v in &self.hi[m0..m1] {
            hi = hi.max(v);
        }
        for &v in &y[suffix_start..b] {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        (lo, hi)
    }
}

/// Streaming single-pass pixel-bucket envelope reducer supporting archive bins,
/// raw samples, and L1 mipmap blocks with exact peak timestamps and monotonic x.
pub(super) struct PixelReducer<'a> {
    left: f64,
    inv_span_w: f64,
    max_px: i64,
    times: &'a [f64],
    y: &'a [f64],
    active: bool,
    bucket: i64,
    min_v: f64,
    min_seq: u64,
    min_raw_idx: usize,
    min_t: f64,
    max_v: f64,
    max_seq: u64,
    max_raw_idx: usize,
    max_t: f64,
    last_raw_idx: usize,
    last_t: f64,
    last_v: f64,
}

impl<'a> PixelReducer<'a> {
    pub fn new(left: f64, span: f64, width: usize, times: &'a [f64], y: &'a [f64]) -> Self {
        Self {
            left,
            inv_span_w: width as f64 / span,
            max_px: width as i64 - 1,
            times,
            y,
            active: false,
            bucket: 0,
            min_v: f64::INFINITY,
            min_seq: 0,
            min_raw_idx: usize::MAX,
            min_t: 0.0,
            max_v: f64::NEG_INFINITY,
            max_seq: 0,
            max_raw_idx: usize::MAX,
            max_t: 0.0,
            last_raw_idx: usize::MAX,
            last_t: 0.0,
            last_v: 0.0,
        }
    }

    #[inline(always)]
    fn pixel_of(&self, time: f64) -> i64 {
        let x = (time - self.left) * self.inv_span_w;
        if x >= i64::MAX as f64 {
            0
        } else {
            (x as i64).clamp(0, self.max_px)
        }
    }

    #[inline(always)]
    pub fn flush<F: FnMut(f64, f64)>(&mut self, emit: &mut F) {
        if !self.active {
            return;
        }
        self.active = false;
        if self.min_seq == self.max_seq {
            let v = if self.last_raw_idx != usize::MAX {
                let raw = self.y[self.last_raw_idx];
                if raw.is_finite() {
                    raw
                } else {
                    self.min_v
                }
            } else {
                self.last_v
            };
            emit(self.last_t, v);
            return;
        }
        let t_min = if self.min_raw_idx != usize::MAX {
            self.times[self.min_raw_idx]
        } else {
            self.min_t
        };
        let t_max = if self.max_raw_idx != usize::MAX {
            self.times[self.max_raw_idx]
        } else {
            self.max_t
        };
        if self.min_seq < self.max_seq {
            emit(t_min, self.min_v);
            emit(t_max, self.max_v);
        } else {
            emit(t_max, self.max_v);
            emit(t_min, self.min_v);
        }
    }

    #[inline(always)]
    fn push_archive_point<F: FnMut(f64, f64)>(&mut self, t: f64, v: f64, seq: u64, emit: &mut F) {
        if !v.is_finite() {
            return;
        }
        let bucket = self.pixel_of(t);
        if !self.active || bucket != self.bucket {
            if self.active {
                self.flush(emit);
            }
            self.active = true;
            self.bucket = bucket;
            self.min_v = v;
            self.min_seq = seq;
            self.min_raw_idx = usize::MAX;
            self.min_t = t;
            self.max_v = v;
            self.max_seq = seq;
            self.max_raw_idx = usize::MAX;
            self.max_t = t;
            self.last_raw_idx = usize::MAX;
            self.last_t = t;
            self.last_v = v;
            return;
        }
        if v < self.min_v {
            self.min_v = v;
            self.min_seq = seq;
            self.min_raw_idx = usize::MAX;
            self.min_t = t;
        }
        if v > self.max_v {
            self.max_v = v;
            self.max_seq = seq;
            self.max_raw_idx = usize::MAX;
            self.max_t = t;
        }
        self.last_raw_idx = usize::MAX;
        self.last_t = t;
        self.last_v = v;
    }

    #[inline]
    pub fn push_archive_bin<F: FnMut(f64, f64)>(
        &mut self,
        bin: &archive::Bucket,
        left: f64,
        right: f64,
        seq: &mut u64,
        emit: &mut F,
    ) {
        if bin.first.0 >= left && bin.last.0 <= right {
            let p0 = self.pixel_of(bin.first.0);
            let p1 = self.pixel_of(bin.last.0);
            if p0 == p1 {
                let s_base = *seq;
                *seq += 2;
                let (s_lo, s_hi) = if bin.low.0 <= bin.high.0 {
                    (s_base, s_base + 1)
                } else {
                    (s_base + 1, s_base)
                };
                if !self.active || p0 != self.bucket {
                    if self.active {
                        self.flush(emit);
                    }
                    let flat = bin.low.1 == bin.high.1;
                    self.active = true;
                    self.bucket = p0;
                    self.min_v = bin.low.1;
                    self.min_t = bin.low.0;
                    self.min_raw_idx = usize::MAX;
                    self.min_seq = if flat { s_base } else { s_lo };
                    self.max_v = bin.high.1;
                    self.max_t = bin.high.0;
                    self.max_raw_idx = usize::MAX;
                    self.max_seq = if flat { s_base } else { s_hi };
                    self.last_raw_idx = usize::MAX;
                    self.last_t = bin.last.0;
                    self.last_v = bin.last.1;
                    return;
                }
                if bin.low.1 < self.min_v {
                    self.min_v = bin.low.1;
                    self.min_t = bin.low.0;
                    self.min_raw_idx = usize::MAX;
                    self.min_seq = s_lo;
                }
                if bin.high.1 > self.max_v {
                    self.max_v = bin.high.1;
                    self.max_t = bin.high.0;
                    self.max_raw_idx = usize::MAX;
                    self.max_seq = s_hi;
                }
                self.last_raw_idx = usize::MAX;
                self.last_t = bin.last.0;
                self.last_v = bin.last.1;
                return;
            }
        }
        let mut pts = [bin.first, bin.low, bin.high, bin.last];
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut prev: Option<(f64, f64)> = None;
        for (t, v) in pts {
            if t >= left && t <= right && prev != Some((t, v)) {
                prev = Some((t, v));
                let s = *seq;
                *seq += 1;
                self.push_archive_point(t, v, s, emit);
            }
        }
    }

    #[inline(always)]
    pub fn push_raw_sample<F: FnMut(f64, f64)>(
        &mut self,
        raw_idx: usize,
        seq_base: u64,
        emit: &mut F,
    ) {
        let v = self.y[raw_idx];
        if !v.is_finite() {
            return;
        }
        let t = self.times[raw_idx];
        let bucket = self.pixel_of(t);
        let seq = seq_base + raw_idx as u64;
        if !self.active || bucket != self.bucket {
            if self.active {
                self.flush(emit);
            }
            self.active = true;
            self.bucket = bucket;
            self.min_v = v;
            self.min_seq = seq;
            self.min_raw_idx = raw_idx;
            self.max_v = v;
            self.max_seq = seq;
            self.max_raw_idx = raw_idx;
            self.last_raw_idx = raw_idx;
            self.last_t = t;
            return;
        }
        if v < self.min_v {
            self.min_v = v;
            self.min_seq = seq;
            self.min_raw_idx = raw_idx;
        }
        if v > self.max_v {
            self.max_v = v;
            self.max_seq = seq;
            self.max_raw_idx = raw_idx;
        }
        self.last_raw_idx = raw_idx;
        self.last_t = t;
    }

    #[inline(always)]
    pub fn push_mip_block<F: FnMut(f64, f64)>(
        &mut self,
        t_end: f64,
        (lo, hi, packed_idx): (f64, f64, u16),
        base: usize,
        seq_base: u64,
        emit: &mut F,
    ) {
        if packed_idx == 0xFFFF {
            return;
        }
        let bucket = self.pixel_of(t_end);
        if !self.active || bucket != self.bucket {
            if self.active {
                self.flush(emit);
            }
            let i_lo = (packed_idx & 0xFF) as usize;
            let i_hi = (packed_idx >> 8) as usize;
            self.active = true;
            self.bucket = bucket;
            self.min_v = lo;
            self.min_raw_idx = base + i_lo;
            self.min_seq = seq_base + self.min_raw_idx as u64;
            self.max_v = hi;
            self.max_raw_idx = base + i_hi;
            self.max_seq = seq_base + self.max_raw_idx as u64;
            self.last_raw_idx = base + MIP_STRIDE - 1;
            self.last_t = t_end;
            return;
        }
        if lo < self.min_v {
            let i_lo = (packed_idx & 0xFF) as usize;
            self.min_v = lo;
            self.min_raw_idx = base + i_lo;
            self.min_seq = seq_base + self.min_raw_idx as u64;
        }
        if hi > self.max_v {
            let i_hi = (packed_idx >> 8) as usize;
            self.max_v = hi;
            self.max_raw_idx = base + i_hi;
            self.max_seq = seq_base + self.max_raw_idx as u64;
        }
        self.last_raw_idx = base + MIP_STRIDE - 1;
        self.last_t = t_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_reducer_preserves_peak_order_and_single_point_flat_buckets() {
        let t = [0.0, 0.1, 0.2, 1.0];
        let v = [5.0, -2.0, 1.0, 4.0];
        let mut r = PixelReducer::new(0.0, 1.0, 2, &t, &v);
        let mut out = Vec::new();
        for i in 0..t.len() {
            r.push_raw_sample(i, 0, &mut |x, y| out.push((x, y)));
        }
        r.flush(&mut |x, y| out.push((x, y)));
        let ys: Vec<f64> = out.iter().map(|p| p.1).collect();
        assert_eq!(ys, vec![5.0, -2.0, 4.0]);

        // Constant signal across a whole pixel collapses to a single last-sample vertex.
        let flat_t = [0.0, 0.1, 0.2, 0.3];
        let flat_v = [7.0, 7.0, 7.0, 7.0];
        let mut r2 = PixelReducer::new(0.0, 1.0, 2, &flat_t, &flat_v);
        let mut out2 = Vec::new();
        for i in 0..flat_t.len() {
            r2.push_raw_sample(i, 0, &mut |x, y| out2.push((x, y)));
        }
        r2.flush(&mut |x, y| out2.push((x, y)));
        assert_eq!(out2, vec![(0.3, 7.0)]);
    }
}
