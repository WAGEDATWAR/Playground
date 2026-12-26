//! `content`: check, list, compare and describe content packs.

use crate::Command;
use ob_content::schema::{FieldSchema, ParamSchema};
use ob_content::{load_pack, ComponentRegistry, ContentSet, GameTables, LoadedPack};
use ob_content::{DirPack, Limits, TemplateId, ValidationReport};
use ob_kernel::canon::{Canon, ToCanon};
use std::process::ExitCode;
use std::sync::Arc;

/// What the content commands need to know about a game.
pub trait ContentTool: 'static {
    /// The game's own tables in a pack; `()` for a game without any.
    type Tables: GameTables;

    /// The game's name, for the titles of the JSON Schemas.
    const GAME: &'static str;

    /// The packs a command works on when none are named.
    const DEFAULT_PACKS: &'static [&'static str];

    /// Every component a template may use.
    fn components() -> ComponentRegistry;

    /// Checks only the game can make on a whole content set.
    fn check(_set: &ContentSet<Self::Tables>) -> ValidationReport {
        ValidationReport::new()
    }
}

/// `content` with all its subcommands.
pub fn commands<T: ContentTool>() -> Vec<Command> {
    vec![Command::new(
        "content",
        "\
    {tool} content lint [pack-dir...]         Load and validate packs. Exit 1 on errors.
    {tool} content tree [--dot] [pack-dir...] Which template extends which, with each pack (or Graphviz).
    {tool} content list [pack-dir...]         List every resolved template: pack, chain depth, tags, components.
    {tool} content resolve <id> [pack-dir...] Show a template's inheritance chain, which template sets each
                                          component, and the fully resolved result.
    {tool} content components                 List the registered components and their parameter schemas.
    {tool} content diff <packs-a> <packs-b>   Compare two content sets (comma-separated pack dirs each).
    {tool} content hash [pack-dir...]         Each pack's id, version and content hash.
    {tool} content schema [manifest|templates]   JSON Schema for editors.
",
        content_cmd::<T>,
    )]
}

/// Loads and builds content from pack directories, with no output. Errors list every problem.
pub fn load_content<T: ContentTool>(dirs: &[String]) -> Result<Arc<ContentSet<T::Tables>>, String> {
    let mut packs = Vec::new();
    for dir in dirs {
        match load_pack(&DirPack::new(dir), &Limits::default()) {
            Ok(p) => packs.push(p),
            Err(report) => return Err(format!("cannot load pack '{dir}':\n{report}")),
        }
    }
    ContentSet::build(packs, T::components())
        .map(Arc::new)
        .map_err(|report| format!("content did not build:\n{report}"))
}

pub(crate) fn pack_dirs<T: ContentTool>(args: &[String]) -> Vec<String> {
    if args.is_empty() {
        T::DEFAULT_PACKS.iter().map(|d| (*d).to_owned()).collect()
    } else {
        args.to_vec()
    }
}

/// Loads every pack directory; prints any load errors and returns the packs that loaded.
fn load_all<G: GameTables>(dirs: &[String]) -> (Vec<LoadedPack<G>>, bool) {
    let mut packs = Vec::new();
    let mut ok = true;
    for dir in dirs {
        match load_pack(&DirPack::new(dir), &Limits::default()) {
            Ok(p) => {
                println!(
                    "loaded {dir}: pack '{}' v{}  {} template(s), {} file(s), {} byte(s), hash {}",
                    p.manifest.id,
                    p.manifest.version,
                    p.templates.len(),
                    p.file_count,
                    p.total_bytes,
                    p.hash.chars().take(12).collect::<String>()
                );
                for w in p.warnings.issues() {
                    println!("  {w}");
                }
                packs.push(p);
            }
            Err(report) => {
                ok = false;
                println!("FAILED to load {dir}:");
                print_report(&report);
            }
        }
    }
    (packs, ok)
}

fn print_report(report: &ValidationReport) {
    for issue in report.issues() {
        println!("  {issue}");
    }
}

fn build<T: ContentTool>(dirs: &[String]) -> Result<ContentSet<T::Tables>, String> {
    let (packs, loaded_ok) = load_all(dirs);
    if !loaded_ok {
        return Err("one or more packs failed to load".into());
    }
    ContentSet::build(packs, T::components()).map_err(|report| {
        println!("content set FAILED to build:");
        print_report(&report);
        format!("{} error(s)", report.error_count())
    })
}

