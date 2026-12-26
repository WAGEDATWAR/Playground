# Playground

A deterministic 2D pixel-art life-simulation sandbox for desktop. A small fictional town of residents who follow routines, form relationships and remember what happens; extendable with sandboxed Luau content packs.

**Status:** pre-alpha. Stage 0 (foundations), Stage 1 (a living town) and Stage 2 (schedules and social life) are built, and the engine under it, Oberon, is separated out: a desktop app opens, generates a town and runs it with residents who have needs and moods, follow occupation schedules, talk, form memories and relationships, and arrange to meet. Content packs can add data, components, systems, hooks and actions. There is no finished game yet and the art is generated placeholder art; saves and APIs may change without notice.

**Contributions:** not open yet. Issues and discussion are welcome; please hold pull requests until a contributing guide exists. Security reports: see [`SECURITY.md`](SECURITY.md).

**Licence:** [MIT](LICENSE).

- **Download:** [releases](https://github.com/WAGEDATWAR/Playground/releases) (Windows, Linux and macOS packages with performance numbers, from the next release tag on)
- Specification: [`docs/reference/`](docs/reference/)
- **Build and test it yourself:** [`docs/BUILDING.md`](docs/BUILDING.md)
- Build plan: [`docs/PLAN.md`](docs/PLAN.md) · changes: [`docs/CHANGELOG.md`](docs/CHANGELOG.md)
- Decisions: [`docs/DECISIONS.md`](docs/DECISIONS.md) · what is not built yet: [`docs/DEFERRALS.md`](docs/DEFERRALS.md)
- The engine split: [`docs/oberon/INDEX.md`](docs/oberon/INDEX.md)

Ids such as `S-070` in the documents and code are entries in a private list of suggestions; accepted ones are described where they were built.

## Layout

`oberon/` holds the engine, Oberon (`ob-*` crates), which builds without the game: see [its architecture](docs/oberon/ARCHITECTURE.md). `playground/` holds the game (`pg-game`, `pg-runtime`, `pg-app`, …) and `pg-cli`, the headless developer tool. `data/base` is the base game's own content pack, and `packs/cookbook` has the sample packs. See Blueprint §2.
