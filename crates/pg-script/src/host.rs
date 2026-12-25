//! The script host: runs every pack's VM against the world (Blueprint §23.3, §23.6, §23.9).
//!
//! One VM per pack, all driven from the simulation thread. The host
//! * loads each pack in load order (a failure quarantines that pack and nothing else),
//! * turns registrations into core pieces: declared components ([`ExtSchemas`]), pipeline systems and
//!   hook answers,
//! * builds read-only views of the world as plain data, calls handlers, and applies the commands they
//!   buffered through the core's validated write path ([`apply_set_field`]),
//! * meters fuel per call and per tick, records errors in the world (so quarantine survives snapshots,
//!   keyframes and saves) and reports them as events,
//! * (API 0.2) turns registered actions into entries of the closed action registry, delivers the tick's
//!   events to pack event handlers when the built-in EventSystem asks, and keeps a wall-clock watchdog over
//!   every call (DF-019): a call that overruns it is reported to the runtime, which records the quarantine
//!   as an input so replay reproduces it.
//!
//! The host itself holds no simulation state: everything that influences a later tick lives in the
//! world. Rebuilding the host (and so every VM) at any tick must give identical results; the VM-reload
//! tests check that.

use crate::vm::{
    ActionEffectSpec, ActionSpec, Cadence as VmCadence, CallResult, ComponentSpec, ConditionSpec,
    Fuel, HandlerId, ScriptCommand, ScriptVm, SourceChunk, Val, VmConfig, VmError,
};
use crate::LuauVm;
use ob_content::schema::{Field, FieldSchema, ParamSchema};
use ob_content::{ActionId, Origin, PackId};
use pg_api::HookPoint;
use pg_core::action::{ActionDef, ActionRegistry, Restore, StepTemplate};
use pg_core::canon::Canon;
use pg_core::effects::{Effect, Precondition};
use pg_core::events::{builtin_catalog, Category};
use pg_core::ext::{apply_set_field, ComponentDef, ExtSchemas, FieldDef};
use pg_core::hooks::{HookHost, Overrun, PackComponent, PackHost};
use pg_core::id::{EntityId, Kind, KindId};
use pg_core::pipeline::{Cadence, Pipeline, Placement, System, SystemSlot, TickCtx};
use pg_core::pipeline::{Event, TownPipeline};
use pg_core::world::{Playground, WorldState};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A pack's scripts, as the host needs them.
#[derive(Clone, Debug)]
pub struct ScriptPackInput {
    pub id: String,
    pub version: String,
    pub hash: String,
    pub capabilities: Vec<String>,
    pub entry: String,
    pub sources: BTreeMap<String, String>,
}

impl ScriptPackInput {
    pub fn from_content(p: &ob_content::ScriptPack<'_>) -> ScriptPackInput {
        ScriptPackInput {
            id: p.id.to_owned(),
            version: p.version.clone(),
            hash: p.hash.to_owned(),
            capabilities: p.capabilities.iter().map(|c| (*c).to_owned()).collect(),
            entry: p.entry.to_owned(),
            sources: p.sources.clone(),
        }
    }
}

/// Budgets and the quarantine policy (Blueprint §23.6). Fuel is in deterministic units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptLimits {
    pub fuel_per_call: u64,
    pub fuel_per_tick: u64,
    pub load_fuel: u64,
    pub memory_bytes: usize,
    /// Errors inside `error_window_ticks` that quarantine a pack.
    pub max_errors: usize,
    pub error_window_ticks: u64,
    /// The wall-clock backstop per call, in milliseconds (`script_watchdog_ms`; 0 switches it off). Fuel is
    /// the real limit; this only catches a hang fuel cannot see, so it is generous.
    pub watchdog_ms: u64,
}

impl Default for ScriptLimits {
    fn default() -> ScriptLimits {
        ScriptLimits {
            fuel_per_call: 50_000,
            fuel_per_tick: 1_000_000,
            load_fuel: 2_000_000,
            memory_bytes: 8 * 1024 * 1024,
            max_errors: 3,
            error_window_ticks: 14_400,
            watchdog_ms: 2_000,
        }
    }
}

/// Creates a VM; the Luau implementation by default, a test double in tests.
pub type VmFactory = dyn Fn(VmConfig) -> Result<Box<dyn ScriptVm>, VmError> + Send + Sync;

fn luau_factory(cfg: VmConfig) -> Result<Box<dyn ScriptVm>, VmError> {
    Ok(Box::new(LuauVm::new(cfg)?))
}

struct Loaded {
    id: String,
    vm: Box<dyn ScriptVm>,
    reg: crate::vm::Registrations,
}

/// A pack the host could not start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    pub pack: String,
    pub message: String,
}

/// A script error found while the world was read-only (a hook), reported by the maintenance system.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingError {
    pack: String,
    point: String,
    message: String,
}

/// What one handler has cost so far (suggestion S-036): calls, fuel and errors, for the overlay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MeterRow {
    pub calls: u64,
    pub fuel: u64,
    pub errors: u32,
}

/// Collects [`MeterRow`]s per `(pack, point)`. Shared between every host a factory builds, so the numbers
/// keep accumulating when the VMs are rebuilt. Development statistics only: nothing here is world state.
#[derive(Default)]
pub struct ScriptMeter {
    rows: Mutex<BTreeMap<(String, String), MeterRow>>,
}