fn pretty(c: &Canon) -> String {
    match serde_json::from_str::<serde_json::Value>(&c.to_canonical_string()) {
        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_else(|_| c.to_canonical_string()),
        Err(_) => c.to_canonical_string(),
    }
}

fn content_cmd<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("lint") => lint::<T>(&args[1..]),
        Some("list") => list::<T>(&args[1..]),
        Some("resolve") => resolve::<T>(&args[1..]),
        Some("components") => Ok(components::<T>()),
        Some("diff") => diff::<T>(&args[1..]),
        Some("schema") => schema::<T>(&args[1..]),
        Some("hash") => hash::<T>(&args[1..]),
        Some("tree") => tree::<T>(&args[1..]),
        Some(other) => Err(format!(
            "unknown content command '{other}' (try lint, list, tree, resolve, components, diff, schema, hash)"
        )),
        None => Err("content needs a command: lint, list, resolve, components".into()),
    }
}

/// `content tree [--dot] [pack-dir...]` (S-015): which template extends which, with the pack each comes
/// from; `--dot` prints Graphviz instead. Chains deeper than five templates are flagged.
fn tree<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let dot = args.iter().any(|a| a == "--dot");
    let dirs: Vec<String> = args.iter().filter(|a| *a != "--dot").cloned().collect();
    let set = build::<T>(&pack_dirs::<T>(&dirs))?;
    let forest = ob_content::tree::forest(&set);
    if dot {
        print!("{}", ob_content::tree::render_dot(&forest));
    } else {
        print!("{}", ob_content::tree::render_text(&forest));
        let deepest = forest
            .iter()
            .map(ob_content::tree::depth)
            .max()
            .unwrap_or(0);
        println!(
            "
{} template(s) in {} tree(s); deepest chain {deepest}",
            set.len(),
            forest.len()
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// `content hash [pack-dir...]`: each pack's id, version and full content hash (what a replay or save
/// records as the content it was made with). Used when a golden log must be re-pinned after a pack changed.
fn hash<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let set = build::<T>(&pack_dirs::<T>(args))?;
    for r in set.refs() {
        println!("{} {} {}", r.pack_id, r.version, r.hash);
    }
    Ok(ExitCode::SUCCESS)
}

/// `content diff <packs-a> <packs-b>`: each side is one or more pack directories, comma-separated.
fn diff<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let [a, b] = args else {
        return Err(
            "usage: content diff <pack-dirs-a> <pack-dirs-b> (each side: dir[,dir...])".into(),
        );
    };
    let side = |text: &str| -> Result<Arc<ContentSet<T::Tables>>, String> {
        load_content::<T>(&text.split(',').map(str::to_owned).collect::<Vec<_>>())
    };
    let (old, new) = (side(a)?, side(b)?);
    let d = ob_content::diff::diff(&old, &new);
    if d.is_empty() {
        println!("no differences");
        return Ok(ExitCode::SUCCESS);
    }
    for line in &d.packs {
        println!("pack {line}");
    }
    for id in &d.added {
        println!("+ {id}");
    }
    for id in &d.removed {
        println!("- {id}");
    }
    for (id, lines) in &d.changed {
        println!("~ {id}");
        for l in lines {
            println!("    {l}");
        }
    }
    println!(
        "{} added, {} removed, {} changed",
        d.added.len(),
        d.removed.len(),
        d.changed.len()
    );
    Ok(ExitCode::FAILURE) // like diff(1): non-zero when the sets differ
}

