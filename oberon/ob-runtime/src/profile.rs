//! A per-system tick profiler (Blueprint §19, milestone 0.8 profiling pass).
//!
//! The core never reads a clock, so timing lives here: [`Profiler`] implements the pipeline's
//! [`SystemProbe`] with `Instant`, and a [`crate::keyframes::SimFactory`] built with a profiler installs it
//! on every pipeline it creates. The overlay shows the same numbers per frame; `pg profile` prints them for
//! a headless run. Profiling adds a lock per system call, so it is a dev mode, not the default.

use ob_kernel::pipeline::SystemProbe;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub calls: u64,
    pub total: Duration,
    pub max: Duration,
}

#[derive(Default)]
struct Data {
    systems: BTreeMap<String, Stat>,
    started: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct Profiler {
    data: Arc<Mutex<Data>>,
}

struct Probe {
    data: Arc<Mutex<Data>>,
}

impl SystemProbe for Probe {
    fn begin(&mut self, _system: &str) {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).started = Some(Instant::now());
    }

    fn end(&mut self, system: &str) {
        let mut d = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = d.started.take() {
            let took = t.elapsed();
            let s = d.systems.entry(system.to_owned()).or_default();
            s.calls += 1;
            s.total += took;
            s.max = s.max.max(took);
        }
    }
}

/// Rows of a report, slowest total first.
#[derive(Clone, Debug, Default)]
pub struct ProfileReport {
    pub rows: Vec<(String, Stat)>,
    pub total: Duration,
}

impl Profiler {
    pub fn new() -> Profiler {
        Profiler::default()
    }

    /// A probe feeding this profiler (install with `Pipeline::set_probe`).
    pub fn probe(&self) -> Box<dyn SystemProbe> {
        Box::new(Probe {
            data: Arc::clone(&self.data),
        })
    }

    pub fn report(&self) -> ProfileReport {
        let d = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let mut rows: Vec<(String, Stat)> =
            d.systems.iter().map(|(k, v)| (k.clone(), *v)).collect();
        rows.sort_by(|a, b| b.1.total.cmp(&a.1.total).then_with(|| a.0.cmp(&b.0)));
        let total = rows.iter().map(|r| r.1.total).sum();
        ProfileReport { rows, total }
    }

    pub fn reset(&self) {
        *self.data.lock().unwrap_or_else(|e| e.into_inner()) = Data::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{factory, world};

    #[test]
    fn a_profiled_run_times_every_system_that_ran() {
        let prof = Profiler::new();
        let mut sim = factory(1)
            .with_profiler(Some(prof.clone()))
            .new_sim(world());
        sim.run_ticks(600).unwrap();
        let r = prof.report();
        let calls = |name: &str| r.rows.iter().find(|(n, _)| n == name).map(|(_, s)| s.calls);
        assert_eq!(calls("Weather"), Some(10), "once a day");
        assert_eq!(calls("Growth"), Some(40), "four times a day");
        assert_eq!(calls("Packs"), Some(600), "every tick");
        assert!(r
            .rows
            .iter()
            .all(|(_, s)| s.total >= s.max && r.total >= s.total));
        // Sorted slowest first.
        assert!(r.rows.windows(2).all(|w| w[0].1.total >= w[1].1.total));
        prof.reset();
        assert!(prof.report().rows.is_empty());
    }

    #[test]
    fn profiling_does_not_change_the_simulation() {
        let run = |profiler| {
            let mut sim = factory(1).with_profiler(profiler).new_sim(world());
            sim.run_ticks(3_000).unwrap();
            sim.world().state_hash()
        };
        assert_eq!(run(None), run(Some(Profiler::new())));
    }
}
