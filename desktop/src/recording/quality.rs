//! Acquisition timestamps only. UI paint times and inferred MCU execution
//! periods are deliberately excluded.
use super::Recording;
use crate::stream::Timing;
use serde_json::{json, Value};
use std::collections::VecDeque;

const MAX_EVENTS: usize = 64;

#[derive(Default, Clone, Copy, PartialEq)]
enum Clock {
    #[default]
    Host,
    Demo,
    Hss,
    Csv,
}

impl Clock {
    fn label(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Demo => "demo",
            Self::Hss => "hss",
            Self::Csv => "csv",
        }
    }
}

struct Event {
    from: f64,
    to: f64,
    source: Clock,
    kind: &'static str,
    count: Option<u64>,
}

#[derive(Default)]
struct Intervals {
    samples: u64,
    mean: f64,
    min: f64,
    max: f64,
    last: Option<f64>,
    max_change: Option<f64>,
}

impl Intervals {
    fn push(&mut self, dt: f64) {
        if self.samples == 0 {
            self.min = dt;
        }
        self.samples += 1;
        self.min = self.min.min(dt);
        self.max = self.max.max(dt);
        self.mean += (dt - self.mean) / self.samples as f64;
        if let Some(last) = self.last {
            self.max_change = Some(self.max_change.unwrap_or(0.).max((dt - last).abs()));
        }
        self.last = Some(dt);
    }
}

#[derive(Default)]
pub(super) struct Quality {
    clock: Clock,
    period_ms: f64,
    last_t: Option<f64>,
    last_index: Option<u64>,
    intervals: Intervals,
    overflow_origin: u64,
    overflow_seen: u64,
    late: u64,
    index_gaps: u64,
    events: VecDeque<Event>,
}

impl Quality {
    pub(super) fn from_baseline(total: u64) -> Self {
        Self {
            overflow_origin: total,
            overflow_seen: total,
            ..Self::default()
        }
    }

    pub(super) fn live(&mut self, t: f64, timing: Timing, hardware: bool) -> u64 {
        let clock = if timing.hss {
            Clock::Hss
        } else if hardware {
            Clock::Host
        } else {
            Clock::Demo
        };
        // Frames queued before the user cleared history may contain older totals.
        let missing = timing.overflow_total.saturating_sub(self.overflow_seen);
        self.overflow_seen = self.overflow_seen.max(timing.overflow_total);
        self.observe(t, clock, timing.target_ms, timing.boundary, missing);
        missing
    }

    pub(super) fn replay(&mut self, t: f64, index: Option<u64>) -> u64 {
        let gap = self
            .last_index
            .zip(index)
            .map_or(0, |(last, now)| now.saturating_sub(last).saturating_sub(1));
        self.last_index = index;
        self.observe(t, Clock::Csv, 0., false, gap);
        gap
    }

    fn observe(&mut self, t: f64, clock: Clock, period_ms: f64, boundary: bool, gap: u64) {
        let new_segment = self.clock != clock || self.period_ms != period_ms || boundary;
        if new_segment {
            self.intervals = Intervals::default();
            self.clock = clock;
            self.period_ms = period_ms;
        }
        let Some(prev) = self.last_t.replace(t) else {
            return;
        };
        if gap > 0 {
            let kind = if clock == Clock::Csv {
                self.index_gaps += 1;
                "index_gap"
            } else {
                "overflow"
            };
            self.event(prev, t, kind, Some(gap));
            self.intervals.last = None;
            return;
        }
        if new_segment {
            return;
        }
        let dt = (t - prev) * 1000.;
        if !dt.is_finite() || dt <= 0. {
            self.intervals.last = None;
            return;
        }
        self.intervals.push(dt);
        // A long interval alone says nothing about a missing frame count.
        // Use a full extra period as tolerance; do not invent a deadline for
        // maximum-throughput, HSS timestamps or external CSV recordings.
        if period_ms > 0. && dt >= 2. * period_ms {
            self.late += 1;
            self.event(prev, t, "late", None);
        }
    }

