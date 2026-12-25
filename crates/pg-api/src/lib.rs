//! What Playground adds to the scripting API: its `pg.*` functions, what its scripts see of a pawn, and the
//! points where it asks packs for a value. The engine's `eng.*` half, and everything that reads the two
//! together (lint, hints, the generated definitions), is `ob-api`.
//!
//! Pure data, no VM. API 0.1 published the engine's functions under `pg.*`; those names keep working as aliases
//! through 0.x (D-097).
#![forbid(unsafe_code)]

use ob_api::{Api, ApiFn, ApiType, Combiner, HookPoint, Phase};

/// The top-level table of Playground's own functions.
const PG: &str = "pg";

/// The whole API a Playground pack sees.
pub static API: Api = Api {
    game: "Playground",
    root: PG,
    aliases_from: Some("0.1"),
    functions: FUNCTIONS,
    types: TYPES,
    hook_points: HOOK_POINTS,
    source: "pg-api",
    command: "pg api docs",
};

const TYPES: &[ApiType] = &[
    ApiType {
        name: "Entity",
        definition: "{ id: string, kind: string, x: number, y: number, needs: { [string]: number }?, mood: string?, outgoing: number?, occupation: string?, get: (self: Entity, component: string) -> { [string]: number }? }",
    },
    ApiType {
        name: "Context",
        definition: "{ tick: number, day: number, minute: number, cmd: CommandBuffer }",
    },
    ApiType {
        name: "Need",
        definition: "{ need: string, per_hour: number, company: boolean? }",
    },
    ApiType {
        name: "Condition",
        definition: "{ kind: \"need_at_most\" | \"need_at_least\", need: string, value: number } | { kind: \"capacity\", id: string, min: number } | { kind: \"company\", radius: number }",
    },
    ApiType {
        name: "ActionEffect",
        definition: "{ kind: \"add_need\", need: string, delta: number } | { kind: \"add_memory\", memory_type: string, impact: number, summary_key: string }",
    },
    ApiType {
        name: "ActionSpec",
        definition: "{ id: string, summary: string, within: number?, restores: { Need }?, preconditions: { Condition }?, effects: { ActionEffect }?, interruptible: boolean? }",
    },
    ApiType {
        name: "EventContext",
        definition: "{ tick: number, day: number, minute: number, cmd: CommandBuffer, pawn: Entity? }",
    },
];

const FUNCTIONS: &[ApiFn] = &[
    ApiFn {
        root: PG,
        module: "actions",
        name: "register",
        capability: Some("systems"),
        phase: Phase::Load,
        since: "0.2",
        deprecated_in: None,
        signature: "(spec: ActionSpec) -> ()",
        summary: "Adds an action `<pack>.<id>` to the closed action registry: walk to a place (the `at` tile) and stay for the reserved time, restoring needs while there, with declarative preconditions checked when the task starts and effects applied when it finishes. Occupations name it in their duties or leisure.",
    },
];

pub const HOOK_POINTS: &[HookPoint] = &[
    HookPoint {
    id: "movement.speed_modifier",
    combiner: Combiner::ProductPermille,
    min: 500,
    max: 1500,
    default: 1000,
    since: "0.1",
    summary: "Scales how fast a pawn walks, in permille (1000 is normal, 1500 is one and a half times as fast).",
    context: "pawn: Entity",
    pair: false,
},
HookPoint {
    id: "memory.importance_modifier",
    combiner: Combiner::ProductPermille,
    min: 500,
    max: 2000,
    default: 1000,
    since: "0.1",
    summary: "Scales how important a new memory is to the pawn who forms it, in permille (1000 leaves it alone). Important memories fade more slowly and the most important never fade.",
    context: "pawn: Entity",
    pair: false,
},
HookPoint {
    id: "relationship.delta_modifier",
    combiner: Combiner::ProductPermille,
    min: 0,
    max: 2000,
    default: 1000,
    since: "0.1",
    summary: "Scales the change a conversation makes to a relationship, in permille (1000 leaves it alone, 0 cancels it). The pair's daily cap still applies afterwards.",
    context: "pawn: Entity (the lower id of the pair)",
    pair: false,
},
HookPoint {
    id: "need.decay_modifier",
    combiner: Combiner::ProductPermille,
    min: 500,
    max: 2000,
    default: 1000,
    since: "0.1",
    summary: "Scales how fast all of a pawn's needs fall, in permille (1000 is normal, 700 means the pawn needs to eat, sleep and socialise less often, 1500 more often). Asked once a game minute for each pawn.",
    context: "pawn: Entity",
    pair: false,
},
HookPoint {
    id: "mood.comfort_shift",
    combiner: Combiner::Sum,
    min: -300,
    max: 300,
    default: 0,
    since: "0.1",
    summary: "Added to each need level the mood rules look at, so a positive answer makes a pawn feel better off than its needs say and a negative one worse off. Needs and their effects on what a pawn can do are unchanged; only the mood is. Asked once a game minute for each pawn.",
    context: "pawn: Entity",
    pair: false,
},
HookPoint {
    id: "conversation.chance_modifier",
    combiner: Combiner::ProductPermille,
    min: 0,
    max: 2000,
    default: 1000,
    since: "0.1",
    summary: "Scales the chance that two residents who are free to talk start a conversation, in permille (0 means never, 2000 twice as likely). Asked for each pair that could talk, once a game minute.",
    context: "pawn: Entity (the lower id of the pair)",
    pair: false,
},
HookPoint {
    id: "schedule.leisure_weight",
    combiner: Combiner::ProductPermille,
    min: 0,
    max: 2000,
    default: 1000,
    since: "0.2",
    summary: "Scales how much a pawn wants to fill free time with planned leisure rather than leave it open, in permille (0 means leave it all open, 2000 twice as keen). Asked when a pawn's day is planned or replanned.",
    context: "pawn: Entity",
    pair: false,
},
HookPoint {
    id: "commitment.accept_modifier",
    combiner: Combiner::Sum,
    min: -300,
    max: 300,
    default: 0,
    since: "0.2",
    summary: "Added to how the invitee regards the proposer (affinity points, -1000..1000) when the invitee decides whether they are on too bad terms to meet; positive makes a yes likelier. A busy day still means no: the schedules must fit either way. Asked once per proposal the invitee answers, only for pairs who know each other.",
    context: "pawn: Entity (the invitee), other: Entity (the proposer)",
    pair: true,
}];

#[cfg(test)]
mod tests;
