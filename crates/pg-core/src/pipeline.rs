//! Playground's tick (Blueprint §6.2): its thirteen slots, what runs in them and how often. The runner that puts
//! extension systems (from content packs) between them is the kernel's (`ob_kernel::pipeline`).

use crate::action::ActionRegistry;
use crate::activity::{
    ActivitySystem, CommitmentSystem, DayPlannerSystem, NoPlans, PlanSource,
    ReservationActivatorSystem, TaskPlannerSystem,
};
use crate::map::MoveCosts;
use crate::movement::MovementSystem;
use crate::path::{BatchExecutor, PathCache, SerialExecutor};
use crate::time::TimeFlags;
use crate::world::Playground;
use std::sync::{Arc, OnceLock};

pub use ob_kernel::event::Event;
pub use ob_kernel::pipeline::{
    EventSystem, Idle, Placement, RegisterError, Slot, SlotSet, System, SystemProbe,
};

pub type Pipeline = ob_kernel::pipeline::Pipeline<Playground>;
pub type TickCtx<'a> = ob_kernel::pipeline::TickCtx<'a, Playground>;
pub type TickReport = ob_kernel::pipeline::TickReport<Playground>;

/// The built-in slots, in execution order. The discriminant is the order.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SystemSlot {
    Needs = 1,
    Mood = 2,
    DayPlanner = 3,
    Commitment = 4,
    ReservationActivator = 5,
    TaskPlanner = 6,
    Movement = 7,
    Activity = 8,
    Conversation = 9,
    Memory = 10,
    Relationship = 11,
    Event = 12,
    Maintenance = 13,
}

impl SystemSlot {
    pub const ALL: [SystemSlot; 13] = [
        SystemSlot::Needs,
        SystemSlot::Mood,
        SystemSlot::DayPlanner,
        SystemSlot::Commitment,
        SystemSlot::ReservationActivator,
        SystemSlot::TaskPlanner,
        SystemSlot::Movement,
        SystemSlot::Activity,
        SystemSlot::Conversation,
        SystemSlot::Memory,
        SystemSlot::Relationship,
        SystemSlot::Event,
        SystemSlot::Maintenance,
    ];

    /// The name used by packs and the dev tools (`NeedsSystem`, …).
    pub const fn name(self) -> &'static str {
        match self {
            SystemSlot::Needs => "NeedsSystem",
            SystemSlot::Mood => "MoodSystem",
            SystemSlot::DayPlanner => "DayPlanner",
            SystemSlot::Commitment => "CommitmentSystem",
            SystemSlot::ReservationActivator => "ReservationActivator",
            SystemSlot::TaskPlanner => "TaskPlanner",
            SystemSlot::Movement => "MovementSystem",
            SystemSlot::Activity => "ActivitySystem",
            SystemSlot::Conversation => "ConversationSystem",
            SystemSlot::Memory => "MemorySystem",
            SystemSlot::Relationship => "RelationshipSystem",
            SystemSlot::Event => "EventSystem",
            SystemSlot::Maintenance => "Maintenance",
        }
    }

    pub fn from_name(name: &str) -> Option<SystemSlot> {
        SystemSlot::ALL.into_iter().find(|s| s.name() == name)
    }

    /// This slot as the kernel's [`Slot`]: the run position is the discriminant, the name is `name()`.
    pub const fn slot(self) -> Slot {
        Slot::new(self as u8 as u16, self.name())
    }

    /// Playground's slots as the kernel's validated set.
    pub fn slot_set() -> &'static SlotSet {
        static SET: OnceLock<SlotSet> = OnceLock::new();
        // The thirteen declarations are distinct (`playground_slots_are_pinned_and_form_a_valid_set` proves
        // it), so the empty fallback is unreachable; the kernel's declaration check would report it.
        SET.get_or_init(|| {
            SlotSet::new(SystemSlot::ALL.into_iter().map(SystemSlot::slot)).unwrap_or_default()
        })
    }

    /// The slot's cadence from the Blueprint's pipeline table. Event-driven slots (Memory,
    /// Relationship) are driven from the day boundary and by events until those exist.
    pub const fn cadence(self) -> Cadence {
        match self {
            SystemSlot::Needs | SystemSlot::Mood => Cadence::Minute,
            SystemSlot::DayPlanner | SystemSlot::Memory => Cadence::Day,
            SystemSlot::Commitment | SystemSlot::ReservationActivator => Cadence::Slot,
            // The built-in EventSystem delivers each tick's events (API 0.2, D-096); S8's preset and rolled
            // events will run inside it on their own boundaries.
            SystemSlot::Event
            | SystemSlot::TaskPlanner
            | SystemSlot::Movement
            | SystemSlot::Activity
            | SystemSlot::Conversation
            | SystemSlot::Relationship
            | SystemSlot::Maintenance => Cadence::Tick,
        }
    }
}

