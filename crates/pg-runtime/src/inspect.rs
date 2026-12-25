//! Building the resident inspector's data from the world (milestone 1.7). Read-only: the inspector looks at
//! the simulation, never changes it.

use ob_content::{ActionId, Origin};
use pg_core::activity::{REGARD_BY, REGARD_SHIFT};
use pg_core::canon::Canon;
use pg_core::conversation::{recall, Spoken};
use pg_core::hooks::HookEffect;
use pg_core::id::EntityId;
use pg_core::memory::{is_persistent, select_relevant_memories, Context};
use pg_core::pipeline::TownPipeline;
use pg_core::reason::{Explain, ReasonCode};
use pg_core::sim::Sim;
use pg_core::time::DayClock;
use pg_ui_model::inspector::{
    ConversationRow, MemoryRow, PackComponentRow, PackEffectRow, PairEffectRow, PlanAnswerRow,
    RelationshipRow, ResidentView, Said,
};

/// Memories shown, best first.
const MEMORIES: usize = 6;
/// Relationships shown, strongest feelings first.
const RELATIONSHIPS: usize = 8;
/// Remembered conversations shown, newest first.
const CONVERSATIONS: usize = 3;

fn given(full: &str) -> String {
    full.split_whitespace().next().unwrap_or(full).to_owned()
}

/// The people `id` feels most strongly about, strongest first (ties by pair).
fn strongest_ties(sim: &Sim, id: EntityId) -> Vec<EntityId> {
    let mut rels: Vec<_> = sim.world().game.relationships.of(id).collect();
    rels.sort_by(|a, b| {
        b.affinity
            .abs()
            .cmp(&a.affinity.abs())
            .then(a.key.cmp(&b.key))
    });
    rels.into_iter()
        .filter_map(|r| r.key.other(id))
        .take(RELATIONSHIPS)
        .collect()
}

fn effect_row(e: HookEffect) -> PackEffectRow {
    PackEffectRow {
        point: e.point.to_owned(),
        value: e.resolved,
        packs: e.packs,
    }
}

/// The pack that registered `action`, or `None` for the game's own actions and ones nobody registered.
fn pack_of(sim: &Sim, action: &ActionId) -> Option<String> {
    match &sim.pipeline().actions().get(action)?.origin {
        Origin::Pack(p) => Some(p.to_string()),
        Origin::Builtin => None,
    }
}

/// What packs did to the answer of a plan, if its reason says they moved it.
fn moved_by_packs(reason: &ReasonCode) -> Option<(i64, Vec<(String, i64)>)> {
    let int = |c: &Canon| match c {
        Canon::Int(i) => i64::try_from(*i).ok(),
        _ => None,
    };
    let shift = int(reason.param(REGARD_SHIFT)?)?;
    let packs = match reason.param(REGARD_BY) {
        Some(Canon::Map(m)) => m
            .iter()
            .filter_map(|(p, v)| Some((p.clone(), int(v)?)))
            .collect(),
        _ => Vec::new(),
    };
    Some((shift, packs))
}