impl ScriptMeter {
    pub fn new() -> ScriptMeter {
        ScriptMeter::default()
    }

    fn with_row(&self, pack: &str, point: &str, f: impl FnOnce(&mut MeterRow)) {
        let mut rows = self.rows.lock().unwrap_or_else(|e| e.into_inner());
        f(rows.entry((pack.to_owned(), point.to_owned())).or_default());
    }

    pub fn record_call(&self, pack: &str, point: &str, fuel: u64) {
        self.with_row(pack, point, |r| {
            r.calls += 1;
            r.fuel += fuel;
        });
    }

    pub fn record_error(&self, pack: &str, point: &str) {
        self.with_row(pack, point, |r| r.errors += 1);
    }

    /// `(pack, point, row)` in a stable order.
    pub fn rows(&self) -> Vec<(String, String, MeterRow)> {
        self.rows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|((p, q), r)| (p.clone(), q.clone(), r.clone()))
            .collect()
    }

    pub fn reset(&self) {
        self.rows.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

pub struct ScriptHost {
    meter: Option<Arc<ScriptMeter>>,
    packs: Vec<Loaded>,
    schemas: ExtSchemas,
    failures: Vec<LoadFailure>,
    failures_reported: bool,
    /// What packs printed while loading, reported to the console with the first tick.
    load_log: Vec<(String, crate::vm::LogLevel, String)>,
    pending: Vec<PendingError>,
    /// Packs whose hook failed this tick: not asked again until the maintenance system has recorded it.
    failed_now: Vec<String>,
    limits: ScriptLimits,
    /// Fuel spent by systems and event handlers in the current tick.
    tick_fuel: u64,
    tick_fuel_for: u64,
    /// Pack actions, in pack load order, ready for the closed registry.
    actions: Vec<ActionDef>,
    /// Watchdog trips not yet collected by the runtime, and the packs that have tripped (each reported once).
    overruns: Vec<Overrun>,
    tripped: Vec<String>,
}

fn lock(h: &Mutex<ScriptHost>) -> std::sync::MutexGuard<'_, ScriptHost> {
    h.lock().unwrap_or_else(|e| e.into_inner())
}

fn kind_of(name: &str) -> Option<KindId> {
    match name {
        "pawn" => Some(Kind::Pawn),
        "object" => Some(Kind::Object),
        "map" => Some(Kind::Map),
        _ => None,
    }
}

fn slot_of(name: &str) -> Option<SystemSlot> {
    Some(match name {
        "NeedsSystem" => SystemSlot::Needs,
        "MoodSystem" => SystemSlot::Mood,
        "DayPlanner" => SystemSlot::DayPlanner,
        "CommitmentSystem" => SystemSlot::Commitment,
        "ReservationActivator" => SystemSlot::ReservationActivator,
        "TaskPlanner" => SystemSlot::TaskPlanner,
        "MovementSystem" => SystemSlot::Movement,
        "ActivitySystem" => SystemSlot::Activity,
        "ConversationSystem" => SystemSlot::Conversation,
        "MemorySystem" => SystemSlot::Memory,
        "RelationshipSystem" => SystemSlot::Relationship,
        "EventSystem" => SystemSlot::Event,
        "Maintenance" => SystemSlot::Maintenance,
        _ => return None,
    })
}

fn component_def(pack: &str, c: &ComponentSpec) -> Result<ComponentDef, String> {
    let mut applies_to = Vec::new();
    for k in &c.applies_to {
        applies_to.push(kind_of(k).ok_or_else(|| format!("unknown kind '{k}'"))?);
    }
    Ok(ComponentDef {
        name: format!("{pack}.{}", c.name),
        pack: pack.to_owned(),
        applies_to,
        fields: c
            .fields
            .iter()
            .map(|f| FieldDef {
                name: f.name.clone(),
                min: f.min,
                max: f.max,
                default: f.default,
            })
            .collect(),
        version: c.version,
    })
}

fn int32(v: i64, what: &str) -> Result<i32, String> {
    i32::try_from(v).map_err(|_| format!("{what} is out of range"))
}

fn uint32(v: i64, what: &str) -> Result<u32, String> {
    u32::try_from(v).map_err(|_| format!("{what} must not be negative"))
}