impl From<SystemSlot> for Slot {
    fn from(s: SystemSlot) -> Slot {
        s.slot()
    }
}

/// How often a system runs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cadence {
    Tick,
    Minute,
    Slot,
    Day,
}

impl Cadence {
    pub const fn due(self, flags: &TimeFlags) -> bool {
        match self {
            Cadence::Tick => true,
            Cadence::Minute => flags.minute,
            Cadence::Slot => flags.slot,
            Cadence::Day => flags.new_day,
        }
    }
}

/// Derived, shared services for systems: how to solve path batches, the path cache and the movement cost
/// table. None of it is saved or hashed, and none of it can change a result, only how fast it is computed.
pub struct Services {
    pub exec: Box<dyn BatchExecutor>,
    pub paths: PathCache,
    pub costs: MoveCosts,
}

impl Default for Services {
    fn default() -> Self {
        Services {
            exec: Box::new(SerialExecutor),
            paths: PathCache::default(),
            costs: MoveCosts::default(),
        }
    }
}

/// What Playground's systems are built from: the action registry the task planner and the activity system use.
pub struct Registries {
    pub actions: Arc<ActionRegistry>,
}

impl Default for Registries {
    fn default() -> Self {
        Registries {
            actions: Arc::new(ActionRegistry::builtin()),
        }
    }
}

/// The system that ships in a built-in slot: the real behaviour systems, and no-ops for the slots whose
/// systems arrive in later milestones.
fn builtin_system(
    slot: SystemSlot,
    plans: &Arc<dyn PlanSource>,
    registry: &Arc<ActionRegistry>,
) -> Box<dyn System<Playground>> {
    match slot {
        SystemSlot::DayPlanner => Box::new(DayPlannerSystem::new(Arc::clone(plans))),
        SystemSlot::Commitment => Box::new(CommitmentSystem::new(None)),
        SystemSlot::ReservationActivator => {
            Box::new(ReservationActivatorSystem::new(Arc::clone(plans)))
        }
        SystemSlot::TaskPlanner => Box::new(TaskPlannerSystem::new(Arc::clone(registry))),
        SystemSlot::Movement => Box::new(MovementSystem),
        SystemSlot::Activity => Box::new(ActivitySystem::new(Arc::clone(registry), None)),
        SystemSlot::Event => Box::new(EventSystem(SystemSlot::Event.name())),
        // Needs, Mood, Conversation and Memory get their real systems when game data is installed
        // (`life::install`). Relationship and Maintenance are extension-only anchors (Blueprint §6.2, D-096):
        // relationship change happens inside the conversation and activity systems, and the script host's
        // bookkeeping and pack systems attach after Maintenance.
        other => Box::new(Idle(other.name())),
    }
}

/// The system of `slot` in a pipeline whose planner takes its inputs from `plans`.
pub(crate) fn system_for(
    slot: Slot,
    plans: &Arc<dyn PlanSource>,
    registries: &Registries,
) -> (Cadence, Box<dyn System<Playground>>) {
    match SystemSlot::from_name(slot.name()) {
        Some(s) => (s.cadence(), builtin_system(s, plans, &registries.actions)),
        // Not reachable: the kernel only asks about the slots of `SystemSlot::slot_set`.
        None => (Cadence::Tick, Box::new(Idle(slot.name()))),
    }
}

/// [`system_for`] without a plan source: the systems of `Pipeline::new()`.
pub(crate) fn default_system(
    slot: Slot,
    registries: &Registries,
) -> (Cadence, Box<dyn System<Playground>>) {
    let plans: Arc<dyn PlanSource> = Arc::new(NoPlans);
    system_for(slot, &plans, registries)
}

/// What only a Playground pipeline has: a source of plans, and the action registry.
pub trait TownPipeline: Sized {
    /// A pipeline whose planner takes its inputs from `source`.
    fn with_plan_source(plans: Arc<dyn PlanSource>) -> Self;

    /// A pipeline with its own action registry (the built-ins plus whatever has been registered).
    fn with_actions(plans: Arc<dyn PlanSource>, registry: Arc<ActionRegistry>) -> Self;

    /// The action registry the task planner and the activity system use.
    fn actions(&self) -> &Arc<ActionRegistry>;

