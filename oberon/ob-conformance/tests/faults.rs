//! The suite has to catch a broken game, so here are some: one counter game, honest and broken in the ways a
//! real one goes wrong.

use ob_conformance::{check, Subject, CHECKS};
use ob_kernel::calendar::{Boundary, Cadence, Calendar};
use ob_kernel::canon::{Canon, CanonError, ToCanon};
use ob_kernel::event::Event;
use ob_kernel::game::{Game, StateModule, StateTable};
use ob_kernel::id::KindSet;
use ob_kernel::input::{GameInput, NoInput, SimInput};
use ob_kernel::pipeline::{System, TickCtx};
use ob_kernel::read::Reader;
use ob_kernel::rng::StreamSet;
use ob_kernel::slot::{Slot, SlotSet};
use ob_kernel::world::{RestoreError, World};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Count {
    value: i64,
    /// Not one of the tables: right only as long as it stays zero.
    forgotten: i64,
}

impl StateModule for Count {
    fn tables(&self) -> Vec<(&'static str, StateTable<'_>)> {
        vec![("value", StateTable::Value(&self.value))]
    }

    fn read(r: &Reader<'_>) -> Result<Count, RestoreError> {
        Ok(Count {
            value: r.child("value")?.reader().i64()?,
            forgotten: 0,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Add(i64);

impl ToCanon for Add {
    fn to_canon(&self) -> Canon {
        Canon::map([("add", self.0.to_canon())])
    }
}

impl<G: Game<State = Count>> GameInput<G> for Add {
    fn from_canon(c: &Canon) -> Result<Add, CanonError> {
        let n = c.field("add")?.as_i64();
        n.map(Add).ok_or_else(|| CanonError::new("not a number"))
    }

    fn apply(&self, w: &mut World<G>, _: Option<&G::Content>, _: u64, _: &mut Vec<Event>) {
        w.game.value += self.0;
    }
}

const SLOT: Slot = Slot::new(1, "Tally");

/// Adds something every tick.
struct Tally<F>(F);

impl<G: Game<State = Count>, F: FnMut(&mut Count) + Send> System<G> for Tally<F> {
    fn id(&self) -> &str {
        SLOT.name()
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, G>) {
        (self.0)(&mut ctx.world.game);
    }
}

/// Every twenty ticks a round ends.
const ROUND: Boundary = Boundary::new("round");

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Rounds(u64);

impl<G: Game> Calendar<G> for Rounds {
    const BOUNDARIES: &'static [Boundary] = &[ROUND];
    const CHECKPOINT: Boundary = ROUND;

    fn read(world: &World<G>) -> Rounds {
        Rounds(world.clock.tick())
    }
    fn crossed(&self, boundary: Boundary) -> bool {
        boundary == ROUND && self.0.is_multiple_of(20)
    }
    fn period(&self) -> u64 {
        self.0 / 20
    }
}

macro_rules! game {
    ($name:ident, $tally:expr) => {
        #[derive(Copy, Clone, Debug, PartialEq, Eq)]
        struct $name;

        impl Game for $name {
            type State = Count;
            type Command = Add;
            type Setting = NoInput;
            type Content = ();
            type Services = ();
            type Registries = ();
            type Calendar = Rounds;
            const SCHEMA_VERSION: u32 = 1;
            const HASH_DOMAIN: &'static str = "count-v1";
            const REPLAY_FORMAT: &'static str = "count-replay";
            const REPLAY_VERSION: u32 = 1;
            const PROFILE: &'static str = "count";

            fn kinds() -> &'static KindSet {
                static SET: OnceLock<KindSet> = OnceLock::new();
                SET.get_or_init(|| KindSet::new([]).unwrap())
            }
            fn streams() -> &'static StreamSet {
                static SET: OnceLock<StreamSet> = OnceLock::new();
                SET.get_or_init(|| StreamSet::new([]).unwrap())
            }
            fn slots() -> &'static SlotSet {
                static SET: OnceLock<SlotSet> = OnceLock::new();
                SET.get_or_init(|| SlotSet::new([SLOT]).unwrap())
            }
            fn system(_: Slot, _: &()) -> (Cadence, Box<dyn System<$name>>) {
                (Cadence::TICK, Box::new(Tally($tally)))
            }
        }
    };
}

fn failed<G: Game<State = Count, Command = Add, Content = ()>>(
    untouched: &'static [&'static str],
) -> Vec<&'static str> {
    let add = |n| SimInput::Command {
        actor: None,
        cmd: Add(n),
    };
    let subject = Subject::<G> {
        seed: "count".into(),
        content: None,
        inputs: vec![(3, add(5)), (50, add(-2))],
        extra: (31, add(1)),
        ticks: 90,
        untouched,
        settle: |_| {},
    };
    match check(&subject) {
        Ok(n) => {
            assert_eq!(n, CHECKS.len());
            Vec::new()
        }
        Err(f) => f.into_iter().map(|f| f.check).collect(),
    }
}

game!(Honest, |c: &mut Count| c.value += 1);

#[test]
fn an_honest_game_passes() {
    assert_eq!(failed::<Honest>(&[]), Vec::<&str>::new());
    assert_eq!(
        failed::<Honest>(&["value"]),
        ["coverage"],
        "a table said to be idle that changes is reported too"
    );
}

game!(KeepsState, {
    let mut calls = 0;
    move |c: &mut Count| {
        calls += 1;
        c.value += calls;
    }
});

#[test]
fn a_system_that_keeps_state_of_its_own_is_caught() {
    let f = failed::<KeepsState>(&[]);
    for check in [
        "stopping and resuming",
        "saving and loading",
        "trimmed replay",
        "shadow verification",
    ] {
        assert!(f.contains(&check), "{check}: {f:?}");
    }
    assert!(!f.contains(&"same seed, same run"), "{f:?}");
}

game!(ForgetsField, |c: &mut Count| {
    c.value += 1;
    c.forgotten += 1;
});

#[test]
fn a_field_that_is_not_saved_is_caught() {
    assert_eq!(failed::<ForgetsField>(&[]), ["saving and loading"]);
}

static OUTSIDE: AtomicI64 = AtomicI64::new(0);
game!(LooksOutside, |c: &mut Count| {
    c.value += OUTSIDE.fetch_add(1, Ordering::Relaxed)
});

#[test]
fn a_game_that_reads_something_outside_the_world_is_caught() {
    let f = failed::<LooksOutside>(&[]);
    assert!(f.contains(&"same seed, same run"), "{f:?}");
    assert!(f.contains(&"replay"), "{f:?}");
}

game!(DoesNothing, |_: &mut Count| {});

#[test]
fn a_run_that_proves_nothing_about_a_table_is_refused() {
    let idle = Subject::<DoesNothing> {
        seed: String::new(),
        content: None,
        inputs: Vec::new(),
        extra: (
            31,
            SimInput::Command {
                actor: None,
                cmd: Add(0),
            },
        ),
        ticks: 90,
        untouched: &[],
        settle: |_| {},
    };
    let f: Vec<_> = check(&idle).unwrap_err().iter().map(|f| f.check).collect();
    assert_eq!(f, ["coverage", "replay", "bisect"]);
}