/// A registered pack action as the core's [`ActionDef`]: `<pack>.<id>`, one `at` tile parameter, walk there
/// and stay for the reservation. The core's registry checks the rest (ranges, counts, namespace).
fn action_def(pack: &str, a: &ActionSpec) -> Result<ActionDef, String> {
    let id = ActionId::new(&format!("{pack}.{}", a.id))
        .map_err(|e| format!("action '{}': {e}", a.id))?;
    let origin = Origin::Pack(PackId::new(pack).map_err(|e| format!("pack id: {e}"))?);
    let mut restores = Vec::new();
    for r in &a.restores {
        restores.push(Restore {
            need: r.need.clone(),
            per_hour: uint32(r.per_hour, "a restore's per_hour")?,
            company: r.company,
        });
    }
    let mut preconditions = Vec::new();
    for c in &a.preconditions {
        preconditions.push(match c {
            ConditionSpec::NeedAtMost { need, value } => Precondition::NeedAtMost {
                need: need.clone(),
                max: int32(*value, "a need threshold")?,
            },
            ConditionSpec::NeedAtLeast { need, value } => Precondition::NeedAtLeast {
                need: need.clone(),
                min: int32(*value, "a need threshold")?,
            },
            ConditionSpec::Capacity { id, min } => Precondition::Capacity {
                id: id.clone(),
                min: int32(*min, "a capacity threshold")?,
            },
            ConditionSpec::Company { radius } => Precondition::Company {
                radius: uint32(*radius, "a company radius")?,
            },
        });
    }
    let mut effects = Vec::new();
    for e in &a.effects {
        effects.push(match e {
            ActionEffectSpec::AddNeed { need, delta } => Effect::AddNeed {
                need: need.clone(),
                delta: int32(*delta, "a need change")?,
            },
            ActionEffectSpec::AddMemory {
                memory_type,
                impact,
                summary_key,
            } => Effect::AddMemory {
                with: None,
                memory_type: memory_type.clone(),
                impact: int32(*impact, "a memory impact")?,
                summary_key: summary_key.clone(),
            },
        });
    }
    Ok(ActionDef {
        id,
        origin,
        params: ParamSchema::new().field("at", Field::required(FieldSchema::Tile)),
        steps: vec![
            StepTemplate::MoveTo {
                param: "at".into(),
                within: a.within,
            },
            StepTemplate::PerformUntilSlotEnd,
        ],
        interruptible: a.interruptible,
        // Proposable by the LLM only with the `ai` capability, which arrives in Stage 10.
        ai_proposable: false,
        summary: a.summary.clone(),
        restores,
        preconditions,
        effects,
    })
}

/// Canonical event detail as a boundary value (integers beyond the script range are clamped).
fn canon_to_val(c: &Canon) -> Val {
    match c {
        Canon::Null => Val::Nil,
        Canon::Bool(b) => Val::Bool(*b),
        Canon::Int(i) => Val::Int(
            i64::try_from(*i)
                .unwrap_or(if *i < 0 { i64::MIN } else { i64::MAX })
                .clamp(-crate::vm::MAX_INT, crate::vm::MAX_INT),
        ),
        Canon::Str(s) => Val::Str(cap(s, crate::vm::MAX_STRING)),
        Canon::List(l) => Val::List(l.iter().map(canon_to_val).collect()),
        Canon::Map(m) => Val::map(m.iter().map(|(k, v)| (k.clone(), canon_to_val(v)))),
    }
}

/// Events a pack may handle: catalogued kinds, except the pack diagnostics (a handler must not react to
/// script errors, which are emitted after the EventSystem in any case).
fn check_event_kind(kind: &str) -> Result<(), String> {
    let catalog = builtin_catalog();
    match catalog.get(kind) {
        Some(def) if def.category == Category::PACK => Err(format!(
            "events of kind '{kind}' are pack diagnostics and cannot be handled"
        )),
        Some(_) => Ok(()),
        None => Err(format!(
            "'{kind}' is not a catalogued event kind{} (see `pg events list`)",
            pg_api::hint(kind, catalog.iter().map(|d| d.kind.as_str()))
        )),
    }
}

fn cap(text: &str, max: usize) -> String {
    let mut s = text.to_owned();
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
    s
}

impl ScriptHost {
    /// Starts every pack with the Luau VM.
    pub fn new(packs: &[ScriptPackInput], seed: u64, limits: ScriptLimits) -> ScriptHost {
        ScriptHost::with_factory(packs, seed, limits, &luau_factory)
    }

    pub fn with_factory(
        packs: &[ScriptPackInput],
        seed: u64,
        limits: ScriptLimits,
        factory: &VmFactory,
    ) -> ScriptHost {
        let mut host = ScriptHost {
            meter: None,
            packs: Vec::new(),
            schemas: ExtSchemas::new(),
            failures: Vec::new(),
            failures_reported: false,
            load_log: Vec::new(),
            pending: Vec::new(),
            failed_now: Vec::new(),
            limits,
            tick_fuel: 0,
            tick_fuel_for: u64::MAX,
            actions: Vec::new(),
            overruns: Vec::new(),
            tripped: Vec::new(),
        };
        for p in packs {
            if let Err(message) = host.start_pack(p, seed, factory) {
                host.failures.push(LoadFailure {
                    pack: p.id.clone(),
                    message,
                });
            }
        }
        host
    }

    fn start_pack(
        &mut self,
        p: &ScriptPackInput,
        seed: u64,
        factory: &VmFactory,
    ) -> Result<(), String> {
        let caps: Vec<&str> = p.capabilities.iter().map(String::as_str).collect();
        let mut cfg = VmConfig::new(&p.id, &caps, seed);
        cfg.memory_bytes = self.limits.memory_bytes;
        let mut vm = factory(cfg).map_err(|e| e.to_string())?;
        for (name, source) in &p.sources {
            vm.load(SourceChunk {
                name: name.clone(),
                source: source.clone(),
            })
            .map_err(|e| e.to_string())?;
        }
        let loaded = vm.run_load_phase(&p.entry, Fuel(self.limits.load_fuel));
        for (level, text) in vm.take_log() {
            self.load_log.push((p.id.clone(), level, text));
        }
        let reg = loaded.map_err(|e| e.to_string())?;
        // Cross-validate before anything is declared, so a bad pack leaves no trace.
        let mut defs = Vec::new();
        for c in &reg.components {
            defs.push(component_def(&p.id, c)?);
        }
        let own: Vec<&str> = reg.components.iter().map(|c| c.name.as_str()).collect();
        for s in &reg.systems {
            for name in s.with.iter().chain(&s.writes) {
                let known = own.contains(&name.as_str())
                    || self.schemas.get(name).is_some()
                    || defs.iter().any(|d| &d.name == name);
                if !known {
                    return Err(format!(
                        "system '{}' names component '{name}', which no loaded pack declares{}",
                        s.id,
                        pg_api::hint(name, own.iter().copied())
                    ));
                }
            }
            for w in &s.writes {
                if !own.contains(&w.as_str()) {
                    return Err(format!(
                        "system '{}' writes '{w}', but a pack may write only its own components",
                        s.id
                    ));
                }
            }
        }
        let mut actions = Vec::new();
        for a in &reg.actions {
            actions.push(action_def(&p.id, a)?);
        }
        if !actions.is_empty() {
            // Registering into a scratch copy finds every refusal before anything is kept.
            ActionRegistry::with_extra(self.actions.iter().cloned().chain(actions.iter().cloned()))
                .map_err(|e| e.to_string())?;
        }
        for e in &reg.events {
            check_event_kind(&e.kind)?;
        }
        for d in defs {
            self.schemas.register(d)?;
        }
        self.actions.extend(actions);
        self.packs.push(Loaded {
            id: p.id.clone(),
            vm,
            reg,
        });
        Ok(())
    }