    /// Replaces the action registry (the built-ins plus pack actions, frozen) and rebuilds the two built-in
    /// systems that hold it, the TaskPlanner and the ActivitySystem. The script host calls this when packs
    /// registered actions; it must happen before game data is installed (`Sim::with_content`), which builds
    /// its own systems from [`TownPipeline::actions`].
    fn replace_actions(&mut self, registry: Arc<ActionRegistry>);
}

impl TownPipeline for Pipeline {
    fn with_plan_source(plans: Arc<dyn PlanSource>) -> Pipeline {
        Pipeline::assemble(Registries::default(), |slot, r| system_for(slot, &plans, r))
    }

    fn with_actions(plans: Arc<dyn PlanSource>, actions: Arc<ActionRegistry>) -> Pipeline {
        Pipeline::assemble(Registries { actions }, |slot, r| {
            system_for(slot, &plans, r)
        })
    }

    fn actions(&self) -> &Arc<ActionRegistry> {
        &self.registries().actions
    }

    fn replace_actions(&mut self, registry: Arc<ActionRegistry>) {
        self.set_builtin(
            SystemSlot::TaskPlanner,
            Box::new(TaskPlannerSystem::new(Arc::clone(&registry))),
        );
        self.set_builtin(
            SystemSlot::Activity,
            Box::new(ActivitySystem::new(Arc::clone(&registry), None)),
        );
        self.set_registries(Registries { actions: registry });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon::Canon;
    use crate::id::EntityId;
    use crate::time::{flags_for, SlotMinutes};
    use crate::world::WorldState;
    use std::sync::{Arc, Mutex};

    /// The run positions and names are what packs and saved traces refer to: a change is a format break.
    #[test]
    fn playground_slots_are_pinned_and_form_a_valid_set() {
        let set = SystemSlot::slot_set();
        let got: Vec<(u16, &str)> = set.iter().map(|s| (s.order(), s.name())).collect();
        let expected: Vec<(u16, &str)> = (1u16..)
            .zip(SystemSlot::ALL)
            .map(|(n, s)| (n, s.name()))
            .collect();
        assert_eq!(got, expected);
        assert_eq!(set.len(), 13);
        assert_eq!(
            set.from_name("MovementSystem"),
            Some(SystemSlot::Movement.slot())
        );
        assert_eq!(got.first(), Some(&(1, "NeedsSystem")));
        assert_eq!(got.last(), Some(&(13, "Maintenance")));
    }

    struct Recorder {
        id: String,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl System<Playground> for Recorder {
        fn id(&self) -> &str {
            &self.id
        }
        fn run(&mut self, _ctx: &mut TickCtx<'_>) {
            self.log.lock().unwrap().push(self.id.clone());
        }
    }

    fn rec(id: &str, log: &Arc<Mutex<Vec<String>>>) -> Box<dyn System<Playground>> {
        Box::new(Recorder {
            id: id.to_owned(),
            log: Arc::clone(log),
        })
    }

    fn run_at(p: &mut Pipeline, tick: u64) -> TickReport {
        let flags = flags_for(tick, SlotMinutes::DEFAULT);
        let mut world = WorldState::new("t", "s");
        let mut report = TickReport::new(tick, flags);
        p.run(
            &mut world,
            &mut report,
            &mut Services::default(),
            &mut None,
            true,
        );
        report
    }

    #[test]
    fn builtin_slots_are_in_the_blueprint_order() {
        let names: Vec<_> = Pipeline::new().order();
        assert_eq!(
            names,
            [
                "NeedsSystem",
                "MoodSystem",
                "DayPlanner",
                "CommitmentSystem",
                "ReservationActivator",
                "TaskPlanner",
                "MovementSystem",
                "ActivitySystem",
                "ConversationSystem",
                "MemorySystem",
                "RelationshipSystem",
                "EventSystem",
                "Maintenance",
            ]
        );
    }

    /// Emits one event of its kind whenever it runs.
    struct Emitter(&'static str, &'static str);

    impl System<Playground> for Emitter {
        fn id(&self) -> &str {
            self.0
        }
        fn run(&mut self, ctx: &mut TickCtx<'_>) {
            ctx.emit(self.1, Canon::map([("from", Canon::str(self.0))]));
        }
    }

    /// A host that listens to `listen` and records what the EventSystem hands it.
    struct Listener {
        listen: &'static str,
        got: Arc<Mutex<Vec<String>>>,
    }

    impl crate::hooks::HookHost<crate::world::Playground> for Listener {
        fn ask(
            &mut self,
            _p: &'static pg_api::HookPoint,
            _w: &WorldState,
            _s: EntityId,
        ) -> Vec<i64> {
            Vec::new()
        }
    }

    impl crate::hooks::PackHost<Playground> for Listener {
        fn listens(&self, kind: &str) -> bool {
            kind == self.listen
        }
        fn deliver(&mut self, ctx: &mut TickCtx<'_>, events: &[Event]) {
            for e in events {
                self.got.lock().unwrap().push(format!(
                    "{}@{} from {}",
                    e.kind,
                    e.tick,
                    e.detail.get("from").and_then(Canon::as_str).unwrap_or("?")
                ));
            }
            // A handler's own output is not fed back to it in the same tick.
            ctx.emit("x.ping", Canon::map([("from", Canon::str("handler"))]));
        }
    }

    #[test]
    fn the_event_system_delivers_the_events_emitted_before_it_each_tick() {
        let mut p = Pipeline::new();
        p.add_extension(
            SystemSlot::Needs,
            Placement::Before,
            Cadence::Tick,
            Box::new(Emitter("early", "x.ping")),
        )
        .unwrap();
        p.add_extension(
            SystemSlot::Event,
            Placement::Before,
            Cadence::Tick,
            Box::new(Emitter("late_but_before", "x.ping")),
        )
        .unwrap();
        p.add_extension(
            SystemSlot::Event,
            Placement::After,
            Cadence::Tick,
            Box::new(Emitter("after", "x.ping")),
        )
        .unwrap();
        p.add_extension(
            SystemSlot::Needs,
            Placement::After,
            Cadence::Tick,
            Box::new(Emitter("other_kind", "x.pong")),
        )
        .unwrap();
        let got = Arc::new(Mutex::new(Vec::new()));
        let mut hooks: ob_kernel::pipeline::Hooks<Playground> = Some(Box::new(Listener {
            listen: "x.ping",
            got: Arc::clone(&got),
        }));
        let mut world = WorldState::new("t", "s");
        for tick in [7, 8] {
            let flags = flags_for(tick, SlotMinutes::DEFAULT);
            let mut report = TickReport::new(tick, flags);
            p.run(
                &mut world,
                &mut report,
                &mut Services::default(),
                &mut hooks,
                false,
            );
        }
        assert_eq!(
            *got.lock().unwrap(),
            [
                "x.ping@7 from early",
                "x.ping@7 from late_but_before",
                "x.ping@8 from early",
                "x.ping@8 from late_but_before",
            ],
            "in emission order, only kinds listened to, only before the slot, nothing carried over"
        );
        assert!(hooks.is_some(), "the host is put back");
    }

    #[test]
    fn the_event_system_is_free_without_a_host() {
        let mut p = Pipeline::new();
        p.add_extension(
            SystemSlot::Needs,
            Placement::Before,
            Cadence::Tick,
            Box::new(Emitter("early", "x.ping")),
        )
        .unwrap();
        let r = run_at(&mut p, 7);
        assert_eq!(r.events.len(), 1);
    }

    #[test]
    fn replacing_the_action_registry_reaches_the_task_systems() {
        use crate::action::{ActionDef, StepTemplate};
        use ob_content::schema::{Field, FieldSchema, ParamSchema};
        use ob_content::{ActionId, Origin, PackId};
        let extra = ActionDef {
            id: ActionId::new("cozy.nap").unwrap(),
            origin: Origin::Pack(PackId::new("cozy").unwrap()),
            params: ParamSchema::new().field("at", Field::required(FieldSchema::Tile)),
            steps: vec![
                StepTemplate::MoveTo {
                    param: "at".into(),
                    within: 0,
                },
                StepTemplate::PerformUntilSlotEnd,
            ],
            interruptible: true,
            ai_proposable: false,
            summary: "nap".into(),
            restores: Vec::new(),
            preconditions: Vec::new(),
            effects: Vec::new(),
        };
        let mut p = Pipeline::new();
        let reg = ActionRegistry::with_extra([extra.clone()]).unwrap();
        assert!(reg.is_frozen());
        p.replace_actions(Arc::new(reg));
        assert!(p
            .actions()
            .get(&ActionId::new("cozy.nap").unwrap())
            .is_some());
        assert!(p
            .actions()
            .get(&ActionId::new("idle_at").unwrap())
            .is_some());
        // The same id twice, or a pack action outside its namespace, is refused as a whole.
        assert!(ActionRegistry::with_extra([extra.clone(), extra.clone()]).is_err());
        let mut stray = extra;
        stray.origin = Origin::Pack(PackId::new("other").unwrap());
        assert!(ActionRegistry::with_extra([stray]).is_err());
    }

    #[test]
    fn slot_names_round_trip() {
        for s in SystemSlot::ALL {
            assert_eq!(SystemSlot::from_name(s.name()), Some(s));
        }
        assert_eq!(SystemSlot::from_name("Nope"), None);
    }

    #[test]
    fn cadence_gates_what_runs() {
        let mut p = Pipeline::new();
        let ran = |r: &TickReport| r.ran.clone();
        // An ordinary tick: only per-tick slots (the EventSystem delivers every tick's events, D-096).
        assert_eq!(
            ran(&run_at(&mut p, 7)),
            [
                "TaskPlanner",
                "MovementSystem",
                "ActivitySystem",
                "ConversationSystem",
                "RelationshipSystem",
                "EventSystem",
                "Maintenance"
            ]
        );
        // A minute boundary adds Needs and Mood.
        let r = ran(&run_at(&mut p, 10));
        assert!(r.starts_with(&["NeedsSystem".to_owned(), "MoodSystem".to_owned()]));
        assert!(!r.contains(&"CommitmentSystem".to_owned()));
        // A slot boundary adds the slot systems; a day boundary adds the day systems.
        assert!(ran(&run_at(&mut p, 300)).contains(&"CommitmentSystem".to_owned()));
        let day = ran(&run_at(&mut p, 14_400));
        for needed in ["DayPlanner", "MemorySystem", "EventSystem", "NeedsSystem"] {
            assert!(day.contains(&needed.to_owned()), "{needed}");
        }
    }

    #[test]
    fn extensions_run_before_and_after_their_anchor() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut p = Pipeline::new();
        p.add_extension(
            SystemSlot::Needs,
            Placement::After,
            Cadence::Minute,
            rec("pack.after_needs", &log),
        )
        .unwrap();
        p.add_extension(
            SystemSlot::Needs,
            Placement::Before,
            Cadence::Minute,
            rec("pack.before_needs", &log),
        )
        .unwrap();
        let order = p.order();
        let pos = |n: &str| order.iter().position(|x| x == n).unwrap();
        assert!(pos("pack.before_needs") < pos("NeedsSystem"));
        assert!(pos("NeedsSystem") < pos("pack.after_needs"));
        assert!(pos("pack.after_needs") < pos("MoodSystem"));
        run_at(&mut p, 10);
        assert_eq!(
            *log.lock().unwrap(),
            ["pack.before_needs", "pack.after_needs"]
        );
    }

    #[test]
    fn same_anchor_orders_by_registration_then_never_by_insertion_accident() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut p = Pipeline::new();
        for id in ["pack.c", "pack.a", "pack.b"] {
            p.add_extension(
                SystemSlot::Mood,
                Placement::After,
                Cadence::Tick,
                rec(id, &log),
            )
            .unwrap();
        }
        let order = p.order();
        let after_mood: Vec<_> = order
            .iter()
            .skip_while(|n| *n != "MoodSystem")
            .skip(1)
            .take(3)
            .cloned()
            .collect();
        // Registration order (the pack load order), not alphabetical.
        assert_eq!(after_mood, ["pack.c", "pack.a", "pack.b"]);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut p = Pipeline::new();
        p.add_extension(
            SystemSlot::Needs,
            Placement::After,
            Cadence::Tick,
            rec("pack.x", &log),
        )
        .unwrap();
        let err = p
            .add_extension(
                SystemSlot::Mood,
                Placement::After,
                Cadence::Tick,
                rec("pack.x", &log),
            )
            .unwrap_err();
        assert_eq!(err, RegisterError::DuplicateId("pack.x".into()));
        let err = p
            .add_extension(
                SystemSlot::Mood,
                Placement::After,
                Cadence::Tick,
                rec("NeedsSystem", &log),
            )
            .unwrap_err();
        assert_eq!(err, RegisterError::DuplicateId("NeedsSystem".into()));
    }

    #[test]
    fn a_builtin_slot_can_be_replaced_and_keeps_its_cadence() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut p = Pipeline::new();
        p.set_builtin(SystemSlot::Needs, rec("needs.real", &log));
        run_at(&mut p, 7);
        assert!(log.lock().unwrap().is_empty(), "Needs is minute-cadence");
        run_at(&mut p, 10);
        assert_eq!(*log.lock().unwrap(), ["needs.real"]);
    }
}
