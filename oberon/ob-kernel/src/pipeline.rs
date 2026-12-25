//! The fixed tick pipeline (Blueprint §6.2).
//!
//! A game declares its slots ([`Game::slots`]) and puts one built-in system in each ([`Game::system`]). They
//! run in slot order. Extension systems (from content packs) attach `Before` or `After` a slot and run in a
//! total, deterministic order: `(slot, placement, registration sequence, id)`. Each system has a
//! [`Cadence`]; the pipeline runs it only on the ticks it is due.

pub use crate::calendar::Cadence;
use crate::canon::Canon;
use crate::event::Event;
use crate::game::Game;
use crate::hash::StateHash;
use crate::hooks::PackHost;
use crate::id::EntityId;
pub use crate::slot::{OrderKey, Placement, Slot, SlotSet};
use crate::world::World;
use std::collections::BTreeSet;
use std::fmt;

/// What a step did, for snapshots, logging and the dev tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickReport<G: Game> {
    /// The tick just entered.
    pub tick: u64,
    /// What the game's calendar says about it.
    pub flags: G::Calendar,
    pub inputs_applied: u32,
    pub changed: BTreeSet<EntityId>,
    pub events: Vec<Event>,
    /// The state hash, on a tick that crossed the calendar's checkpoint.
    pub checkpoint: Option<StateHash>,
    /// System ids in the order they ran; filled only when tracing is on.
    pub ran: Vec<String>,
}

impl<G: Game> TickReport<G> {
    /// An empty report for having just entered `tick`.
    pub fn new(tick: u64, flags: G::Calendar) -> TickReport<G> {
        TickReport {
            tick,
            flags,
            inputs_applied: 0,
            changed: BTreeSet::new(),
            events: Vec::new(),
            checkpoint: None,
            ran: Vec::new(),
        }
    }
}

/// The installed script host, if any.
pub type Hooks<G> = Option<Box<dyn PackHost<G>>>;

/// What a system sees and can report while running.
pub struct TickCtx<'a, G: Game> {
    pub world: &'a mut World<G>,
    pub flags: &'a G::Calendar,
    /// The game's derived helpers. Nothing in them is saved or hashed, and nothing in them may change a result.
    pub services: &'a mut G::Services,
    /// Answers hook questions from packs; `None` when no scripts are loaded.
    pub hooks: &'a mut Hooks<G>,
    report: &'a mut TickReport<G>,
}

impl<G: Game> TickCtx<'_, G> {
    /// Records an event for this tick, and shows it to the game ([`Game::on_event`]).
    pub fn emit(&mut self, kind: impl Into<String>, detail: Canon) {
        let event = Event::new(self.report.tick, kind, detail);
        G::on_event(self.world, &event);
        self.report.events.push(event);
    }

    /// The events emitted so far this tick, in emission order (inputs first, then systems in pipeline order).
    pub fn events_so_far(&self) -> &[Event] {
        &self.report.events
    }

    /// Marks an entity as changed this tick.
    pub fn mark_changed(&mut self, id: EntityId) {
        self.report.changed.insert(id);
    }
}