/// What the inspector shows for `id`, or `None` if there is no such resident.
pub fn resident_view(sim: &mut Sim, id: EntityId) -> Option<ResidentView> {
    let effects = sim.explain_hooks(id);
    let known = strongest_ties(sim, id);
    let pairs: Vec<_> = known
        .iter()
        .flat_map(|o| sim.explain_hooks_about(id, *o).into_iter().map(|e| (*o, e)))
        .collect();
    let sim: &Sim = sim;
    let world = sim.world();
    let p = world.game.pawns.get(id)?;
    let content = sim.content();
    let data = content.map(|c| c.game());
    let name = |who: EntityId| {
        world
            .game
            .pawns
            .get(who)
            .map_or_else(|| who.to_string(), |o| o.name.clone())
    };
    let now = world.clock.tick();
    let persistent = |m: &pg_core::social::Memory| {
        data.and_then(|d| d.memory.as_ref())
            .is_some_and(|mp| is_persistent(m, mp))
    };
    let memories = select_relevant_memories(
        &p.memories,
        &Context {
            now,
            with: p.talk.as_ref().map(|t| t.partner),
            topic: p.talk.as_ref().map(|t| t.topic.as_str()),
        },
        MEMORIES,
    )
    .into_iter()
    .map(|r| MemoryRow {
        summary_key: r.memory.summary_key.clone(),
        other: r
            .memory
            .participants
            .first()
            .map_or_else(String::new, |o| given(&name(*o))),
        importance: r.memory.importance,
        persistent: persistent(r.memory),
        reasons: r.reasons.iter().map(|x| x.text()).collect(),
    })
    .collect();
    let relationships = known
        .iter()
        .filter_map(|o| world.game.relationships.get(id, *o))
        .map(|r| RelationshipRow {
            other: r.key.other(id).map_or_else(String::new, name),
            label: r.label.clone(),
            affinity: r.affinity,
            last_topic: r.last_topic.clone(),
        })
        .collect();
    let mut conversations = Vec::new();
    if let Some(params) = data.and_then(|d| d.conversation.as_ref()) {
        let mut talks: Vec<_> = p.memories.iter().filter(|m| m.talk.is_some()).collect();
        talks.sort_by(|a, b| b.tick.cmp(&a.tick).then(a.id.cmp(&b.id)));
        for m in talks.into_iter().take(CONVERSATIONS) {
            let Some(lines) = recall(world, params, id, m) else {
                continue;
            };
            let record = m.talk.as_ref()?;
            conversations.push(ConversationRow {
                summary_key: m.summary_key.clone(),
                other: m
                    .participants
                    .first()
                    .map_or_else(String::new, |o| given(&name(*o))),
                tone: record.tone.clone(),
                recorded: !record.lines.is_empty(),
                lines: lines
                    .into_iter()
                    .map(|l| {
                        let said = match l.said {
                            Spoken::Written(t) => Said::Written(t),
                            Spoken::Key { key, memory } => Said::Key {
                                key,
                                name: given(&name(l.speaker)),
                                other: given(&name(l.listener)),
                                memory,
                            },
                        };
                        (given(&name(l.speaker)), said)
                    })
                    .collect(),
            });
        }
    }
    let strings = content.map(|c| c.strings());
    let sentence = |r: &pg_core::reason::ReasonCode| match strings {
        Some(s) => r.explain_in(s, "en"),
        None => r.explain(),
    };
    let slot_minutes = world.game.settings.slot_minutes.get();
    let minute_now =
        u32::try_from(now % pg_core::time::TICKS_PER_DAY / pg_core::time::TICKS_PER_GAME_MINUTE)
            .unwrap_or(0);
    let mut plan = Vec::new();
    let mut plan_notes = Vec::new();
    if let Some(s) = p.schedule.as_ref().filter(|s| s.day == world.clock.day()) {
        for r in s.by_start() {
            let (from, to) = (
                r.start.saturating_mul(slot_minutes),
                r.end().saturating_mul(slot_minutes),
            );
            plan.push(pg_ui_model::inspector::PlanRow {
                from,
                to,
                action: r.action.to_string(),
                pack: pack_of(sim, &r.action),
                because: sentence(&r.reason),
                now: (from..to).contains(&minute_now),
            });
        }
        for d in &s.dropped {
            plan_notes.push(sentence(&d.reason));
        }
    }
    if let Some(f) = &p.last_failure {
        plan_notes.push(sentence(f));
    }
    Some(ResidentView {
        id,
        name: p.name.clone(),
        occupation: p.occupation.as_ref().map(|o| {
            data.and_then(|d| d.occupations.get(&o.template))
                .map_or_else(
                    || format!("occupation.{}", o.template),
                    |d| d.name_key.clone(),
                )
        }),
        mood: p.mood.clone(),
        outgoing: p.outgoing,
        activity: p
            .task
            .as_ref()
            .map_or_else(|| "free".to_owned(), |t| t.action.to_string()),
        activity_pack: p.task.as_ref().and_then(|t| pack_of(sim, &t.action)),
        talking_with: p.talk.as_ref().map(|t| given(&name(t.partner))),
        needs: p.needs.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        memories,
        relationships,
        conversations,
        plan,
        plan_notes,
        pack_effects: effects.into_iter().map(effect_row).collect(),
        pack_components: sim
            .pack_components(id)
            .into_iter()
            .map(|c| PackComponentRow {
                component: c.component,
                fields: c.fields,
                changed_by: c.changed_by,
            })
            .collect(),
        pack_pair_effects: pairs
            .into_iter()
            .map(|(other, e)| PairEffectRow {
                other: name(other),
                effect: effect_row(e),
            })
            .collect(),
        plan_answers: world
            .game
            .commitments
            .iter()
            .map(|(_, c)| c)
            .filter(|c| c.day == world.clock.day() && c.parties().contains(&id))
            .filter_map(|c| {
                let (shift, packs) = moved_by_packs(c.reason.as_ref()?)?;
                Some(PlanAnswerRow {
                    proposer: name(c.proposer),
                    invitee: name(c.invitee),
                    state: c.state.name().to_owned(),
                    shift,
                    packs,
                })
            })
            .collect(),
    })
}

