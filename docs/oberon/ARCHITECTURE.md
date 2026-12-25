# Oberon architecture

What the engine is, what a game must tell it, and the rules both sides keep. Version 0.1.0 (2026-12-25, D-110). It
describes what is built. The code is the authority on names and signatures; the invariants here may not change without
an engine decision (`docs/oberon/DECISIONS.md`).

This contract was §2.1 of Playground's Blueprint until v3.33. The Blueprint now says only how Playground fills it in.

## 1. In one page

Oberon runs deterministic simulations. A game declares its tables, commands, calendar and systems once, and gets a
world that saves, hashes, replays, rewinds and checks itself, sandboxed Luau packs, an AI client, a simulation thread
and developer tools.

```
GAME       Playground (playground/pg-*)      your game
TOOL       ob-cli
SHELLS     ob-runtime  ob-ui-model
SERVICES   ob-content  ob-api  ob-script  ob-persist  ob-ai  ob-host  ob-host-os
KERNEL     ob-kernel  ob-canon
PROOF      ob-sample  ob-conformance
```

| Crate | What it is |
| --- | --- |
| `ob-canon` | Canonical values (integers only), their text form, a strict JSON parser. Depends on nothing |
| `ob-kernel` | World, ids, tables, random streams, hashing, systems and slots, the tick, calendar, input, replay, shadow check, events, reasons, hooks, pack components |
| `ob-host`, `ob-host-os` | What the engine needs from the computer (files, secrets, network, clock, dialogs) as traits with in-memory doubles, and the desktop versions |
| `ob-content` | Packs: manifests, templates, components, schemas, checks, settings, strings, the event catalog |
| `ob-api` | The script API as data: the engine's `eng.*` functions, to which a game joins its own |
| `ob-script` | The Luau sandbox and the script host |
| `ob-persist` | Save slots, migrations, exports, bug bundles, crash reports |
| `ob-ai` | Providers, the client, keys, device sign-in |
| `ob-runtime` | The simulation thread, run states, autosave, keyframes, rewind, shadow verification, profiler |
| `ob-ui-model` | Widgets, layout, the developer overlay and console, as data |
| `ob-cli` | The developer tool a game builds its own from, and `ob`, the same tool for the sample game |
| `ob-sample` | Orchard, the smallest game: one kind, two tables, three slots, one command. **Start reading here** |
| `ob-conformance` | Nine checks every game must pass, as a library for its tests |

## 2. Rules

**Crates.** No `ob-*` crate depends on a game crate (ED-016). `ob-canon` depends on nothing and `ob-kernel` only on
`ob-canon`. Services depend on the kernel and on each other as `scripts/check_deps.py` lists. Luau is used only in
`ob-script`. There is no renderer: a game owns its own (ED-010).

**Kernel code.** `forbid(unsafe_code)`; no floats; no `HashMap` or `HashSet`; no clock and no `rand`; no `unwrap`,
`expect` or indexing on values that come from data; no dependency on the script VM.

**One writer.** Only commands, settings and systems change a world, inside a tick. Scripts, AI, tools and the UI
submit inputs, which are checked and recorded (ED-007).

**One owner.** Engine code changes in `oberon/` only. A game configures first, extends second and asks for a change in
the engine third (ED-006).

**Promotion on evidence.** A mechanism becomes the engine's when two games use it. Until then it stays in the game
(ED-004).

## 3. What stays stable

1. **A recorded hash does not move** unless a decision says so. A step that needs a new pin is a change of behaviour.
2. **Formats do not move** without a new schema version and a migration: entity id text, canonical form, saved world
   shape, input log, pack manifest.
3. **Names a game has shipped are for ever:** its hash domain, entity kind numbers, stream names, file magics, replay
   format and the names players' keys are stored under.

## 4. The kernel contract

A game implements `Game` once, on an empty marker type, and `StateModule` on the struct of its tables. Generics are
static, so nothing is looked up at run time because the kernel does not know the game's types. `check_declaration`,
called in one test of the game, finds what the compiler cannot: names used twice, a tick without slots, unknown boundaries.

### 4.1 World and tables

`World<G>` holds the kernel's fields (schema, meta, clock, id counters, random counters, pack components) and
`game: G::State`. `StateModule::tables()` lists each of the game's tables once, as one value or as named rows. The
saved form, the table hashes and the row hashes all come from that list, so they cannot disagree. Tables are sorted by
name, so the order they are listed in cannot change a hash.

`read` decodes the tables, `rebuild_derived` restores what is not saved, `accepts_components` says which entities packs
may write to. `Game::SCHEMA_VERSION` covers the whole saved world, the kernel's fields included. `Game::HASH_DOMAIN` is
mixed into the hash of every table that has rows, so two games' hashes cannot be confused.

### 4.2 Entity kinds and random streams

`Game::kinds()` is a checked `KindSet` of `KindId`s, each a number and a prefix (`pawn_1a`). The kernel keeps the
numbers from `0xFF00`. An unknown kind in a text or a save is an error that names it.

