//! Two-level Min/Max mipmap pyramid (L1 = 64 samples, L2 = 1024 samples) and streaming
//! pixel-bucket envelope reducer for multi-million-point lossless waveform rendering.
use super::archive;

pub(super) const MIP_STRIDE: usize = 64;
pub(super) const MIP2_STRIDE: usize = 1024; // 64 * 16
const L2_RATIO: usize = MIP2_STRIDE / MIP_STRIDE;

#[derive(Default)]
pub(super) struct MipMap {
    /// Index into `Channel::y` where L1 block 0 begins (`0..MIP_STRIDE`).
    pub head_offset: usize,
    pub lo: Vec<f64>,
    pub hi: Vec<f64>,
    /// Packed intra-block offsets for L1: low byte = first argmin (`0..64`), high byte = first argmax (`0..64`).
    /// `0xFFFF` indicates a block containing no finite samples.
    pub idx: Vec<u16>,

    /// Index into `Channel::y` where L2 block 0 begins (`0..MIP2_STRIDE`).
    /// Always satisfies `head2_offset >= head_offset` and `(head2_offset - head_offset) % 64 == 0`.
    pub head2_offset: usize,
    pub lo2: Vec<f64>,
    pub hi2: Vec<f64>,
    /// Packed intra-block offsets for L2: low 16 bits = first argmin (`0..1024`), high 16 bits = first argmax (`0..1024`).
    /// `0xFFFF_FFFF` indicates a block containing no finite samples.
    pub idx2: Vec<u32>,
}

