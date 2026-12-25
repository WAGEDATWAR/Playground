//! The Luau implementation of [`ScriptVm`], over `mlua` (Blueprint §23.4, §23.15).
//!
//! This is the **only** file in the workspace that names the binding crate. The sandbox profile is built in
//! three layers: the standard libraries that are opened at all (no `io`, `os`, `debug`, `package`,
//! `coroutine`, `vector`), the trusted `prelude.luau` that trims and replaces what remains, and Luau's own
//! sandbox mode that seals the library tables read-only. The API tables (`eng`, and the game's own) are built here
//! from the game's [`ob_api::Api`], so a pack sees exactly the functions its capabilities allow and nothing else.

use crate::parse;
use crate::vm::{
    CallResult, EventHandlerSpec, Fuel, GameSpec, HandlerId, HookSpec, LogLevel, Registrations,
    ScriptCommand, ScriptVm, SourceChunk, Val, VmConfig, VmError, MAX_DEPTH, MAX_INT, MAX_ITEMS,
    MAX_STRING,
};
use mlua::chunk::{ChunkMode, Compiler};
use mlua::{Error, Function, Lua, LuaOptions, RegistryKey, StdLib, Table, Value, VmState};
use ob_api::{ApiFn, Phase, ENGINE};
use ob_kernel::rng::{Key, Rng, Seed, Stream};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const PRELUDE: &str = include_str!("prelude.luau");
/// Longest source file a pack may stage.
pub const MAX_SOURCE_BYTES: usize = 512 * 1024;
const MAX_LOG_LINES_PER_CALL: usize = 16;
const MAX_LOG_LINE: usize = 256;
const MAX_COMMANDS: usize = 1024;
/// Globals the prelude replaces: the compiler must not treat them as the builtins.
const MUTABLE_GLOBALS: [&str; 5] = ["pairs", "setmetatable", "tostring", "print", "require"];
/// Builtin fast-calls switched off: everything the prelude replaces or removes.
const DISABLED_BUILTINS: [&str; 33] = [
    "pairs",
    "setmetatable",
    "tostring",
    "print",
    "require",
    "math.acos",
    "math.asin",
    "math.atan2",
    "math.atan",
    "math.cosh",
    "math.cos",
    "math.deg",
    "math.exp",
    "math.fmod",
    "math.frexp",
    "math.ldexp",
    "math.log10",
    "math.log",
    "math.modf",
    "math.pow",
    "math.rad",
    "math.sinh",
    "math.sin",
    "math.sqrt",
    "math.tanh",
    "math.tan",
    "math.round",
    "math.lerp",
    "math.map",
    "math.noise",
    "math.random",
    "math.randomseed",
    "math.pi",
];
/// Event handlers one pack may register.
const MAX_EVENT_HANDLERS: usize = 32;

/// What the host and the interrupt callback share about fuel.
struct FuelState {
    used: AtomicU64,
    /// The absolute `used` value at which the current call runs out.
    limit: AtomicU64,
    /// The budget the current call was given, for error messages.
    budget: AtomicU64,
    exhausted: AtomicBool,
}

#[derive(Default)]
struct Shared {
    /// `true` only while the entry script runs; registration functions refuse otherwise.
    loading: bool,
    reg: Registrations,
    handlers: Vec<RegistryKey>,
    /// Sources by path (`scripts/main.luau`) and by module name (`scripts/main`).
    sources: BTreeMap<String, String>,
    log: Vec<(LogLevel, String)>,
}

pub struct LuauVm {
    lua: Lua,
    cfg: VmConfig,
    shared: Arc<Mutex<Shared>>,
    fuel: Arc<FuelState>,
    invoke: Option<Function>,
}

