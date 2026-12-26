use super::*;
use crate::canon::Canon;
use crate::hooks::{HookHost, HookPoint};
use crate::pipeline::{Cadence, Placement, System, TickCtx};
use crate::toy::{pond, PondWorld, Ponds, Rain, Stock, FEED, FISH};
use proptest::prelude::*;

fn sim(grams: &[i64]) -> Sim<Ponds> {
    Sim::new(pond(grams), Pipeline::new())
}

fn stock(grams: i64) -> SimInput<Ponds> {
    SimInput::Command {
        actor: None,
        cmd: Stock(grams),
    }
}

fn fish(n: u32) -> EntityId {
    EntityId::new(FISH, n)
}

#[test]
fn inputs_apply_on_their_tick_before_the_systems_of_that_step() {
    let mut s = sim(&[100]);
    s.submit(3, stock(50)).unwrap();
    s.submit(3, SimInput::SettingChange(Rain(2))).unwrap();
    s.run_ticks(3).unwrap();
    assert_eq!(s.world().game.total, 100);
    let r = s.step().unwrap();
    assert_eq!((r.tick, r.inputs_applied), (4, 2));
    assert_eq!(r.events[0].kind, "fish.stocked");
    assert_eq!(r.events[0].tick, 3, "stamped with the tick it applied on");
    assert_eq!(s.world().game.total, 154, "both fish gained 2");
    assert_eq!(s.applied_inputs().len(), 2);
    assert!(s.submit(3, stock(1)).is_err());
    s.submit_now(stock(0)).unwrap();
    assert_eq!(s.step().unwrap().events[0].kind, "input_rejected");
}

#[test]
fn the_state_hash_is_recorded_at_the_checkpoints_of_the_calendar() {
    let mut s = sim(&[100]);
    s.submit(0, SimInput::SettingChange(Rain(1))).unwrap();
    for tick in 1..=25 {
        let r = s.step().unwrap();
        let expected = (tick % 10 == 0).then(|| s.world().state_hash());
        assert_eq!(r.checkpoint, expected, "tick {tick}");
    }
    let got: Vec<_> = s.checkpoints().iter().map(|c| (c.period, c.tick)).collect();
    assert_eq!(got, [(1, 10), (2, 20)]);
}

struct Flood;

impl System<Ponds> for Flood {
    fn id(&self) -> &str {
        "flood"
    }
    fn run(&mut self, ctx: &mut TickCtx<'_, Ponds>) {
        ctx.emit("flood", Canon::Null);
    }
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "invalid events: [\"flood at 1\"]")]
fn a_bad_event_stops_a_debug_build() {
    let mut p = Pipeline::new();
    p.add_extension(FEED, Placement::After, Cadence::TICK, Box::new(Flood))
        .unwrap();
    let _ = Sim::new(pond(&[]), p).step();
}

/// Answers every question with the subject's number (and the other's).
struct Oracle(u32);

impl HookHost<Ponds> for Oracle {
    fn ask(&mut self, _: &'static HookPoint, _: &PondWorld, _: EntityId) -> Vec<i64> {
        panic!("explaining must not ask")
    }
    fn explain(
        &mut self,
        _: &'static HookPoint,
        _: &PondWorld,
        who: EntityId,
    ) -> Vec<(String, i64)> {
        vec![("koi".into(), i64::from(who.counter()))]
    }
    fn explain_about(
        &mut self,
        _: &'static HookPoint,
        _: &PondWorld,
        who: EntityId,
        other: EntityId,
    ) -> Vec<(String, i64)> {
        let diff = i64::from(who.counter()) - i64::from(other.counter());
        vec![("koi".into(), diff)]
    }
    fn take_overruns(&mut self) -> Vec<Overrun> {
        self.0 += 1;
        vec![Overrun {
            pack: "koi".into(),
            reason: format!("trip {}", self.0),
        }]
    }
}

impl PackHost<Ponds> for Oracle {}

#[test]
fn hooks_are_explained_point_by_point() {
    let mut s = sim(&[1, 2]);
    assert!(s.explain_hooks(fish(1)).is_empty(), "no host, no answers");
    assert!(s.take_overruns().is_empty());
    s.set_hooks(Some(Box::new(Oracle(0))));
    let one = s.explain_hooks(fish(2));
    assert_eq!(one.len(), 1, "the pair question is not asked here");
    assert_eq!((one[0].point, one[0].resolved), ("fish.appetite", 2));
    let pair = s.explain_hooks_about(fish(1), fish(2));
    assert_eq!((pair[0].point, pair[0].resolved), ("fish.trust", -1));
    assert!(
        s.explain_hooks_about(fish(1), fish(1)).is_empty(),
        "an answer that changes nothing is left out"
    );
    assert_eq!(s.take_overruns()[0].reason, "trip 1");
}

proptest! {
    #[test]
    fn splitting_a_run_anywhere_gives_the_same_result(
        split in 0u64..60,
        inputs in proptest::collection::vec((0u64..70, 1i64..500), 0..8),
    ) {
        let start = || {
            let mut s = sim(&[100]);
            s.submit(0, SimInput::SettingChange(Rain(3))).unwrap();
            for (t, g) in &inputs {
                s.submit(*t, stock(*g)).unwrap();
            }
            s
        };
        let mut whole = start();
        whole.run_ticks(60).unwrap();
        let mut part = start();
        part.run_ticks(split).unwrap();
        let mut rest = Sim::restore(part.snapshot(), Pipeline::new());
        rest.run_ticks(60 - split).unwrap();
        prop_assert_eq!(rest.snapshot(), whole.snapshot());
    }
}