    /// The actions packs registered, in load order (ready for [`ActionRegistry::with_extra`]).
    pub fn actions(&self) -> &[ActionDef] {
        &self.actions
    }

    /// Calls a handler under the wall-clock watchdog. The call's result never depends on the clock: an
    /// overrun is only noted (once per pack) for the runtime to record as a `QuarantinePack` input.
    fn timed_call(
        &mut self,
        pack_index: usize,
        handler: HandlerId,
        args: &Val,
        fuel: Fuel,
        point: &str,
    ) -> Result<CallResult, VmError> {
        let watchdog = self.limits.watchdog_ms;
        let Some(pack) = self.packs.get_mut(pack_index) else {
            return Err(VmError::BadValue("no such pack".into()));
        };
        let started = Instant::now();
        let result = pack.vm.call(handler, args, fuel);
        let took = started.elapsed();
        if watchdog > 0
            && took > Duration::from_millis(watchdog)
            && !self.tripped.contains(&pack.id)
        {
            self.tripped.push(pack.id.clone());
            self.overruns.push(Overrun {
                pack: pack.id.clone(),
                reason: cap(
                    &format!(
                        "{point} ran for {} ms, past the {watchdog} ms watchdog",
                        took.as_millis()
                    ),
                    200,
                ),
            });
        }
        result
    }

    /// Watchdog trips since the last call.
    pub fn take_overruns(&mut self) -> Vec<Overrun> {
        std::mem::take(&mut self.overruns)
    }

    /// Whether some started pack handles events of `kind`.
    pub fn listens(&self, kind: &str) -> bool {
        self.packs
            .iter()
            .any(|p| p.reg.events.iter().any(|e| e.kind == kind))
    }

    /// Records what every handler costs into `meter` from now on.
    pub fn set_meter(&mut self, meter: Option<Arc<ScriptMeter>>) {
        self.meter = meter;
    }

    pub fn schemas(&self) -> &ExtSchemas {
        &self.schemas
    }

    pub fn failures(&self) -> &[LoadFailure] {
        &self.failures
    }

    /// Ids of the packs that started, in load order.
    pub fn active_packs(&self) -> Vec<&str> {
        self.packs.iter().map(|p| p.id.as_str()).collect()
    }

    /// Total fuel every VM has used so far.
    pub fn fuel_used(&self) -> u64 {
        self.packs.iter().map(|p| p.vm.fuel_used()).sum()
    }

    pub fn memory_used(&self) -> usize {
        self.packs.iter().map(|p| p.vm.memory_used()).sum()
    }

    /// A component's fields for `entity`, keyed as `pack_id` sees them: its own components by short name,
    /// everything else by full name.
    fn components_view(&self, world: &WorldState, pack_id: &str, entity: EntityId) -> Val {
        let mut comps = Vec::new();
        for def in self.schemas.iter() {
            if !def.applies(entity.kind()) {
                continue;
            }
            let key = if def.pack == pack_id {
                def.name
                    .strip_prefix(&format!("{pack_id}."))
                    .unwrap_or(&def.name)
                    .to_owned()
            } else {
                def.name.clone()
            };
            let fields = world.ext.fields_of(def, entity);
            comps.push((
                key,
                Val::map(fields.into_iter().map(|(k, v)| (k, Val::Int(v)))),
            ));
        }
        Val::map(comps)
    }

    fn entity_view(&self, world: &WorldState, pack_id: &str, entity: EntityId) -> Val {
        let mut e = vec![
            ("id".to_owned(), Val::Str(entity.to_string())),
            (
                "kind".to_owned(),
                Val::Str(entity.kind().prefix().to_owned()),
            ),
            (
                "components".to_owned(),
                self.components_view(world, pack_id, entity),
            ),
        ];
        if let Some(p) = world.game.pawns.get(entity) {
            e.push(("x".to_owned(), Val::Int(i64::from(p.position.tile.x))));
            e.push(("y".to_owned(), Val::Int(i64::from(p.position.tile.y))));
            // What scripts may read about a pawn (API 0.1): its needs, mood, personality and job.
            e.push((
                "needs".to_owned(),
                Val::map(
                    p.needs
                        .iter()
                        .map(|(k, v)| (k.clone(), Val::Int(i64::from(*v)))),
                ),
            ));
            e.push(("mood".to_owned(), Val::Str(p.mood.clone())));
            e.push(("outgoing".to_owned(), Val::Int(i64::from(p.outgoing))));
            if let Some(o) = &p.occupation {
                e.push(("occupation".to_owned(), Val::Str(o.template.clone())));
            }
        }
        Val::map(e)
    }