#[inline]
fn compute_l1_block(slice: &[f64]) -> (f64, f64, u16) {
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

#[inline]
fn compute_l2_from_l1(lo1: &[f64], hi1: &[f64], idx1: &[u16]) -> (f64, f64, u32) {
    debug_assert_eq!(lo1.len(), L2_RATIO);
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut i_lo = 0xFFFFu16;
    let mut i_hi = 0xFFFFu16;
    for sub in 0..L2_RATIO {
        let p = idx1[sub];
        if p == 0xFFFF {
            continue;
        }
        let vlo = lo1[sub];
        let vhi = hi1[sub];
        if vlo < lo {
            lo = vlo;
            i_lo = (sub as u16) * (MIP_STRIDE as u16) + (p & 0xFF);
        }
        if vhi > hi {
            hi = vhi;
            i_hi = (sub as u16) * (MIP_STRIDE as u16) + (p >> 8);
        }
    }
    (lo, hi, (i_lo as u32) | ((i_hi as u32) << 16))
}

impl MipMap {
    pub fn with_heads(head1: usize, head2: usize) -> Self {
        debug_assert!(head1 < MIP_STRIDE);
        debug_assert!(head2 < MIP2_STRIDE);
        debug_assert!(head2 >= head1 && (head2 - head1).is_multiple_of(MIP_STRIDE));
        Self {
            head_offset: head1,
            head2_offset: head2,
            ..Default::default()
        }
    }

    pub fn clear_with_heads(&mut self, head1: usize, head2: usize) {
        debug_assert!(head1 < MIP_STRIDE);
        debug_assert!(head2 < MIP2_STRIDE);
        debug_assert!(head2 >= head1 && (head2 - head1).is_multiple_of(MIP_STRIDE));
        self.head_offset = head1;
        self.lo.clear();
        self.hi.clear();
        self.idx.clear();
        self.head2_offset = head2;
        self.lo2.clear();
        self.hi2.clear();
        self.idx2.clear();
    }

    /// Incrementally append one L1 block (and one L2 block every 64 L1 blocks) as `y` grows.
    #[inline]
    pub fn on_push(&mut self, y: &[f64]) {
        let next_end = self.head_offset + (self.lo.len() + 1) * MIP_STRIDE;
        if y.len() == next_end {
            let (lo, hi, idx) = compute_l1_block(&y[next_end - MIP_STRIDE..next_end]);
            self.lo.push(lo);
            self.hi.push(hi);
            self.idx.push(idx);

            let next_end2 = self.head2_offset + (self.lo2.len() + 1) * MIP2_STRIDE;
            if y.len() == next_end2 {
                let l1_end = self.lo.len();
                let l1_start = l1_end - L2_RATIO;
                let (lo2, hi2, idx2) = compute_l2_from_l1(
                    &self.lo[l1_start..l1_end],
                    &self.hi[l1_start..l1_end],
                    &self.idx[l1_start..l1_end],
                );
                self.lo2.push(lo2);
                self.hi2.push(hi2);
                self.idx2.push(idx2);
            }
        }
    }

    /// Rebuild all L1 and L2 blocks from scratch.
    pub fn rebuild(&mut self, head1: usize, head2: usize, y: &[f64]) {
        self.clear_with_heads(head1, head2);
        if y.len() < head1 + MIP_STRIDE {
            return;
        }
        let n_blocks = (y.len() - head1) / MIP_STRIDE;
        self.lo.reserve(n_blocks);
        self.hi.reserve(n_blocks);
        self.idx.reserve(n_blocks);
        for k in 0..n_blocks {
            let s = head1 + k * MIP_STRIDE;
            let (lo, hi, idx) = compute_l1_block(&y[s..s + MIP_STRIDE]);
            self.lo.push(lo);
            self.hi.push(hi);
            self.idx.push(idx);
        }
        self.rebuild_l2_from_l1();
    }

    fn rebuild_l2_from_l1(&mut self) {
        self.lo2.clear();
        self.hi2.clear();
        self.idx2.clear();
        debug_assert!(
            self.head2_offset >= self.head_offset
                && (self.head2_offset - self.head_offset).is_multiple_of(MIP_STRIDE)
        );
        let l1_skip = (self.head2_offset - self.head_offset) / MIP_STRIDE;
        if self.lo.len() < l1_skip + L2_RATIO {
            return;
        }
        let n_l2 = (self.lo.len() - l1_skip) / L2_RATIO;
        self.lo2.reserve(n_l2);
        self.hi2.reserve(n_l2);
        self.idx2.reserve(n_l2);
        for j in 0..n_l2 {
            let s = l1_skip + j * L2_RATIO;
            let (lo2, hi2, idx2) = compute_l2_from_l1(
                &self.lo[s..s + L2_RATIO],
                &self.hi[s..s + L2_RATIO],
                &self.idx[s..s + L2_RATIO],
            );
            self.lo2.push(lo2);
            self.hi2.push(hi2);
            self.idx2.push(idx2);
        }
    }

    /// Update L1 and L2 blocks after draining `..n` samples from `Channel::y`.
    pub fn trim_front(&mut self, n: usize, remaining_y: &[f64]) {
        if n == 0 {
            return;
        }
        // 1. Update L1
        let l1_rebuilt;
        if n <= self.head_offset {
            self.head_offset -= n;
            l1_rebuilt = false;
        } else {
            let rem = n - self.head_offset;
            let drop_blocks = rem.div_ceil(MIP_STRIDE);
            let new_head = (self.head_offset + drop_blocks * MIP_STRIDE) - n;
            debug_assert!(new_head < MIP_STRIDE);
            if drop_blocks < self.lo.len() {
                self.lo.drain(..drop_blocks);
                self.hi.drain(..drop_blocks);
                self.idx.drain(..drop_blocks);
                self.head_offset = new_head;
                l1_rebuilt = false;
            } else {
                self.head_offset = new_head;
                self.lo.clear();
                self.hi.clear();
                self.idx.clear();
                if remaining_y.len() >= new_head + MIP_STRIDE {
                    let nb = (remaining_y.len() - new_head) / MIP_STRIDE;
                    for k in 0..nb {
                        let s = new_head + k * MIP_STRIDE;
                        let (lo, hi, idx) = compute_l1_block(&remaining_y[s..s + MIP_STRIDE]);
                        self.lo.push(lo);
                        self.hi.push(hi);
                        self.idx.push(idx);
                    }
                }
                l1_rebuilt = true;
            }
        }
        // 2. Update L2
        if n <= self.head2_offset {
            self.head2_offset -= n;
            if l1_rebuilt {
                self.rebuild_l2_from_l1();
            }
        } else {
            let rem2 = n - self.head2_offset;
            let drop2 = rem2.div_ceil(MIP2_STRIDE);
            let new_head2 = (self.head2_offset + drop2 * MIP2_STRIDE) - n;
            debug_assert!(new_head2 < MIP2_STRIDE);
            self.head2_offset = new_head2;
            if !l1_rebuilt && drop2 < self.lo2.len() {
                self.lo2.drain(..drop2);
                self.hi2.drain(..drop2);
                self.idx2.drain(..drop2);
            } else {
                self.rebuild_l2_from_l1();
            }
        }
    }

    /// Return `(m0, m1)` of full L1 blocks completely covered by raw range `[a..b]`.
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

    /// Return `(m0, m1)` of full L2 blocks completely covered by raw range `[a..b]`.
    #[inline]
    pub fn covered_l2_blocks(&self, a: usize, b: usize) -> (usize, usize) {
        if self.lo2.is_empty() || b <= a {
            return (0, 0);
        }
        let m0 = if a <= self.head2_offset {
            0
        } else {
            (a - self.head2_offset).div_ceil(MIP2_STRIDE)
        };
        let m1 = if b <= self.head2_offset {
            0
        } else {
            ((b - self.head2_offset) / MIP2_STRIDE).min(self.lo2.len())
        };
        if m0 < m1 {
            (m0, m1)
        } else {
            (0, 0)
        }
    }

    fn bounds_range_l1(&self, y: &[f64], a: usize, b: usize) -> (f64, f64) {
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

    /// Exact finite `(min, max)` over raw slice `y[a..b]` using L2 -> L1 -> raw hierarchy.
    pub fn bounds_range(&self, y: &[f64], a: usize, b: usize) -> (f64, f64) {
        if b.saturating_sub(a) >= MIP2_STRIDE * 4 && !self.lo2.is_empty() {
            let (m0, m1) = self.covered_l2_blocks(a, b);
            if m0 < m1 {
                let prefix_end = self.head2_offset + m0 * MIP2_STRIDE;
                let suffix_start = self.head2_offset + m1 * MIP2_STRIDE;
                let (plo, phi) = self.bounds_range_l1(y, a, prefix_end);
                let (slo, shi) = self.bounds_range_l1(y, suffix_start, b);
                let mut lo = plo.min(slo);
                let mut hi = phi.max(shi);
                for &v in &self.lo2[m0..m1] {
                    lo = lo.min(v);
                }
                for &v in &self.hi2[m0..m1] {
                    hi = hi.max(v);
                }
                return (lo, hi);
            }
        }
        self.bounds_range_l1(y, a, b)
    }
}

/// Streaming single-pass pixel-bucket envelope reducer supporting archive bins,
/// raw samples, L1 (64) blocks, and L2 (1024) blocks with exact peak timestamps and monotonic x.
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
    fn push_block_inner<F: FnMut(f64, f64)>(
        &mut self,
        t_end: f64,
        (lo, hi, i_lo, i_hi): (f64, f64, usize, usize),
        (base, stride): (usize, usize),
        seq_base: u64,
        emit: &mut F,
    ) {
        let bucket = self.pixel_of(t_end);
        if !self.active || bucket != self.bucket {
            if self.active {
                self.flush(emit);
            }
            self.active = true;
            self.bucket = bucket;
            self.min_v = lo;
            self.min_raw_idx = base + i_lo;
            self.min_seq = seq_base + self.min_raw_idx as u64;
            self.max_v = hi;
            self.max_raw_idx = base + i_hi;
            self.max_seq = seq_base + self.max_raw_idx as u64;
            self.last_raw_idx = base + stride - 1;
            self.last_t = t_end;
            return;
        }
        if lo < self.min_v {
            self.min_v = lo;
            self.min_raw_idx = base + i_lo;
            self.min_seq = seq_base + self.min_raw_idx as u64;
        }
        if hi > self.max_v {
            self.max_v = hi;
            self.max_raw_idx = base + i_hi;
            self.max_seq = seq_base + self.max_raw_idx as u64;
        }
        self.last_raw_idx = base + stride - 1;
        self.last_t = t_end;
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
        let i_lo = (packed_idx & 0xFF) as usize;
        let i_hi = (packed_idx >> 8) as usize;
        self.push_block_inner(t_end, (lo, hi, i_lo, i_hi), (base, MIP_STRIDE), seq_base, emit);
    }

    #[inline(always)]
    pub fn push_mip2_block<F: FnMut(f64, f64)>(
        &mut self,
        t_end: f64,
        (lo, hi, packed_idx): (f64, f64, u32),
        base: usize,
        seq_base: u64,
        emit: &mut F,
    ) {
        if packed_idx == 0xFFFF_FFFF {
            return;
        }
        let i_lo = (packed_idx & 0xFFFF) as usize;
        let i_hi = (packed_idx >> 16) as usize;
        self.push_block_inner(t_end, (lo, hi, i_lo, i_hi), (base, MIP2_STRIDE), seq_base, emit);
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

    #[test]
    fn l2_mipmap_matches_raw_bounds_and_survives_misaligned_trim() {
        let mut m = MipMap::with_heads(28, 924); // g0 = 100: h1=28, h2=924
        let mut y = Vec::with_capacity(20_000);
        for i in 0..20_000 {
            let v = match i {
                5_010 => -420.0,
                5_011 => 680.0,
                14_500 => -900.0,
                _ => (i as f64 * 0.01).sin(),
            };
            y.push(v);
            m.on_push(&y);
        }
        assert!(m.lo2.len() >= 18);
        assert_eq!(m.bounds_range(&y, 0, y.len()), (-900.0, 680.0));
        assert_eq!(m.bounds_range(&y, 4000, 12000), (-420.0, 680.0));

        // Trim front by 4_500 samples (crosses multiple L2 block boundaries!)
        y.drain(..4_500);
        m.trim_front(4_500, &y);
        assert_eq!(m.bounds_range(&y, 0, y.len()), (-900.0, 680.0));
        let expected_hi = y[600..].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert_eq!(m.bounds_range(&y, 600, y.len()), (-900.0, expected_hi));
    }
}