/// What packs are doing to `id`, one English line each: the inspector's developer section as text, for
/// `pg residents inspect`.
pub fn pack_lines(sim: &mut Sim, id: EntityId) -> Vec<String> {
    let Some(view) = resident_view(sim, id) else {
        return Vec::new();
    };
    let Some(content) = sim.content() else {
        return Vec::new();
    };
    let strings = content.strings();
    pg_ui_model::inspector::pack_lines(&view, &|key, args| strings.text("en", key, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_content::{ComponentRegistry, DirPack, Limits};
    use pg_core::commands::Command;
    use pg_core::content::{load_pack, ContentSet};
    use pg_core::input::SimInput;
    use pg_core::pipeline::Pipeline;
    use pg_core::world::WorldState;
    use std::sync::Arc;

    fn town() -> Sim {
        let dir = format!("{}/../../data/base", env!("CARGO_MANIFEST_DIR"));
        let pack = load_pack(&DirPack::new(dir), &Limits::default()).unwrap();
        let content =
            Arc::new(ContentSet::build(vec![pack], ComponentRegistry::builtin()).unwrap());
        let mut sim =
            Sim::new(WorldState::new("Look", "inspect"), Pipeline::new()).with_content(content);
        sim.submit(
            0,
            SimInput::Command {
                actor: None,
                cmd: Command::GenerateTown {
                    w: 48,
                    h: 36,
                    water: 15,
                    residents: 12,
                    tone: "standard".into(),
                },
            },
        )
        .unwrap();
        sim
    }

    #[test]
    fn a_resident_view_explains_todays_plan_in_time_order() {
        let mut sim = town();
        sim.run_ticks(20_000).unwrap();
        let v = resident_view(&mut sim, EntityId::new(pg_core::id::Kind::Pawn, 1)).unwrap();
        assert!(!v.plan.is_empty(), "a working resident has a day planned");
        assert!(v.plan.windows(2).all(|w| w[0].from <= w[1].from));
        assert!(v
            .plan
            .iter()
            .all(|r| r.from < r.to && !r.because.is_empty()));
        assert!(
            v.plan.iter().filter(|r| r.now).count() <= 1,
            "at most one stretch is happening now"
        );
        // The reasons are sentences, not codes.
        assert!(
            v.plan.iter().all(|r| !r.because.contains('_')),
            "{:?}",
            v.plan
        );
    }

    #[test]
    fn a_resident_view_has_needs_memories_with_reasons_relationships_and_remembered_talks() {
        let mut sim = town();
        sim.run_ticks(20_000).unwrap();
        let id = EntityId::new(pg_core::id::Kind::Pawn, 1);
        let v = resident_view(&mut sim, id).unwrap();
        assert_eq!(v.id, id);
        assert!(v.needs.len() >= 3 && v.occupation.is_some());
        assert!(!v.memories.is_empty() && v.memories.len() <= MEMORIES);
        assert!(
            v.memories.iter().all(|m| !m.other.contains(' ')),
            "first names"
        );
        assert!(v.relationships.len() <= RELATIONSHIPS);
        assert!(v
            .relationships
            .windows(2)
            .all(|w| w[0].affinity.abs() >= w[1].affinity.abs()));
        assert!(
            !v.conversations.is_empty(),
            "the resident has talked by now"
        );
        assert!(v.conversations.len() <= CONVERSATIONS);
        assert!(v.conversations.iter().all(|c| !c.lines.is_empty()));
        assert!(resident_view(&mut sim, EntityId::new(pg_core::id::Kind::Pawn, 999)).is_none());
    }
}