fn lint<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let dirs = pack_dirs::<T>(args);
    match build::<T>(&dirs) {
        Ok(set) => {
            let extra = T::check(&set);
            if !extra.is_empty() {
                for i in extra.issues() {
                    println!("  {i}");
                }
            }
            if !extra.is_ok() {
                println!(
                    "LINT FAILED: {} error(s) in the game data",
                    extra.error_count()
                );
                return Ok(ExitCode::FAILURE);
            }
            let warnings = set.warnings().warnings().count() + extra.warnings().count();
            println!(
                "OK: {} template(s) from {} pack(s) [load order: {}], {warnings} warning(s)",
                set.len(),
                dirs.len(),
                set.load_order()
                    .iter()
                    .map(|p| p.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            Ok(ExitCode::SUCCESS)
        }
        Err(msg) => {
            println!("LINT FAILED: {msg}");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn list<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let set = build::<T>(&pack_dirs::<T>(args))?;
    println!(
        "\n{:<24} {:<10} {:<6} {:<28} components",
        "template", "pack", "depth", "tags"
    );
    for id in set.ids() {
        let Some(r) = set.get(id) else { continue };
        let tags = r
            .tags()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let comps = r
            .components()
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "{:<24} {:<10} {:<6} {:<28} {comps}",
            id.to_string(),
            set.origin(id).map(ToString::to_string).unwrap_or_default(),
            r.chain().len(),
            tags
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn resolve<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let id_text = args
        .first()
        .ok_or("content resolve needs <template-id> [pack-dir...]")?;
    let id: TemplateId = id_text.parse().map_err(|e| format!("{e}"))?;
    let set = build::<T>(&pack_dirs::<T>(&args[1..]))?;
    let Some(resolved) = set.get(&id) else {
        println!("no template named '{id}'. Known templates:");
        for known in set.ids() {
            println!("  {known}");
        }
        return Ok(ExitCode::FAILURE);
    };
    println!("\n{id}");
    println!(
        "  chain (root -> leaf): {}",
        resolved
            .chain()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" > ")
    );
    println!(
        "  tags: {}",
        resolved
            .tags()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("  provenance (which template sets or deletes each component):");
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for link in resolved.chain() {
        if let Some(src) = set.source(link) {
            names.extend(src.components.keys().map(ToString::to_string));
        }
    }
    for name in &names {
        let mut parts = Vec::new();
        for link in resolved.chain() {
            if let Some(src) = set.source(link) {
                if let Some((_, op)) = src.components.iter().find(|(k, _)| k.as_str() == name) {
                    parts.push(format!(
                        "{link}{}",
                        if op.is_none() { " (deletes)" } else { "" }
                    ));
                }
            }
        }
        println!("    {name}: {}", parts.join(" -> "));
    }
    println!("  resolved components:");
    for (name, params) in resolved.components() {
        println!("    {name}: {}", params.to_canonical_string());
    }
    println!("\nfull resolved form:\n{}", pretty(&resolved.to_canon()));
    Ok(ExitCode::SUCCESS)
}

/// One-line description of a field shape, for the commands that list declared fields.
pub fn describe_field(field: &FieldSchema) -> String {
    describe(field)
}

fn describe(field: &FieldSchema) -> String {
    match field {
        FieldSchema::Any => "any value".into(),
        FieldSchema::Int { min, max } => format!("int {min}..={max}"),
        FieldSchema::Bool => "bool".into(),
        FieldSchema::Text { max_len } => format!("text(<= {max_len})"),
        FieldSchema::Enum(v) => format!("one of [{}]", v.join("|")),
        FieldSchema::Tag => "tag".into(),
        FieldSchema::TemplateRef => "template-id".into(),
        FieldSchema::Tile => "tile [x, y]".into(),
        FieldSchema::EntityId { kind } => format!("{kind} id"),
        FieldSchema::Optional(inner) => format!("optional {}", describe(inner)),
        FieldSchema::List { item, max_len } => format!("list(<= {max_len}) of {}", describe(item)),
        FieldSchema::Object(s) => format!("object {{{}}}", fields_summary(s)),
    }
}

fn fields_summary(schema: &ParamSchema) -> String {
    schema
        .fields
        .iter()
        .map(|(name, f)| {
            let req = if f.default.is_none() { "*" } else { "" };
            format!("{name}{req}: {}", describe(&f.schema))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn components<T: ContentTool>() -> ExitCode {
    println!("registered components (* = required field):\n");
    for def in T::components().iter() {
        println!("{}  - {}", def.name, def.doc);
        for (name, f) in &def.schema.fields {
            let default = f.default.as_ref().map_or_else(
                || "required".to_owned(),
                |d| format!("default {}", d.to_canonical_string()),
            );
            println!("    {name}: {}  ({default})", describe(&f.schema));
        }
        println!();
    }
    ExitCode::SUCCESS
}

fn schema<T: ContentTool>(args: &[String]) -> Result<ExitCode, String> {
    let canon = match args.first().map(String::as_str) {
        None | Some("manifest") => ob_content::jsonschema::manifest_schema(T::GAME),
        Some("templates") => ob_content::jsonschema::template_schema(T::GAME, &T::components()),
        Some(other) => {
            return Err(format!(
                "unknown schema '{other}' (try manifest or templates)"
            ))
        }
    };
    let value: serde_json::Value =
        serde_json::from_str(&canon.to_canonical_string()).map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?
    );
    Ok(ExitCode::SUCCESS)
}