    fn entities_of(world: &WorldState, kind: KindId) -> Vec<EntityId> {
        match kind {
            Kind::Pawn => world.game.pawns.iter().map(|(id, _)| id).collect(),
            Kind::Object => world.game.objects.iter().map(|(id, _)| id).collect(),
            Kind::Map => world.game.maps.iter().map(|(id, _)| id).collect(),
            _ => Vec::new(),
        }
    }

    /// The components of `entity` that active packs declare, with what may change each (for the inspector).
    pub fn describe(&self, world: &WorldState, entity: EntityId) -> Vec<PackComponent> {
        if world.game.pawns.get(entity).is_none() && world.game.objects.get(entity).is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for def in self.schemas.iter().filter(|d| d.applies(entity.kind())) {
            // A quarantined pack's data stays, but nothing changes it any more.
            let changed_by = match self.packs.iter().find(|p| p.id == def.pack) {
                Some(p) if !world.ext.is_quarantined(&p.id) => {
                    let systems = p
                        .reg
                        .systems
                        .iter()
                        .filter(|s| {
                            kind_of(&s.kind) == Some(entity.kind())
                                && s.writes
                                    .iter()
                                    .any(|w| Self::full_name(&p.id, w) == def.name)
                        })
                        .map(|s| format!("system {}.{}", p.id, s.id));
                    let mut by: Vec<String> = systems.collect();
                    for e in &p.reg.events {
                        let point = format!("event {}", e.kind);
                        if !by.contains(&point) {
                            by.push(point);
                        }
                    }
                    by
                }
                _ => Vec::new(),
            };
            out.push(PackComponent {
                component: def.name.clone(),
                pack: def.pack.clone(),
                fields: world.ext.fields_of(def, entity).into_iter().collect(),
                changed_by,
            });
        }
        out
    }

    /// The full stored name for a component a script named: its own short name or a full name.
    fn full_name(pack: &str, name: &str) -> String {
        if name.contains('.') {
            name.to_owned()
        } else {
            format!("{pack}.{name}")
        }
    }

    fn report_error(
        &self,
        ctx: &mut TickCtx<'_>,
        pack: &str,
        point: &str,
        message: &str,
        immediate: bool,
    ) {
        if let Some(m) = &self.meter {
            m.record_error(pack, point);
        }
        let tick = ctx.flags.tick;
        ctx.emit(
            "script.error",
            Canon::map([
                ("pack", Canon::str(pack)),
                ("point", Canon::str(cap(point, 96))),
                ("message", Canon::str(cap(message, 400))),
            ]),
        );
        let newly = ctx.world.ext.record_error(
            pack,
            tick,
            self.limits.max_errors,
            self.limits.error_window_ticks,
            immediate,
        );
        if newly {
            ctx.emit(
                "script.quarantined",
                Canon::map([
                    ("pack", Canon::str(pack)),
                    ("reason", Canon::str(cap(message, 200))),
                ]),
            );
        }
    }

    /// Runs one registered system over the entities it queries.
    fn run_system(&mut self, pack_index: usize, system_index: usize, ctx: &mut TickCtx<'_>) {
        let tick = ctx.flags.tick;
        if self.tick_fuel_for != tick {
            self.tick_fuel_for = tick;
            self.tick_fuel = 0;
        }
        let Some(pack) = self.packs.get(pack_index) else {
            return;
        };
        let pack_id = pack.id.clone();
        if ctx.world.ext.is_quarantined(&pack_id) {
            return;
        }
        let Some(spec) = pack.reg.systems.get(system_index).cloned() else {
            return;
        };
        let Some(kind) = kind_of(&spec.kind) else {
            return;
        };
        let point = format!("system {}.{}", pack_id, spec.id);
        let ctx_data = Val::map([
            ("tick", Val::Int(i64::try_from(tick).unwrap_or(i64::MAX))),
            (
                "day",
                Val::Int(i64::try_from(ctx.flags.day).unwrap_or(i64::MAX)),
            ),
            ("minute", Val::Int(i64::from(ctx.flags.minute_of_day))),
        ]);
        // All views are built before any call, so no handler sees another's effects (§23.5 rule 6).
        let entities = Self::entities_of(ctx.world, kind);
        let args: Vec<(EntityId, Val)> = entities
            .into_iter()
            .map(|e| {
                (
                    e,
                    Val::map([
                        ("ctx", ctx_data.clone()),
                        ("entity", self.entity_view(ctx.world, &pack_id, e)),
                    ]),
                )
            })
            .collect();
        let mut buffered: Vec<(EntityId, Vec<ScriptCommand>)> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut printed: Vec<(crate::vm::LogLevel, String)> = Vec::new();
        let per_call = self.limits.fuel_per_call;
        let per_tick = self.limits.fuel_per_tick;
        for (entity, a) in &args {
            if self.tick_fuel >= per_tick {
                errors.push(format!(
                    "the tick's script fuel budget ({per_tick}) was used up; {entity} and later entities were skipped"
                ));
                break;
            }
            let budget = per_call.min(per_tick - self.tick_fuel);
            match self.timed_call(pack_index, spec.handler, a, Fuel(budget), &point) {
                Ok(r) => {
                    if let Some(m) = &self.meter {
                        m.record_call(&pack_id, &point, r.fuel);
                    }
                    self.tick_fuel += r.fuel;
                    printed.extend(r.log);
                    buffered.push((*entity, r.commands));
                }
                Err(e) => {
                    self.tick_fuel += budget.min(per_call);
                    errors.push(format!("{entity}: {e}"));
                }
            }
        }
        // What the pack printed with pg.log reaches the developer console as `script.log` events.
        Self::emit_log(ctx, &pack_id, printed);
        // Apply every successful call's commands in entity order, through the core's validation.
        for (entity, commands) in buffered {
            self.apply_commands(ctx, &pack_id, &entity.to_string(), commands);
        }
        for e in errors {
            self.report_error(ctx, &pack_id, &point, &e, false);
        }
    }