    fn event(&mut self, from: f64, to: f64, kind: &'static str, count: Option<u64>) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            from,
            to,
            source: self.clock,
            kind,
            count,
        });
    }

    fn summary(&self, overflows: u64) -> Value {
        let x = &self.intervals;
        let stats = (x.samples > 0).then(|| {
            json!({
                "intervals":x.samples, "min_ms":x.min, "mean_ms":x.mean, "max_ms":x.max,
                "max_change_ms":x.max_change,
            })
        });
        let events: Vec<_> = self
            .events
            .iter()
            .map(|e| {
                json!({
                    "from":e.from,"to":e.to,"source":e.source.label(),"kind":e.kind,"count":e.count
                })
            })
            .collect();
        json!({
            "source":self.last_t.map(|_|self.clock.label()),
            "period_ms":(self.period_ms>0.).then_some(self.period_ms),
            "late_threshold_ms":(self.period_ms>0.).then_some(2. * self.period_ms),
            "interval_stats":stats, "late_intervals":self.late,
            "queue_drops":overflows.saturating_sub(self.overflow_origin),
            "csv_index_gaps":self.index_gaps, "events":events
        })
    }
}

impl Recording {
    pub(crate) fn quality_summary(&self) -> Value {
        self.quality
            .summary(self.stream.as_ref().map_or(0, |s| s.overflows()))
    }