/// A unit of simulation behavior. State lives in the world, never in the system, so a system can be
/// rebuilt at any time (this is what makes snapshots and the VM-reload test variant possible).
pub trait System<G: Game>: Send {
    fn id(&self) -> &str;
    fn run(&mut self, ctx: &mut TickCtx<'_, G>);
}

/// A built-in slot with nothing to do: an anchor for extensions, or a place a later system will take.
pub struct Idle(pub &'static str);

impl<G: Game> System<G> for Idle {
    fn id(&self) -> &str {
        self.0
    }
    fn run(&mut self, _ctx: &mut TickCtx<'_, G>) {}
}

/// Hands each tick's events to the packs (DF-004 closed in 2.6, D-096). A game puts it in the slot after which
/// packs should hear about the tick, under that slot's name.
///
/// Every tick it takes the events emitted earlier in the tick (by inputs, by systems in earlier slots, and by
/// extensions before it) to the hook host, which delivers them to pack event handlers. Events emitted later in
/// the tick (for instance script errors) are not delivered: a handler never sees its own failures, and nothing
/// is carried between ticks, so a rebuilt host delivers exactly the same events. With no host, or no pack
/// listening, it does nothing and costs one filter pass over the tick's events.
pub struct EventSystem(pub &'static str);

impl<G: Game> System<G> for EventSystem {
    fn id(&self) -> &str {
        self.0
    }

    fn run(&mut self, ctx: &mut TickCtx<'_, G>) {
        let Some(mut host) = ctx.hooks.take() else {
            return;
        };
        let wanted: Vec<Event> = ctx
            .events_so_far()
            .iter()
            .filter(|e| host.listens(&e.kind))
            .cloned()
            .collect();
        if !wanted.is_empty() {
            host.deliver(ctx, &wanted);
        }
        *ctx.hooks = Some(host);
    }
}

/// Why an extension could not be registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterError {
    DuplicateId(String),
    /// The game has no such slot.
    UnknownSlot(&'static str),
    /// The game's calendar has no such boundary, so the system would never run.
    UnknownBoundary(&'static str),
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegisterError::DuplicateId(id) => {
                write!(f, "a system with id '{id}' is already registered")
            }
            RegisterError::UnknownSlot(name) => write!(f, "there is no slot '{name}'"),
            RegisterError::UnknownBoundary(name) => {
                write!(f, "the calendar has no boundary '{name}'")
            }
        }
    }
}

impl std::error::Error for RegisterError {}

struct Entry<G: Game> {
    slot: Slot,
    /// `None` for the built-in slot system itself.
    placement: Option<Placement>,
    seq: u64,
    cadence: Cadence,
    system: Box<dyn System<G>>,
}

/// Observes each system run, so a profiler outside the core can time them (the core itself never reads a
/// clock). Called immediately before and after every system that runs.
pub trait SystemProbe: Send {
    fn begin(&mut self, system: &str);
    fn end(&mut self, system: &str);
}

/// The ordered set of systems that make up one tick.
pub struct Pipeline<G: Game> {
    registries: G::Registries,
    entries: Vec<Entry<G>>,
    order: Vec<usize>,
    next_seq: u64,
    probe: Option<Box<dyn SystemProbe>>,
}

impl<G: Game> Default for Pipeline<G> {
    fn default() -> Self {
        Pipeline::new()
    }
}

impl<G: Game> Pipeline<G> {
    /// The game's slots, each with the built-in system the game puts there.
    pub fn new() -> Pipeline<G> {
        Pipeline::assemble(G::Registries::default(), G::system)
    }

    /// A pipeline with its own registries, whose built-in systems come from `system`. Every slot of the game
    /// gets exactly one.
    pub fn assemble(
        registries: G::Registries,
        mut system: impl FnMut(Slot, &G::Registries) -> (Cadence, Box<dyn System<G>>),
    ) -> Pipeline<G> {
        let entries = G::slots()
            .iter()
            .map(|slot| {
                let (cadence, system) = system(slot, &registries);
                Entry {
                    slot,
                    placement: None,
                    seq: 0,
                    cadence,
                    system,
                }
            })
            .collect();
        let mut p = Pipeline {
            registries,
            entries,
            order: Vec::new(),
            next_seq: 1,
            probe: None,
        };
        p.rebuild_order();
        p
    }

    /// The registries the game's systems were built from.
    pub fn registries(&self) -> &G::Registries {
        &self.registries
    }

    /// Replaces the registries. Systems that hold the old ones are not touched: the game replaces those too.
    pub fn set_registries(&mut self, registries: G::Registries) {
        self.registries = registries;
    }

    /// Replaces the system in a built-in slot (its cadence stays the slot's).
    pub fn set_builtin(&mut self, slot: impl Into<Slot>, system: Box<dyn System<G>>) {
        let slot = slot.into();
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.placement.is_none() && e.slot == slot)
        {
            e.system = system;
        }
    }

    /// Removes the extension system with this id; returns whether there was one. Built-in slots are never
    /// removed (they are replaced with `set_builtin`).
    pub fn remove_extension(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|e| e.placement.is_none() || e.system.id() != id);
        let removed = self.entries.len() != before;
        if removed {
            self.rebuild_order();
        }
        removed
    }

    /// Registers an extension system next to a built-in slot. Registration order is the pack load order.
    pub fn add_extension(
        &mut self,
        slot: impl Into<Slot>,
        placement: Placement,
        cadence: Cadence,
        system: Box<dyn System<G>>,
    ) -> Result<(), RegisterError> {
        let slot = slot.into();
        if !G::slots().contains(slot) {
            return Err(RegisterError::UnknownSlot(slot.name()));
        }
        if let Some(boundary) = cadence.unknown_boundary::<G>() {
            return Err(RegisterError::UnknownBoundary(boundary.name()));
        }
        if self.entries.iter().any(|e| e.system.id() == system.id()) {
            return Err(RegisterError::DuplicateId(system.id().to_owned()));
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.entries.push(Entry {
            slot,
            placement: Some(placement),
            seq,
            cadence,
            system,
        });
        self.rebuild_order();
        Ok(())
    }

    fn rebuild_order(&mut self) {
        let mut idx: Vec<usize> = (0..self.entries.len()).collect();
        // Total order: slot; then Before-extensions, the built-in, After-extensions; then registration
        // sequence; then id.
        let key = |e: &Entry<G>| OrderKey::new(e.slot, e.placement, e.seq);
        idx.sort_by(|&a, &b| {
            let (ea, eb) = match (self.entries.get(a), self.entries.get(b)) {
                (Some(x), Some(y)) => (x, y),
                _ => return std::cmp::Ordering::Equal,
            };
            key(ea)
                .cmp(&key(eb))
                .then_with(|| ea.system.id().cmp(eb.system.id()))
        });
        self.order = idx;
    }

    /// System ids in execution order (the dev tools print this).
    pub fn order(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|&i| self.entries.get(i))
            .map(|e| e.system.id().to_owned())
            .collect()
    }

    /// `(system id, placement label, cadence)` in execution order, for the dev tools.
    pub fn describe(&self) -> Vec<(String, &'static str, Cadence)> {
        self.order
            .iter()
            .filter_map(|&i| self.entries.get(i))
            .map(|e| {
                let label = match e.placement {
                    Some(Placement::Before) => "before",
                    None => "builtin",
                    Some(Placement::After) => "after",
                };
                (e.system.id().to_owned(), label, e.cadence)
            })
            .collect()
    }

    /// Installs (or removes) the system probe.
    pub fn set_probe(&mut self, probe: Option<Box<dyn SystemProbe>>) {
        self.probe = probe;
    }

    /// Runs the systems due on the tick of `report`, in order. A simulation does this in every step
    /// ([`crate::sim::Sim::step`]); it is public so a game can test a system on its own.
    pub fn run(
        &mut self,
        world: &mut World<G>,
        report: &mut TickReport<G>,
        services: &mut G::Services,
        hooks: &mut Hooks<G>,
        trace: bool,
    ) {
        let (tick, flags) = (report.tick, report.flags);
        for &i in &self.order {
            let Some(entry) = self.entries.get_mut(i) else {
                continue;
            };
            if !entry.cadence.due::<G>(tick, &flags) {
                continue;
            }
            if trace {
                report.ran.push(entry.system.id().to_owned());
            }
            let mut ctx = TickCtx {
                world,
                flags: &flags,
                services,
                hooks,
                report,
            };
            if let Some(p) = self.probe.as_mut() {
                p.begin(entry.system.id());
            }
            entry.system.run(&mut ctx);
            if let Some(p) = self.probe.as_mut() {
                p.end(entry.system.id());
            }
        }
    }
}

#[cfg(test)]
mod tests;