`Game::streams()` lists the game's random streams. A draw depends on the seed, the stream and its keys, never on what
was drawn before. Names starting with `event.` or `mod.` are the kernel's.

### 4.3 The tick

`Game::slots()` lists the places in a tick, in order, and `Game::system(slot)` builds what runs there. Packs add systems
before or after a named slot. The order is slot, then before, built-in, after, then order of registration.
`Game::pipeline(profile)` is what a recorded log is run with. A system gets a `TickCtx<G>`: the world, the calendar's
flags, the game's `Services` (caches; never saved, never able to change a result), content, hooks and `emit`.

### 4.4 Calendar

The kernel counts ticks. `Game::Calendar` names boundaries (Playground: minute, slot, day) and says which of them a tick
crossed. A system runs `Every(n)` ticks or `At(boundary)`. One boundary is the checkpoint, where the state hash is
recorded, and replay logs use its name. A system that waits for a boundary the calendar does not have is refused.

### 4.5 Commands, input and replay

`SimInput<G>` is a setting change, a command of the game, or a command of the kernel (`QuarantinePack` is the only
one). `Game::Command` and `Game::Setting` implement `GameInput`: read from canonical form, and `apply` to the world.
Inputs are ordered by `(tick, kind, actor, seq)` and all of them are recorded.

`ReplayLog<G>` runs a recording again and compares every checkpoint; `diff_logs` compares two recordings and `bisect`
finds the first tick where they part. `shadow::verify_span` runs a span a second time and compares.

### 4.6 Events, reasons and hooks

Events are a kind and a detail value, and are not hashed. `ob_content::events` holds a catalog of the kinds a game
declares, with the engine's own already in it. Reasons are codes with values; the game supplies the sentences. A hook is
a question the game asks packs at a named point, with bounds on the answer.

### 4.7 Not built

Fixed-point fractions and traits for space (DF-078), budgets and detail levels for systems (DF-094), modules shared by
several games (DF-079).

## 5. Services

Each service asks a game only for what it needs, on a small type of its own (ED-023). A game without saves writes no
`Saves`.

| Crate | What a game supplies |
| --- | --- |
| `ob-content` | `GameTables`: its own data tables in a pack, or `()`; its components and events |
| `ob-api` | `Api`: the name of its script area, its functions, types and hook points |
| `ob-script` | `ScriptBinding`: which entities packs can write to, the fields scripts read, the entity an event is about, and how to check and install what packs register |
| `ob-persist` | `Saves`: product name, file types, format names, what a manifest counts, migrations |
| `ob-ai` | `KeyNames` and the credential store's service name; its prompts |
| `ob-runtime` | `SimFactory`: how a simulation is built. `LoopGame`: what the UI sees, and what happens around a tick |
| `ob-ui-model` | the type of its own events and effects, and the overlay's and console's strings |
| `ob-cli` | `ContentTool`, `ReplayTool`, and commands of its own |

What a `LoopGame` does around a tick may change the world only by submitting inputs, so a replay without it ends the
same.

## 6. The developer tool

`ob_cli::Tool` is a list of commands with a name. The engine brings `selftest`, `rand`, `hash`, `id`, `replay`,
`content`, `strings`, `events`, `api` and `ai`; a game adds its own, also under one of the engine's (`ai
dialogue-test`). Playground's tool is `pg`. `ob` is the tool of the sample game, with one command of its own, `grow`.

Rust links a game into the program that runs it, so there is one tool per game and no single `ob` that loads games
(ED-024). Commands that work on Playground's own fixtures (`check`, `pins`, `bench`, `save`, `pack test` and others) are
still Playground's (DF-097).

```bash
cargo run -p ob-cli -- help
cargo run -p ob-cli -- grow --days 30 --log orchard.orlog
cargo run -p ob-cli -- replay orchard.orlog --snapshot-at 333
```

## 7. Starting a game

1. Copy the shape of `oberon/ob-sample/src/lib.rs`: a marker type, tables, one command, a calendar, slots and systems.
2. In a test, call `check_declaration` and the checks of `ob-conformance` on a world of yours.
3. Add services as you need them, one small trait each. `oberon/ob-cli/src/main.rs` shows saves, events and a tool for
   Orchard in one file.
4. Choose the names in section 3, point 3, with care. They cannot change once a player has a save.

## 8. Version and proof

All `ob-*` crates have one version. `ob_content::ENGINE_VERSION` is the same one, and it is what a pack's `engine`
field is checked against. The script API has its own version (`ob_api::API_VERSION`).

`python scripts/check_engine_alone.py` copies `oberon/` without Playground, runs the engine's tests there and grows an
orchard with `ob`. CI runs it on Linux. The engine still lives in Playground's repository; moving it out is X9 in
`docs/oberon/ROADMAP.md`, a separate decision.