    fn emit_log(ctx: &mut TickCtx<'_>, pack_id: &str, printed: Vec<(crate::vm::LogLevel, String)>) {
        for (level, text) in printed {
            ctx.emit(
                "script.log",
                Canon::map([
                    ("pack", Canon::str(pack_id)),
                    (
                        "level",
                        Canon::str(match level {
                            crate::vm::LogLevel::Info => "info",
                            crate::vm::LogLevel::Warn => "warn",
                        }),
                    ),
                    ("text", Canon::str(cap(&text, 400))),
                ]),
            );
        }
    }

    /// Applies one call's buffered commands through the core's validation; a refused command is reported
    /// as `input_rejected` naming the pack and what the call was about (`from`), and the rest still apply.
    fn apply_commands(
        &self,
        ctx: &mut TickCtx<'_>,
        pack_id: &str,
        from: &str,
        commands: Vec<ScriptCommand>,
    ) {
        for c in commands {
            let ScriptCommand::SetField {
                entity: target,
                component,
                field,
                value,
            } = c;
            let result = pg_core::id::parse_id(&target)
                .map_err(|_| format!("'{target}' is not an entity id"))
                .and_then(|id| {
                    apply_set_field(
                        ctx.world,
                        &self.schemas,
                        pack_id,
                        id,
                        &Self::full_name(pack_id, &component),
                        &field,
                        value,
                    )
                    .map_err(|e| e.to_string())
                });
            if let Err(reason) = result {
                ctx.emit(
                    "input_rejected",
                    Canon::map([
                        ("command", Canon::str("script.set_field")),
                        (
                            "reason",
                            Canon::str(cap(&format!("{pack_id}: {reason} (from {from})"), 400)),
                        ),
                    ]),
                );
            }
        }
    }

    /// Delivers this tick's events to the packs' handlers (the built-in EventSystem calls this through
    /// [`HookHost::deliver`]). Order: events in emission order, then packs in load order, then handlers in
    /// registration order. Each call gets its own fuel and shares the tick budget with pack systems; its
    /// commands apply as soon as it returns, so a later handler sees an earlier one's writes. A failure is
    /// recorded against the pack (and may quarantine it, after which it gets no more events).
    fn deliver_events(&mut self, ctx: &mut TickCtx<'_>, events: &[Event]) {
        let tick = ctx.flags.tick;
        if self.tick_fuel_for != tick {
            self.tick_fuel_for = tick;
            self.tick_fuel = 0;
        }
        let per_call = self.limits.fuel_per_call;
        let per_tick = self.limits.fuel_per_tick;
        let ctx_data = Val::map([
            ("tick", Val::Int(i64::try_from(tick).unwrap_or(i64::MAX))),
            (
                "day",
                Val::Int(i64::try_from(ctx.flags.day).unwrap_or(i64::MAX)),
            ),
            ("minute", Val::Int(i64::from(ctx.flags.minute_of_day))),
        ]);
        for event in events {
            // The pawn the event is about, when its detail names a live one.
            let subject = event
                .detail
                .get("pawn")
                .and_then(Canon::as_str)
                .and_then(|s| pg_core::id::parse_id(s).ok())
                .filter(|id| ctx.world.game.pawns.get(*id).is_some());
            let point = format!("event {}", event.kind);
            for pack_index in 0..self.packs.len() {
                let Some(pack) = self.packs.get(pack_index) else {
                    continue;
                };
                let pack_id = pack.id.clone();
                let handlers: Vec<HandlerId> = pack
                    .reg
                    .events
                    .iter()
                    .filter(|h| h.kind == event.kind)
                    .map(|h| h.handler)
                    .collect();
                for handler in handlers {
                    if ctx.world.ext.is_quarantined(&pack_id) {
                        break;
                    }
                    if self.tick_fuel >= per_tick {
                        self.report_error(
                            ctx,
                            &pack_id,
                            &point,
                            &format!("the tick's script fuel budget ({per_tick}) was used up; the event was not delivered"),
                            false,
                        );
                        break;
                    }
                    // Built per call, so a handler sees the writes of the handlers before it.
                    let mut handler_ctx = match &ctx_data {
                        Val::Map(m) => m.clone(),
                        _ => Vec::new(),
                    };
                    if let Some(p) = subject {
                        handler_ctx
                            .push(("pawn".to_owned(), self.entity_view(ctx.world, &pack_id, p)));
                    }
                    let args = Val::map([
                        ("ctx", Val::map(handler_ctx)),
                        (
                            "event",
                            Val::map([
                                ("kind", Val::Str(event.kind.clone())),
                                (
                                    "tick",
                                    Val::Int(i64::try_from(event.tick).unwrap_or(i64::MAX)),
                                ),
                                ("detail", canon_to_val(&event.detail)),
                            ]),
                        ),
                    ]);
                    let budget = per_call.min(per_tick - self.tick_fuel);
                    match self.timed_call(pack_index, handler, &args, Fuel(budget), &point) {
                        Ok(r) => {
                            if let Some(m) = &self.meter {
                                m.record_call(&pack_id, &point, r.fuel);
                            }
                            self.tick_fuel += r.fuel;
                            Self::emit_log(ctx, &pack_id, r.log);
                            self.apply_commands(ctx, &pack_id, &point, r.commands);
                        }
                        Err(e) => {
                            self.tick_fuel += budget;
                            self.report_error(ctx, &pack_id, &point, &e.to_string(), false);
                        }
                    }
                }
            }
        }
    }