    pub fn sampling_quality(&self) -> String {
        self.quality_summary().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::Stream;
    use std::time::{Duration, Instant};

    #[test]
    fn period_changes_pause_and_hss_split_statistics() {
        let mut q = Quality::default();
        let mut timing = Timing {
            target_ms: 1.,
            ..Timing::default()
        };
        for t in [0., 0.001, 0.0025, 0.005] {
            q.live(t, timing, true);
        }
        let s = q.summary(0);
        let stats = &s["interval_stats"];
        assert_eq!(stats["intervals"], 3);
        assert_eq!(stats["min_ms"], 1.);
        assert_eq!(stats["max_ms"], 2.5);
        assert!((stats["mean_ms"].as_f64().unwrap() - 5. / 3.).abs() < 1e-10);
        assert_eq!(stats["max_change_ms"], 1.);
        assert_eq!(s["late_intervals"], 1);
        assert!(s["events"][0]["count"].is_null());
        timing.boundary = true;
        q.live(1., timing, true);
        assert!(q.summary(0)["interval_stats"].is_null());
        timing.boundary = false;
        timing.target_ms = 0.;
        q.live(2., timing, true);
        q.live(3., timing, true);
        timing.hss = true;
        q.live(4., timing, true);
        assert_eq!(q.summary(0)["source"], "hss");
        assert!(q.summary(0)["interval_stats"].is_null());
        assert_eq!(q.summary(0)["late_intervals"], 1);
    }

    #[test]
    fn overflows_are_counted_once_even_before_the_next_good_frame() {
        let mut q = Quality::from_baseline(7);
        let mut timing = Timing {
            target_ms: 1.,
            overflow_total: 4,
            ..Timing::default()
        };
        q.live(0., timing, false);
        assert_eq!(q.summary(11)["queue_drops"], 4);
        timing.overflow_total = 11;
        assert_eq!(q.live(0.05, timing, false), 4);
        assert_eq!(q.live(0.051, timing, false), 0);
        let s = q.summary(11);
        assert_eq!(s["late_intervals"], 0);
        assert_eq!(s["events"][0]["count"], 4);
        assert_eq!(s["events"][0]["source"], "demo");
        assert_eq!(s["interval_stats"]["intervals"], 1);
    }

    #[test]
    fn bounded_events_and_no_unknown_csv_loss_inference() {
        let mut q = Quality::default();
        for i in 0..100 {
            q.replay(i as f64, Some(2 * i));
        }
        let s = q.summary(0);
        assert_eq!(s["events"].as_array().unwrap().len(), MAX_EVENTS);
        assert_eq!(s["csv_index_gaps"], 99);
        assert_eq!(s["queue_drops"], 0);
        assert!(s["interval_stats"].is_null());
        let csv = b"Index,Time,x\n1,0,2\n2,1,3\n5,2,3\n,3,4\n7,3,5\n";
        let rec = Recording::read(&csv[..]).unwrap();
        let data = rec.quality_summary();
        assert_eq!(data["source"], "csv");
        assert_eq!(data["events"][0]["kind"], "index_gap");
        assert_eq!(data["events"][0]["count"], 2);
        assert_eq!(data["late_intervals"], 0);
        assert_eq!(data["interval_stats"]["intervals"], 2);
    }

    #[test]
    fn deferred_batch_is_retried_without_reporting_a_loss() {
        use crate::stream::{ProbeOp, Sampler, Samples, FRAME_QUEUE_CAPACITY};
        struct Batch(bool);
        impl Sampler for Batch {
            fn poll(&mut self, _: f64, _: f64, _: f64) -> Result<Samples, String> {
                if self.0 {
                    return Ok(Samples::Wait(Duration::from_millis(5)));
                }
                self.0 = true;
                Ok(Samples::Batch(
                    (0..FRAME_QUEUE_CAPACITY + 2)
                        .map(|n| (n as f64 * 0.0001, vec![n as f64]))
                        .collect(),
                ))
            }
            fn op(&mut self, _: ProbeOp) {
                unreachable!()
            }
        }
        let stream = Stream::with_sampler(|_| Ok(Batch(false)), true, true, 1., true);
        let mut rec = Recording::streaming(vec!["x".into()], stream);
        std::thread::sleep(Duration::from_millis(30));
        let until = Instant::now() + Duration::from_secs(3);
        while rec.channels[0].y.len() < FRAME_QUEUE_CAPACITY + 2 {
            assert!(rec.pump().is_empty());
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
        let q = rec.quality_summary();
        assert_eq!(q["source"], "hss");
        assert_eq!(q["queue_drops"], 0);
        assert_eq!(q["interval_stats"]["intervals"], FRAME_QUEUE_CAPACITY + 1);
        assert!(q["late_threshold_ms"].is_null());
    }

    #[test]
    fn overflow_round_trip_and_restart() {
        use crate::stream::FRAME_QUEUE_CAPACITY;
        use std::sync::mpsc;

        let (full, blocked) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let wait = Duration::from_secs(5);
        let mut n = 0;
        let stream = Stream::unpaced(move |t| {
            if n == FRAME_QUEUE_CAPACITY + 3 || n == FRAME_QUEUE_CAPACITY + 4 {
                full.send(n).unwrap();
                gate.recv_timeout(wait).map_err(|e| e.to_string())?;
            }
            n += 1;
            Ok(vec![t])
        });
        let mut rec = Recording::streaming(vec!["clock".into()], stream);
        let path = std::env::temp_dir().join(format!("ld-queue-{}.csv", std::process::id()));
        rec.record(path.to_str().unwrap()).unwrap();
        assert_eq!(
            blocked.recv_timeout(wait).unwrap(),
            FRAME_QUEUE_CAPACITY + 3
        );
        assert_eq!(rec.quality_summary()["queue_drops"], 3);
        let until = Instant::now() + wait;
        while rec.capture_rows() < FRAME_QUEUE_CAPACITY as u64 {
            assert!(rec.pump().is_empty());
            assert!(Instant::now() < until);
        }
        resume.send(()).unwrap();
        assert_eq!(
            blocked.recv_timeout(wait).unwrap(),
            FRAME_QUEUE_CAPACITY + 4
        );
        assert!(rec.pump().is_empty());
        assert_eq!(rec.capture_rows(), FRAME_QUEUE_CAPACITY as u64 + 1);
        let summary = rec.quality_summary();
        assert_eq!(summary["events"][0]["kind"], "overflow");
        assert_eq!(summary["events"][0]["count"], 3);
        rec.end_capture().unwrap();
        rec.run(false);
        rec.run(true);
        assert_eq!(rec.quality_summary()["queue_drops"], 0);
        resume.send(()).unwrap();
        rec.disconnect_in_place();
        assert!(rec.quality_summary()["source"].is_null());

        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let replay = Recording::read(&bytes[..]).unwrap().quality_summary();
        assert_eq!(replay["events"][0]["kind"], "index_gap");
        assert_eq!(replay["events"][0]["count"], 3);
        assert_eq!(replay["events"][0]["from"], summary["events"][0]["from"]);
        assert_eq!(replay["events"][0]["to"], summary["events"][0]["to"]);
    }
}
