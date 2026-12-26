use super::*;
use crate::calendar::Boundary;
use crate::hooks::{HookHost, HookPoint};
use crate::toy::{pond, PondWorld, Ponds, Tide, FEED, HIGH_TIDE, REST, TELL, TIDE};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<String>>>;

/// Emits an event of kind `.1` when it runs.
struct Emitter(&'static str, &'static str);

impl System<Ponds> for Emitter {
    fn id(&self) -> &str {
        self.0
    }
    fn run(&mut self, ctx: &mut TickCtx<'_, Ponds>) {
        ctx.emit(self.1, Canon::str(self.0));
    }
}

/// Listens to splashes, and splashes when it hears one.
struct Listener(Log);

impl HookHost<Ponds> for Listener {
    fn ask(&mut self, _: &'static HookPoint, _: &PondWorld, _: EntityId) -> Vec<i64> {
        Vec::new()
    }
}

impl PackHost<Ponds> for Listener {
    fn listens(&self, kind: &str) -> bool {
        kind == "splash"
    }
    fn deliver(&mut self, ctx: &mut TickCtx<'_, Ponds>, events: &[Event]) {
        for e in events {
            let from = e.detail.as_str().unwrap();
            self.0.lock().unwrap().push(format!("{from}@{}", e.tick));
        }
        ctx.emit("splash", Canon::str("handler"));
    }
}

fn add(p: &mut Pipeline<Ponds>, slot: Slot, at: Placement, pace: Cadence, s: Emitter) {
    p.add_extension(slot, at, pace, Box::new(s)).unwrap();
}

fn run(p: &mut Pipeline<Ponds>, tick: u64, hooks: &mut Hooks<Ponds>) -> TickReport<Ponds> {
    let mut report = TickReport::new(tick, Tide(tick));
    p.run(&mut pond(&[]), &mut report, &mut (), hooks, true);
    report
}

#[test]
fn slots_run_in_order_with_extensions_around_them_when_they_are_due() {
    let mut p: Pipeline<Ponds> = Pipeline::new();
    use Placement::{After, Before};
    add(&mut p, REST, After, Cadence::TICK, Emitter("k.z", "a"));
    add(&mut p, FEED, After, Cadence::TICK, Emitter("k.late", "a"));
    add(&mut p, FEED, After, Cadence::TICK, Emitter("k.early", "a"));
    add(
        &mut p,
        FEED,
        Before,
        Cadence::At(HIGH_TIDE),
        Emitter("k.tide", "a"),
    );
    // After one slot in registration order, not by name.
    let all = ["k.tide", "Feed", "k.late", "k.early", "Tell", "Rest", "k.z"];
    assert_eq!(p.order(), all);
    assert_eq!(run(&mut p, TIDE, &mut None).ran, all);
    let ordinary = run(&mut p, TIDE + 1, &mut None);
    assert_eq!(ordinary.ran, ["Feed", "k.late", "k.early", "Tell", "k.z"]);
    assert_eq!(ordinary.events.len(), 3);
    assert_eq!(
        p.describe().first().unwrap(),
        &("k.tide".to_owned(), "before", Cadence::At(HIGH_TIDE))
    );

    assert!(p.remove_extension("k.late"));
    assert!(!p.remove_extension("k.late"));
    assert!(!p.remove_extension("Feed"), "built-in slots stay");
    p.set_builtin(FEED, Box::new(Emitter("Feed2", "a")));
    assert_eq!(
        p.order(),
        ["k.tide", "Feed2", "k.early", "Tell", "Rest", "k.z"]
    );
}

#[test]
fn an_extension_needs_its_own_id_and_a_slot_and_boundary_of_this_game() {
    let mut p: Pipeline<Ponds> = Pipeline::new();
    let mut try_add = |slot: Slot, id| {
        p.add_extension(
            slot,
            Placement::After,
            Cadence::TICK,
            Box::new(Emitter(id, "a")),
        )
    };
    assert_eq!(try_add(FEED, "k.x"), Ok(()));
    let taken = |id: &str| Err(RegisterError::DuplicateId(id.to_owned()));
    assert_eq!(try_add(REST, "k.x"), taken("k.x"));
    assert_eq!(try_add(REST, "Tell"), taken("Tell"));
    assert_eq!(
        try_add(Slot::new(9, "MovementSystem"), "k.y"),
        Err(RegisterError::UnknownSlot("MovementSystem"))
    );
    let dawn = Cadence::At(Boundary::new("dawn"));
    let late = Box::new(Emitter("k.z", "a"));
    let r = p.add_extension(FEED, Placement::After, dawn, late);
    assert_eq!(r, Err(RegisterError::UnknownBoundary("dawn")));
    assert_eq!(p.order(), ["Feed", "k.x", "Tell", "Rest"]);
}

#[test]
fn packs_hear_the_events_from_before_the_event_system_and_only_those() {
    let mut p: Pipeline<Ponds> = Pipeline::new();
    use Placement::{After, Before};
    add(
        &mut p,
        FEED,
        Before,
        Cadence::TICK,
        Emitter("one", "splash"),
    );
    add(
        &mut p,
        FEED,
        After,
        Cadence::TICK,
        Emitter("other", "ripple"),
    );
    add(
        &mut p,
        TELL,
        Before,
        Cadence::TICK,
        Emitter("two", "splash"),
    );
    add(
        &mut p,
        TELL,
        After,
        Cadence::TICK,
        Emitter("three", "splash"),
    );
    let log = Log::default();
    let mut hooks: Hooks<Ponds> = Some(Box::new(Listener(Arc::clone(&log))));
    let first = run(&mut p, 7, &mut hooks);
    assert_eq!(
        first.events.len(),
        5,
        "the handler's own splash is recorded"
    );
    run(&mut p, 8, &mut hooks);
    assert_eq!(*log.lock().unwrap(), ["one@7", "two@7", "one@8", "two@8"]);
    assert!(hooks.is_some(), "the host is put back");
}

#[test]
fn the_game_sees_every_event_a_system_emits() {
    let mut p: Pipeline<Ponds> = Pipeline::new();
    let at = Placement::After;
    add(&mut p, FEED, at, Cadence::TICK, Emitter("one", "splash"));
    add(&mut p, REST, at, Cadence::TICK, Emitter("two", "splash"));
    let mut w = pond(&[]);
    p.run(
        &mut w,
        &mut TickReport::new(1, Tide(1)),
        &mut (),
        &mut None,
        false,
    );
    assert_eq!(w.rng_counters.get("splashes"), Some(&2));
}