    /// Records load failures once, then errors hooks found while the world was read-only.
    fn maintain(&mut self, ctx: &mut TickCtx<'_>) {
        if !self.failures_reported {
            self.failures_reported = true;
            for (pack, level, text) in std::mem::take(&mut self.load_log) {
                ctx.emit(
                    "script.log",
                    Canon::map([
                        ("pack", Canon::str(pack)),
                        (
                            "level",
                            Canon::str(match level {
                                crate::vm::LogLevel::Info => "info",
                                crate::vm::LogLevel::Warn => "warn",
                            }),
                        ),
                        (
                            "text",
                            Canon::str(cap(&format!("(while loading) {text}"), 400)),
                        ),
                    ]),
                );
            }
            for f in self.failures.clone() {
                if !ctx.world.ext.is_quarantined(&f.pack) {
                    self.report_error(ctx, &f.pack, "load", &f.message, true);
                }
            }
        }
        for p in std::mem::take(&mut self.pending) {
            self.report_error(ctx, &p.pack, &p.point, &p.message, false);
        }
        self.failed_now.clear();
    }

    /// The answers of the packs at `point`, with the pack that gave each. With `explain` set, nothing
    /// is recorded or metered and a failing hook is just skipped, so asking changes nothing.
    fn answer_hook(
        &mut self,
        point: &'static HookPoint,
        world: &WorldState,
        subject: EntityId,
        other: Option<EntityId>,
        explain: bool,
    ) -> Vec<(String, i64)> {
        let mut answers = Vec::new();
        let tick = world.clock.tick();
        let per_call = self.limits.fuel_per_call;
        for i in 0..self.packs.len() {
            let Some(pack) = self.packs.get(i) else {
                continue;
            };
            if world.ext.is_quarantined(&pack.id) || self.failed_now.contains(&pack.id) {
                continue;
            }
            let handlers: Vec<HandlerId> = pack
                .reg
                .hooks
                .iter()
                .filter(|h| h.point == point.id)
                .map(|h| h.handler)
                .collect();
            if handlers.is_empty() {
                continue;
            }
            let pack_id = pack.id.clone();
            let mut context = vec![
                ("tick", Val::Int(i64::try_from(tick).unwrap_or(i64::MAX))),
                ("pawn", self.entity_view(world, &pack_id, subject)),
            ];
            if let Some(o) = other {
                context.push(("other", self.entity_view(world, &pack_id, o)));
            }
            let args = Val::map([("ctx", Val::map(context))]);
            let label = format!("hook {}", point.id);
            for h in handlers {
                let called = if explain {
                    match self.packs.get_mut(i) {
                        Some(pack) => pack.vm.call(h, &args, Fuel(per_call)),
                        None => break,
                    }
                } else {
                    self.timed_call(i, h, &args, Fuel(per_call), &label)
                };
                match called {
                    Ok(r) => {
                        if let (Some(m), false) = (&self.meter, explain) {
                            m.record_call(&pack_id, &format!("hook {}", point.id), r.fuel);
                        }
                        match r.value {
                            Val::Int(v) => answers.push((pack_id.clone(), v)),
                            _ if explain => break,
                            other => {
                                self.pending.push(PendingError {
                                    pack: pack_id.clone(),
                                    point: format!("hook {}", point.id),
                                    message: format!(
                                        "a hook must return an integer, not {other:?}"
                                    ),
                                });
                                self.failed_now.push(pack_id.clone());
                                break;
                            }
                        }
                    }
                    Err(_) if explain => break,
                    Err(e) => {
                        self.pending.push(PendingError {
                            pack: pack_id.clone(),
                            point: format!("hook {}", point.id),
                            message: e.to_string(),
                        });
                        self.failed_now.push(pack_id.clone());
                        break;
                    }
                }
            }
        }
        answers
    }
}

struct ScriptSystem {
    id: String,
    host: Arc<Mutex<ScriptHost>>,
    pack_index: usize,
    system_index: usize,
}

impl System<Playground> for ScriptSystem {
    fn id(&self) -> &str {
        &self.id
    }

    fn run(&mut self, ctx: &mut TickCtx<'_>) {
        lock(&self.host).run_system(self.pack_index, self.system_index, ctx);
    }
}

struct Maintenance {
    host: Arc<Mutex<ScriptHost>>,
}