fn lock(s: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

fn rt(msg: impl Into<String>) -> Error {
    Error::runtime(msg.into())
}

fn root_cause(e: &Error) -> &Error {
    match e {
        Error::CallbackError { cause, .. } => root_cause(cause),
        _ => e,
    }
}

/// Luau appends a traceback to runtime errors; the first lines (`file:line: message`) are what authors
/// need, so the traceback is dropped from the message.
fn trim_traceback(m: &str) -> String {
    m.split("\nstack traceback:")
        .next()
        .unwrap_or(m)
        .trim()
        .to_owned()
}

// ---- value conversion (the integers-only boundary lives here) ------------------------------------------------

fn int_in_range(i: i64) -> Result<i64, VmError> {
    if i.unsigned_abs() > MAX_INT as u64 {
        return Err(VmError::NonInteger(format!("{i} is out of range")));
    }
    Ok(i)
}

fn number_to_int(n: f64) -> Result<i64, VmError> {
    if !n.is_finite() {
        return Err(VmError::NonInteger(format!("{n}")));
    }
    if n.fract() != 0.0 {
        return Err(VmError::NonInteger(format!("{n}")));
    }
    if n.abs() > MAX_INT as f64 {
        return Err(VmError::NonInteger(format!("{n} is out of range")));
    }
    Ok(n as i64)
}

fn lua_to_val(v: &Value, depth: usize, budget: &mut usize) -> Result<Val, VmError> {
    if depth > MAX_DEPTH {
        return Err(VmError::BadValue(format!(
            "nested more than {MAX_DEPTH} levels deep"
        )));
    }
    match v {
        Value::Nil => Ok(Val::Nil),
        Value::Boolean(b) => Ok(Val::Bool(*b)),
        Value::Integer(i) => Ok(Val::Int(int_in_range(*i)?)),
        Value::Number(n) => Ok(Val::Int(number_to_int(*n)?)),
        Value::String(s) => {
            let text = s
                .to_str()
                .map_err(|_| VmError::BadValue("text that is not valid UTF-8".into()))?;
            if text.len() > MAX_STRING {
                return Err(VmError::BadValue(format!(
                    "text longer than {MAX_STRING} bytes"
                )));
            }
            Ok(Val::Str(text.to_string()))
        }
        Value::Table(t) => {
            let mut arr: Vec<(i64, Val)> = Vec::new();
            let mut map: Vec<(String, Val)> = Vec::new();
            for pair in t.pairs::<Value, Value>() {
                let (k, val) = pair.map_err(|e| VmError::BadValue(e.to_string()))?;
                if *budget == 0 {
                    return Err(VmError::BadValue(format!(
                        "more than {MAX_ITEMS} items in one value"
                    )));
                }
                *budget -= 1;
                let inner = lua_to_val(&val, depth + 1, budget)?;
                match k {
                    Value::Integer(i) => arr.push((int_in_range(i)?, inner)),
                    Value::Number(n) => arr.push((number_to_int(n)?, inner)),
                    Value::String(s) => {
                        let key = s.to_str().map_err(|_| {
                            VmError::BadValue("a key that is not valid UTF-8".into())
                        })?;
                        map.push((key.to_string(), inner));
                    }
                    other => {
                        return Err(VmError::BadValue(format!(
                            "a {} used as a key",
                            other.type_name()
                        )))
                    }
                }
            }
            match (arr.is_empty(), map.is_empty()) {
                (true, true) => Ok(Val::List(Vec::new())),
                (false, true) => {
                    arr.sort_by_key(|(i, _)| *i);
                    for (n, (i, _)) in arr.iter().enumerate() {
                        if *i != n as i64 + 1 {
                            return Err(VmError::BadValue(
                                "a list with holes or non-positive indexes".into(),
                            ));
                        }
                    }
                    Ok(Val::List(arr.into_iter().map(|(_, v)| v).collect()))
                }
                (true, false) => {
                    map.sort_by(|a, b| a.0.cmp(&b.0));
                    Ok(Val::Map(map))
                }
                (false, false) => Err(VmError::BadValue(
                    "a table that mixes list and map entries".into(),
                )),
            }
        }
        other => Err(VmError::BadValue(format!(
            "a {} cannot cross the script boundary",
            other.type_name()
        ))),
    }
}

fn to_val(v: &Value) -> Result<Val, VmError> {
    let mut budget = MAX_ITEMS;
    lua_to_val(v, 0, &mut budget)
}

fn val_to_lua(lua: &Lua, v: &Val) -> mlua::Result<Value> {
    Ok(match v {
        Val::Nil => Value::Nil,
        Val::Bool(b) => Value::Boolean(*b),
        Val::Int(i) => Value::Number(*i as f64),
        Val::Str(s) => Value::String(lua.create_string(s)?),
        Val::List(items) => {
            let t = lua.create_table()?;
            for (i, item) in items.iter().enumerate() {
                t.raw_set(i + 1, val_to_lua(lua, item)?)?;
            }
            Value::Table(t)
        }
        Val::Map(entries) => {
            let t = lua.create_table()?;
            for (k, item) in entries {
                t.raw_set(k.as_str(), val_to_lua(lua, item)?)?;
            }
            Value::Table(t)
        }
    })
}

fn parse_commands(v: &Value) -> Result<Vec<ScriptCommand>, VmError> {
    let val = to_val(v)?;
    let Val::List(list) = val else {
        return Err(VmError::BadValue("the command list is not a list".into()));
    };
    if list.len() > MAX_COMMANDS {
        return Err(VmError::BadValue(format!(
            "more than {MAX_COMMANDS} commands in one call"
        )));
    }
    let mut out = Vec::with_capacity(list.len());
    for c in &list {
        let text = |k: &str| {
            c.get(k)
                .and_then(Val::as_str)
                .map(str::to_owned)
                .ok_or_else(|| VmError::BadValue(format!("a command needs a text `{k}`")))
        };
        match c.get("op").and_then(Val::as_str) {
            Some("set_field") => {
                let value = match c.get("value") {
                    Some(Val::Int(i)) => *i,
                    _ => {
                        return Err(VmError::NonInteger(
                            "set_field needs an integer `value`".into(),
                        ))
                    }
                };
                out.push(ScriptCommand::SetField {
                    entity: text("entity")?,
                    component: text("component")?,
                    field: text("field")?,
                    value,
                });
            }
            other => return Err(VmError::BadValue(format!("unknown command {other:?}"))),
        }
    }
    Ok(out)
}

// ---- integer helpers for eng.math ----------------------------------------------------------------------------------

fn int_arg(v: &Value, what: &str) -> Result<i64, Error> {
    match v {
        Value::Integer(i) => int_in_range(*i).map_err(|e| rt(format!("{what}: {e}"))),
        Value::Number(n) => number_to_int(*n).map_err(|e| rt(format!("{what}: {e}"))),
        other => Err(rt(format!(
            "{what}: expected a number, got {}",
            other.type_name()
        ))),
    }
}

fn int_result(v: i128, what: &str) -> Result<Value, Error> {
    if v.abs() > i128::from(MAX_INT) {
        return Err(rt(format!("{what}: the result is out of range")));
    }
    Ok(Value::Number(v as f64))
}

fn floor_div(a: i128, b: i128) -> i128 {
    let q = a / b;
    if (a % b != 0) && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

fn isqrt(n: i128) -> i128 {
    if n < 2 {
        return n;
    }
    let mut x = (n as f64).sqrt() as i128;
    while x * x > n {
        x -= 1;
    }
    while (x + 1) * (x + 1) <= n {
        x += 1;
    }
    x
}

// ---- the VM ---------------------------------------------------------------------------------------------------------

impl LuauVm {
    pub fn new(cfg: VmConfig) -> Result<LuauVm, VmError> {
        let compile = |e: Error| VmError::Compile(trim_traceback(&e.to_string()));
        // Only the libraries a pack may see are opened at all.
        let libs = StdLib::TABLE
            | StdLib::STRING
            | StdLib::UTF8
            | StdLib::BIT
            | StdLib::MATH
            | StdLib::BUFFER;
        let lua = Lua::new_with(libs, LuaOptions::default()).map_err(compile)?;
        // One fixed, explicit compiler configuration: the same bytecode, and so the same fuel, everywhere.
        // Luau compiles direct calls to builtins into fast paths that never look at the global, and `for k, v in
        // pairs(t)` into a direct `next` loop. Both would bypass the replaced and removed functions, so they are
        // switched off for every name the prelude touches (found by the hostile-pack corpus, spike question 5).
        lua.set_compiler(
            Compiler::new()
                .set_optimization_level(1)
                .set_debug_level(1)
                .set_mutable_globals(MUTABLE_GLOBALS)
                .set_disabled_builtins(DISABLED_BUILTINS),
        );
        let shared = Arc::new(Mutex::new(Shared::default()));
        let fuel = Arc::new(FuelState {
            used: AtomicU64::new(0),
            limit: AtomicU64::new(u64::MAX),
            budget: AtomicU64::new(0),
            exhausted: AtomicBool::new(false),
        });

        // Host functions for the prelude.
        let host = lua.create_table().map_err(compile)?;
        {
            let sh = Arc::clone(&shared);
            host.set(
                "module",
                lua.create_function(move |lua, name: String| {
                    let src = lock(&sh).sources.get(&name).cloned();
                    let src =
                        src.ok_or_else(|| rt(format!("require: no module '{name}' in this pack")))?;
                    lua.load(src)
                        .set_name(name)
                        .set_mode(ChunkMode::Text)
                        .into_function()
                })
                .map_err(compile)?,
            )
            .map_err(compile)?;
            let sh = Arc::clone(&shared);
            host.set(
                "log",
                lua.create_function(move |_, (level, text): (i64, String)| {
                    push_log(&sh, level, &text);
                    Ok(())
                })
                .map_err(compile)?,
            )
            .map_err(compile)?;
        }
        let limits = lua.create_table().map_err(compile)?;
        let prelude: Function = lua
            .load(PRELUDE)
            .set_name("=prelude")
            .set_mode(ChunkMode::Text)
            .into_function()
            .map_err(compile)?;
        let invoke: Function = prelude.call((host, limits)).map_err(compile)?;

        let mut vm = LuauVm {
            lua,
            cfg,
            shared,
            fuel,
            invoke: Some(invoke),
        };
        vm.install_api().map_err(compile)?;
        // Seal the library tables, then give scripts their own global environment.
        vm.lua.sandbox(true).map_err(compile)?;
        // Fuel: counted at every Luau safepoint (function calls and loop back-edges).
        let f = Arc::clone(&vm.fuel);
        vm.lua.set_interrupt(move |_| {
            let n = f.used.fetch_add(1, Ordering::Relaxed) + 1;
            if n > f.limit.load(Ordering::Relaxed) {
                f.exhausted.store(true, Ordering::Relaxed);
                Err(Error::runtime("the script ran out of fuel"))
            } else {
                Ok(VmState::Continue)
            }
        });
        let used = vm.lua.used_memory();
        let cap = vm.cfg.memory_bytes.max(used + 64 * 1024);
        vm.lua.set_memory_limit(cap).map_err(compile)?;
        Ok(vm)
    }

    /// Builds the engine's table and the game's from its API: exactly the functions the pack's capabilities allow,
    /// each under its own root, plus the old names some games keep for the engine's functions (the same function
    /// object, so either name behaves identically). Both tables always exist.
    fn install_api(&mut self) -> mlua::Result<()> {
        let lua = &self.lua;
        let api = self.cfg.rules.api;
        let mut roots = Vec::new();
        for name in api.roots() {
            roots.push((name, lua.create_table()?));
        }
        let caps: Vec<&str> = self.cfg.capabilities.iter().map(String::as_str).collect();
        for f in api.allowed_functions(&caps) {
            let func = self.implementation(f)?;
            for (name, root) in &roots {
                let home = f.root == *name || (api.root == *name && api.alias(f).is_some());
                if !home {
                    continue;
                }
                let target = if f.module.is_empty() {
                    root.clone()
                } else {
                    match root.get::<Value>(f.module)? {
                        Value::Table(t) => t,
                        _ => {
                            let t = lua.create_table()?;
                            root.set(f.module, t.clone())?;
                            t
                        }
                    }
                };
                target.set(f.name, func.clone())?;
            }
        }
        // Freeze both tables and their modules: packs cannot add to or replace the API.
        for (name, root) in roots {
            for pair in root.pairs::<String, Value>() {
                if let (_, Value::Table(t)) = pair? {
                    t.set_readonly(true);
                }
            }
            root.set_readonly(true);
            lua.globals().set(name, root)?;
        }
        Ok(())
    }

    fn implementation(&self, f: &'static ApiFn) -> mlua::Result<Function> {
        let lua = &self.lua;
        let shared = Arc::clone(&self.shared);
        let pack = self.cfg.pack_id.clone();
        let seed = self.cfg.seed;
        let rules = self.cfg.rules.clone();
        let gate = move || -> Result<(), Error> {
            if f.phase == Phase::Load && !lock(&shared).loading {
                return Err(rt(format!(
                    "{} can only be called while the pack loads: the registries are closed",
                    f.path()
                )));
            }
            Ok(())
        };
        let shared = Arc::clone(&self.shared);
        if f.root != ENGINE {
            // A game's own function registers one table of plain data; the game says what may be in it.
            return lua.create_function(move |_, t: Table| {
                gate()?;
                let value = to_val(&Value::Table(t)).map_err(|e| rt(e.to_string()))?;
                let label = (rules.check)(f, &value).map_err(rt)?;
                let mut sh = lock(&shared);
                if sh.reg.game.iter().any(|g| g.label == label) {
                    return Err(rt(format!("{label} is registered twice")));
                }
                sh.reg.game.push(GameSpec {
                    module: f.module,
                    name: f.name,
                    label,
                    value,
                });
                Ok(())
            });
        }
        match (f.module, f.name) {
            ("pack", "id") => lua.create_function(move |_, ()| Ok(pack.clone())),
            ("components", "register") => lua.create_function(move |_, t: Table| {
                gate()?;
                let val = to_val(&Value::Table(t)).map_err(|e| rt(e.to_string()))?;
                let spec = parse::component(&val, &rules).map_err(rt)?;
                let mut sh = lock(&shared);
                if sh.reg.components.iter().any(|c| c.name == spec.name) {
                    return Err(rt(format!("component '{}' is registered twice", spec.name)));
                }
                sh.reg.components.push(spec);
                Ok(())
            }),
            ("systems", "register") => lua.create_function(move |lua, t: Table| {
                gate()?;
                let run: Function = t
                    .get("run")
                    .map_err(|_| rt("a system needs a `run` function"))?;
                // The function cannot cross the boundary as data: take it out of the table first.
                let copy = lua.create_table()?;
                for pair in t.pairs::<String, Value>() {
                    let (k, v) = pair?;
                    if k != "run" {
                        copy.set(k, v)?;
                    }
                }
                let val = to_val(&Value::Table(copy)).map_err(|e| rt(e.to_string()))?;
                let key = lua.create_registry_value(run)?;
                let mut sh = lock(&shared);
                let handler = HandlerId(sh.handlers.len() as u32);
                let spec = parse::system(&val, handler, &rules).map_err(rt)?;
                if sh.reg.systems.iter().any(|s| s.id == spec.id) {
                    return Err(rt(format!("system '{}' is registered twice", spec.id)));
                }
                sh.handlers.push(key);
                sh.reg.systems.push(spec);
                Ok(())
            }),
            ("hooks", "on") => lua.create_function(move |lua, (point, f): (String, Function)| {
                gate()?;
                if rules.api.hook_point(&point).is_none() {
                    let known: Vec<&str> = rules.api.hook_points.iter().map(|h| h.id).collect();
                    return Err(rt(format!(
                        "unknown hook point '{point}'{} (known: {})",
                        ob_api::hint(&point, known.iter().copied()),
                        known.join(", ")
                    )));
                }
                let key = lua.create_registry_value(f)?;
                let mut sh = lock(&shared);
                let handler = HandlerId(sh.handlers.len() as u32);
                sh.handlers.push(key);
                sh.reg.hooks.push(HookSpec { point, handler });
                Ok(())
            }),
            ("events", "on") => lua.create_function(move |lua, (kind, f): (String, Function)| {
                gate()?;
                if !parse::is_event_kind(&kind) {
                    return Err(rt(format!(
                        "'{kind}' is not an event kind (dot-separated lower-case names, such as task.failed)"
                    )));
                }
                let key = lua.create_registry_value(f)?;
                let mut sh = lock(&shared);
                if sh.reg.events.len() >= MAX_EVENT_HANDLERS {
                    return Err(rt(format!(
                        "a pack may register at most {MAX_EVENT_HANDLERS} event handlers"
                    )));
                }
                let handler = HandlerId(sh.handlers.len() as u32);
                sh.handlers.push(key);
                sh.reg.events.push(EventHandlerSpec { kind, handler });
                Ok(())
            }),
            ("field", "int") => {
                lua.create_function(move |lua, (min, max, default): (Value, Value, Value)| {
                    let t = lua.create_table()?;
                    t.set("kind", "int")?;
                    t.set("min", int_arg(&min, "eng.field.int min")?)?;
                    t.set("max", int_arg(&max, "eng.field.int max")?)?;
                    t.set("default", int_arg(&default, "eng.field.int default")?)?;
                    t.set_readonly(true);
                    Ok(t)
                })
            }
            ("", "rand") => lua.create_function(move |_, args: mlua::Variadic<Value>| {
                let mut it = args.into_iter();
                let stream = match it.next() {
                    Some(Value::String(s)) => s.to_str().map(|s| s.to_string()).unwrap_or_default(),
                    _ => return Err(rt("eng.rand needs a stream name as its first argument")),
                };
                if !parse::is_name(&stream, 32) {
                    return Err(rt(format!("'{stream}' is not a valid stream name")));
                }
                let mut ints: Vec<i64> = Vec::new();
                let mut strs: Vec<String> = Vec::new();
                let mut order: Vec<bool> = Vec::new(); // true = int
                for v in it {
                    match v {
                        Value::Integer(i) => {
                            ints.push(int_in_range(i).map_err(|e| rt(e.to_string()))?);
                            order.push(true);
                        }
                        Value::Number(n) => {
                            ints.push(number_to_int(n).map_err(|e| rt(e.to_string()))?);
                            order.push(true);
                        }
                        Value::String(s) => {
                            let s = s.to_str().map_err(|_| rt("keys must be valid UTF-8"))?;
                            if s.len() > 64 {
                                return Err(rt("a string key is longer than 64 bytes"));
                            }
                            strs.push(s.to_string());
                            order.push(false);
                        }
                        other => {
                            return Err(rt(format!(
                                "eng.rand keys must be integers or text, not {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                if order.len() > 6 {
                    return Err(rt("eng.rand takes at most 6 keys"));
                }
                let (mut ii, mut si) = (0, 0);
                let keys: Vec<Key<'_>> = order
                    .iter()
                    .map(|is_int| {
                        if *is_int {
                            ii += 1;
                            Key::Int(ints[ii - 1])
                        } else {
                            si += 1;
                            Key::Str(&strs[si - 1])
                        }
                    })
                    .collect();
                let rng = Rng::new(
                    Seed(seed),
                    Stream::Pack {
                        pack: &pack,
                        name: &stream,
                    },
                    &keys,
                );
                Ok(f64::from(rng.draw(0)))
            }),
            ("math", "idiv") => lua.create_function(|_, (a, b): (Value, Value)| {
                let (a, b) = (int_arg(&a, "eng.math.idiv")?, int_arg(&b, "eng.math.idiv")?);
                if b == 0 {
                    return Err(rt("eng.math.idiv: division by zero"));
                }
                int_result(floor_div(i128::from(a), i128::from(b)), "eng.math.idiv")
            }),
            ("math", "muldiv") => lua.create_function(|_, (a, b, c): (Value, Value, Value)| {
                let a = i128::from(int_arg(&a, "eng.math.muldiv")?);
                let b = i128::from(int_arg(&b, "eng.math.muldiv")?);
                let c = i128::from(int_arg(&c, "eng.math.muldiv")?);
                if c == 0 {
                    return Err(rt("eng.math.muldiv: division by zero"));
                }
                // floor((2ab + c) / 2c), with the divisor made positive: rounds half up.
                let (num, den) = if c > 0 {
                    (2 * a * b + c, 2 * c)
                } else {
                    (-(2 * a * b) - c, -2 * c)
                };
                int_result(floor_div(num, den), "eng.math.muldiv")
            }),
            ("math", "isqrt") => lua.create_function(|_, n: Value| {
                let n = int_arg(&n, "eng.math.isqrt")?;
                if n < 0 {
                    return Err(rt("eng.math.isqrt: the argument must not be negative"));
                }
                int_result(isqrt(i128::from(n)), "eng.math.isqrt")
            }),
            ("math", "lerp_permille") => {
                lua.create_function(|_, (a, b, t): (Value, Value, Value)| {
                    let a = i128::from(int_arg(&a, "eng.math.lerp_permille")?);
                    let b = i128::from(int_arg(&b, "eng.math.lerp_permille")?);
                    let t = i128::from(int_arg(&t, "eng.math.lerp_permille")?);
                    let num = 2 * (b - a) * t + 1000;
                    int_result(a + floor_div(num, 2000), "eng.math.lerp_permille")
                })
            }
            ("log", "info") => {
                let sh = Arc::clone(&self.shared);
                lua.create_function(move |_, text: String| {
                    push_log(&sh, 1, &text);
                    Ok(())
                })
            }
            ("log", "warn") => {
                let sh = Arc::clone(&self.shared);
                lua.create_function(move |_, text: String| {
                    push_log(&sh, 2, &text);
                    Ok(())
                })
            }
            _ => Err(rt(format!(
                "ob-api lists {} but the Luau host has no implementation",
                f.path()
            ))),
        }
    }

    fn compile_source(&self, name: &str, source: &str) -> Result<Function, VmError> {
        if source.as_bytes().first() == Some(&0x1b) {
            return Err(VmError::Compile(format!(
                "{name}: precompiled bytecode is not accepted; packs are loaded from source only"
            )));
        }
        self.lua
            .load(source)
            .set_name(name)
            .set_mode(ChunkMode::Text)
            .into_function()
            .map_err(|e| VmError::Compile(trim_traceback(&e.to_string())))
    }

    fn classify(&self, e: &Error) -> VmError {
        if self.fuel.exhausted.load(Ordering::Relaxed) {
            return VmError::OutOfFuel {
                limit: self.fuel.budget.load(Ordering::Relaxed),
            };
        }
        match root_cause(e) {
            Error::MemoryError(_) => VmError::OutOfMemory,
            Error::SyntaxError { message, .. } => VmError::Compile(trim_traceback(message)),
            Error::RuntimeError(m) if m.contains("not enough memory") => VmError::OutOfMemory,
            Error::RuntimeError(m) => VmError::Runtime(trim_traceback(m)),
            other => VmError::Runtime(trim_traceback(&other.to_string())),
        }
    }

    fn arm_fuel(&self, fuel: Fuel) -> u64 {
        let start = self.fuel.used.load(Ordering::Relaxed);
        self.fuel.exhausted.store(false, Ordering::Relaxed);
        self.fuel.budget.store(fuel.0, Ordering::Relaxed);
        self.fuel
            .limit
            .store(start.saturating_add(fuel.0), Ordering::Relaxed);
        start
    }

    fn disarm_fuel(&self) {
        self.fuel.limit.store(u64::MAX, Ordering::Relaxed);
    }

    /// Lines the pack logged since the last call to this.
    pub fn take_log_lines(&mut self) -> Vec<(LogLevel, String)> {
        std::mem::take(&mut lock(&self.shared).log)
    }
}

fn push_log(shared: &Mutex<Shared>, level: i64, text: &str) {
    let mut sh = lock(shared);
    if sh.log.len() >= MAX_LOG_LINES_PER_CALL {
        return;
    }
    let mut line = text.to_owned();
    if line.len() > MAX_LOG_LINE {
        let mut cut = MAX_LOG_LINE;
        while !line.is_char_boundary(cut) {
            cut -= 1;
        }
        line.truncate(cut);
    }
    sh.log.push((
        if level == 2 {
            LogLevel::Warn
        } else {
            LogLevel::Info
        },
        line,
    ));
}

impl ScriptVm for LuauVm {
    fn load(&mut self, chunk: SourceChunk) -> Result<(), VmError> {
        if chunk.source.len() > MAX_SOURCE_BYTES {
            return Err(VmError::Compile(format!(
                "{}: the file is larger than {MAX_SOURCE_BYTES} bytes",
                chunk.name
            )));
        }
        // Compile now so a syntax error is reported at load, with the file name.
        self.compile_source(&chunk.name, &chunk.source)?;
        let mut sh = lock(&self.shared);
        let module = chunk
            .name
            .strip_suffix(".luau")
            .unwrap_or(&chunk.name)
            .to_owned();
        sh.sources.insert(module, chunk.source.clone());
        sh.sources.insert(chunk.name, chunk.source);
        Ok(())
    }

    fn take_log(&mut self) -> Vec<(LogLevel, String)> {
        self.take_log_lines()
    }

    fn run_load_phase(&mut self, entry: &str, fuel: Fuel) -> Result<Registrations, VmError> {
        let source = lock(&self.shared)
            .sources
            .get(entry)
            .cloned()
            .ok_or_else(|| {
                VmError::Compile(format!("the entry script '{entry}' was not loaded"))
            })?;
        let func = self.compile_source(entry, &source)?;
        lock(&self.shared).loading = true;
        self.arm_fuel(fuel);
        let result = func.call::<()>(());
        self.disarm_fuel();
        lock(&self.shared).loading = false;
        if let Err(e) = result {
            return Err(self.classify(&e));
        }
        // The registries are closed: user globals are frozen too.
        self.lua.globals().set_readonly(true);
        Ok(lock(&self.shared).reg.clone())
    }

    fn call(&mut self, handler: HandlerId, args: &Val, fuel: Fuel) -> Result<CallResult, VmError> {
        let invoke = self
            .invoke
            .clone()
            .ok_or_else(|| VmError::Runtime("the VM has no invoke function".into()))?;
        let func: Function = {
            let sh = lock(&self.shared);
            let key = sh
                .handlers
                .get(handler.0 as usize)
                .ok_or_else(|| VmError::BadValue(format!("no handler {}", handler.0)))?;
            self.lua
                .registry_value(key)
                .map_err(|e| VmError::Runtime(e.to_string()))?
        };
        let args_value = val_to_lua(&self.lua, args).map_err(|e| self.classify(&e))?;
        lock(&self.shared).log.clear();
        let start = self.arm_fuel(fuel);
        let outcome = invoke.call::<(Value, Value)>((func, args_value));
        let used = self.fuel.used.load(Ordering::Relaxed) - start;
        let exhausted = self.fuel.exhausted.load(Ordering::Relaxed);
        self.disarm_fuel();
        let (ret, commands) = match outcome {
            Ok(pair) => pair,
            Err(e) => return Err(self.classify(&e)),
        };
        if exhausted {
            // The script caught the out-of-fuel error and carried on; the call still fails.
            return Err(VmError::OutOfFuel { limit: fuel.0 });
        }
        let value = to_val(&ret)?;
        let commands = parse_commands(&commands)?;
        let log = std::mem::take(&mut lock(&self.shared).log);
        Ok(CallResult {
            value,
            commands,
            fuel: used,
            log,
        })
    }

    fn call_batch(
        &mut self,
        handler: HandlerId,
        args: &[Val],
        fuel: Fuel,
    ) -> Vec<Result<CallResult, VmError>> {
        args.iter().map(|a| self.call(handler, a, fuel)).collect()
    }

    fn fuel_used(&self) -> u64 {
        self.fuel.used.load(Ordering::Relaxed)
    }

    fn memory_used(&self) -> usize {
        self.lua.used_memory()
    }

    fn set_memory_limit(&mut self, bytes: usize) {
        let floor = self.lua.used_memory() + 64 * 1024;
        let _ = self.lua.set_memory_limit(bytes.max(floor));
    }
}

/// Test support: real Luau bytecode must be refused when it is offered as source text.
#[cfg(test)]
pub(crate) fn bytecode_is_rejected_as_source() -> bool {
    let Ok(bytes) = Compiler::new().compile("return 1") else {
        return false;
    };
    let Ok(lua) = Lua::new_with(StdLib::NONE, LuaOptions::default()) else {
        return false;
    };
    lua.load(bytes)
        .set_mode(ChunkMode::Text)
        .into_function()
        .is_err()
}