impl System<Playground> for Maintenance {
    fn id(&self) -> &str {
        "script.maintenance"
    }

    fn run(&mut self, ctx: &mut TickCtx<'_>) {
        lock(&self.host).maintain(ctx);
    }
}

/// The hook host the sim installs.
pub struct HostHooks(pub Arc<Mutex<ScriptHost>>);

impl PackHost<Playground> for HostHooks {
    fn listens(&self, kind: &str) -> bool {
        lock(&self.0).listens(kind)
    }

    fn deliver(&mut self, ctx: &mut TickCtx<'_>, events: &[Event]) {
        lock(&self.0).deliver_events(ctx, events);
    }
}

impl HookHost<Playground> for HostHooks {
    fn ask(
        &mut self,
        point: &'static HookPoint,
        world: &WorldState,
        subject: EntityId,
    ) -> Vec<i64> {
        lock(&self.0)
            .answer_hook(point, world, subject, None, false)
            .into_iter()
            .map(|(_, v)| v)
            .collect()
    }

    fn ask_about(
        &mut self,
        point: &'static HookPoint,
        world: &WorldState,
        subject: EntityId,
        other: EntityId,
    ) -> Vec<(String, i64)> {
        lock(&self.0).answer_hook(point, world, subject, Some(other), false)
    }

    fn explain_about(
        &mut self,
        point: &'static HookPoint,
        world: &WorldState,
        subject: EntityId,
        other: EntityId,
    ) -> Vec<(String, i64)> {
        lock(&self.0).answer_hook(point, world, subject, Some(other), true)
    }

    fn describe(&self, world: &WorldState, subject: EntityId) -> Vec<PackComponent> {
        lock(&self.0).describe(world, subject)
    }

    fn take_overruns(&mut self) -> Vec<Overrun> {
        lock(&self.0).take_overruns()
    }

    fn explain(
        &mut self,
        point: &'static HookPoint,
        world: &WorldState,
        subject: EntityId,
    ) -> Vec<(String, i64)> {
        lock(&self.0).answer_hook(point, world, subject, None, true)
    }
}

/// Adds the host's systems to `pipeline` (in pack load order, then registration order) and returns the hook
/// host to give the sim.
pub fn install(
    host: &Arc<Mutex<ScriptHost>>,
    pipeline: &mut Pipeline,
) -> Result<HostHooks, String> {
    // Pack actions join the closed registry before anything else is built from it (D-096).
    let actions: Vec<ActionDef> = lock(host).actions.clone();
    if !actions.is_empty() {
        let registry = ActionRegistry::with_extra(actions).map_err(|e| e.to_string())?;
        pipeline.replace_actions(Arc::new(registry));
    }
    let layout: Vec<(usize, usize, String, VmCadence, Option<String>)> = {
        let h = lock(host);
        h.packs
            .iter()
            .enumerate()
            .flat_map(|(pi, p)| {
                p.reg.systems.iter().enumerate().map(move |(si, s)| {
                    (
                        pi,
                        si,
                        format!("{}.{}", p.id, s.id),
                        s.cadence,
                        s.after.clone(),
                    )
                })
            })
            .collect()
    };
    for (pack_index, system_index, id, cadence, after) in layout {
        let slot = after
            .as_deref()
            .map_or(Some(SystemSlot::Maintenance), slot_of)
            .ok_or_else(|| format!("system {id}: unknown anchor"))?;
        let cadence = match cadence {
            VmCadence::Tick => Cadence::Tick,
            VmCadence::Minute => Cadence::Minute,
            VmCadence::Slot => Cadence::Slot,
            VmCadence::Day => Cadence::Day,
        };
        pipeline
            .add_extension(
                slot,
                Placement::After,
                cadence,
                Box::new(ScriptSystem {
                    id,
                    host: Arc::clone(host),
                    pack_index,
                    system_index,
                }),
            )
            .map_err(|e| e.to_string())?;
    }
    pipeline
        .add_extension(
            SystemSlot::Maintenance,
            Placement::After,
            Cadence::Tick,
            Box::new(Maintenance {
                host: Arc::clone(host),
            }),
        )
        .map_err(|e| e.to_string())?;
    Ok(HostHooks(Arc::clone(host)))
}

/// Starts a host for `packs` and installs it into `pipeline`: the one call the runtime makes when it builds
/// a pipeline (also when it rebuilds one for a restored or shadow sim, which is what makes "rebuild every VM
/// at any tick" the normal path rather than a special case).
pub fn attach(
    packs: &[ScriptPackInput],
    seed: u64,
    limits: ScriptLimits,
    pipeline: &mut Pipeline,
) -> Result<(Arc<Mutex<ScriptHost>>, HostHooks), String> {
    attach_with_meter(packs, seed, limits, None, pipeline)
}

/// Like [`attach`], also recording handler costs into `meter` (suggestion S-036).
pub fn attach_with_meter(
    packs: &[ScriptPackInput],
    seed: u64,
    limits: ScriptLimits,
    meter: Option<Arc<ScriptMeter>>,
    pipeline: &mut Pipeline,
) -> Result<(Arc<Mutex<ScriptHost>>, HostHooks), String> {
    let mut h = ScriptHost::new(packs, seed, limits);
    h.set_meter(meter);
    let host = Arc::new(Mutex::new(h));
    let hooks = install(&host, pipeline)?;
    Ok((host, hooks))
}
