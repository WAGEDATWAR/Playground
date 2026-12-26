//! Strict reading of what a pack registers: every unknown field, wrong type and unknown name is refused with a
//! message that says what was expected and, where one is close, what was probably meant.
//!
//! The engine reads its own registrations with this, and a game its own (`ScriptBinding::check`), so a pack author
//! gets the same kind of message from both.

use crate::vm::{ComponentSpec, FieldSpec, HandlerId, SystemSpec, Val, VmRules};

/// Whether `s` is a name as packs write them: lower-case letters, digits and underscores, starting with a letter.
pub fn is_name(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `a, b or c`.
fn either(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} or {last}", first.join(", ")),
    }
}

/// The entries of a map value, refusing anything outside `known` (with a hint for the closest name).
pub fn entries<'a>(
    v: &'a Val,
    what: &str,
    known: &[&str],
) -> Result<Vec<(&'a str, &'a Val)>, String> {
    let items: Vec<(&str, &Val)> = match v {
        Val::Map(m) => m.iter().map(|(k, v)| (k.as_str(), v)).collect(),
        Val::List(l) if l.is_empty() => Vec::new(),
        _ => return Err(format!("{what} must be a table")),
    };
    for (k, _) in &items {
        if !known.contains(k) {
            return Err(format!(
                "{what} has no field '{k}'{} (known: {})",
                ob_api::hint(k, known.iter().copied()),
                known.join(", ")
            ));
        }
    }
    Ok(items)
}

/// The value of an entry, if it is there.
pub fn field<'a>(items: &[(&'a str, &'a Val)], name: &str) -> Option<&'a Val> {
    items.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// The items of a list of text (a missing one counts as empty).
pub fn string_list(v: Option<&Val>, what: &str) -> Result<Vec<String>, String> {
    match v {
        None | Some(Val::Nil) => Ok(Vec::new()),
        Some(Val::List(l)) => l
            .iter()
            .map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{what} must be a list of text"))
            })
            .collect(),
        Some(_) => Err(format!("{what} must be a list of text")),
    }
}

pub(crate) fn component(v: &Val, rules: &VmRules) -> Result<ComponentSpec, String> {
    let items = entries(
        v,
        "a component",
        &["name", "applies_to", "fields", "version"],
    )?;
    let name = field(&items, "name")
        .and_then(Val::as_str)
        .ok_or_else(|| "a component needs a text `name`".to_owned())?;
    if !is_name(name, 32) {
        return Err(format!(
            "component name '{name}' must be lower-case letters, digits and underscores, starting with a letter (at most 32)"
        ));
    }
    let applies_to = string_list(field(&items, "applies_to"), "`applies_to`")?;
    if applies_to.is_empty() {
        return Err(format!(
            "`applies_to` must name at least one kind ({})",
            rules.kinds.join(", ")
        ));
    }
    for k in &applies_to {
        if !rules.kinds.contains(&k.as_str()) {
            return Err(format!(
                "unknown kind '{k}' in `applies_to`{} (known: {})",
                ob_api::hint(k, rules.kinds.iter().copied()),
                rules.kinds.join(", ")
            ));
        }
    }
    let fields_v =
        field(&items, "fields").ok_or_else(|| "a component needs `fields`".to_owned())?;
    let mut fields = Vec::new();
    match fields_v {
        Val::Map(m) => {
            for (fname, spec) in m {
                if !is_name(fname, 32) {
                    return Err(format!("field name '{fname}' is not a valid name"));
                }
                let f = entries(
                    spec,
                    &format!("field '{fname}'"),
                    &["kind", "min", "max", "default"],
                )?;
                if field(&f, "kind").and_then(Val::as_str) != Some("int") {
                    return Err(format!(
                        "field '{fname}' must be made with eng.field.int(min, max, default)"
                    ));
                }
                let get = |n: &str| {
                    field(&f, n)
                        .and_then(Val::as_int)
                        .ok_or_else(|| format!("field '{fname}' needs an integer `{n}`"))
                };
                let (min, max, default) = (get("min")?, get("max")?, get("default")?);
                if min > max || default < min || default > max {
                    return Err(format!(
                        "field '{fname}' needs min <= default <= max (got {min}, {default}, {max})"
                    ));
                }
                fields.push(FieldSpec {
                    name: fname.clone(),
                    min,
                    max,
                    default,
                });
            }
        }
        Val::List(l) if l.is_empty() => {}
        _ => return Err("`fields` must be a table of field specs".to_owned()),
    }
    if fields.is_empty() || fields.len() > 32 {
        return Err("a component needs between 1 and 32 fields".to_owned());
    }
    let version = match field(&items, "version") {
        None | Some(Val::Nil) => 1,
        Some(Val::Int(i)) if (1..=1_000_000).contains(i) => *i as u32,
        Some(_) => return Err("`version` must be a positive integer".to_owned()),
    };
    Ok(ComponentSpec {
        name: name.to_owned(),
        applies_to,
        fields,
        version,
    })
}

pub(crate) fn system(v: &Val, handler: HandlerId, rules: &VmRules) -> Result<SystemSpec, String> {
    let items = entries(
        v,
        "a system",
        &["id", "cadence", "after", "query", "writes", "reads", "run"],
    )?;
    let id = field(&items, "id")
        .and_then(Val::as_str)
        .ok_or_else(|| "a system needs a text `id`".to_owned())?;
    if !is_name(id, 48) {
        return Err(format!(
            "system id '{id}' must be lower-case letters, digits and underscores, starting with a letter"
        ));
    }
    let cadences: Vec<&str> = rules.cadences.iter().map(|(name, _)| *name).collect();
    let cadence_text = field(&items, "cadence")
        .and_then(Val::as_str)
        .ok_or_else(|| format!("a system needs a `cadence` ({})", either(&cadences)))?;
    let cadence = rules.cadence(cadence_text).ok_or_else(|| {
        format!(
            "unknown cadence '{cadence_text}'{} (known: {})",
            ob_api::hint(cadence_text, cadences.iter().copied()),
            cadences.join(", ")
        )
    })?;
    let after = match field(&items, "after") {
        None | Some(Val::Nil) => None,
        Some(Val::Str(a)) => {
            if !rules.anchors.contains(&a.as_str()) {
                return Err(format!(
                    "unknown system '{a}' in `after`{} (known: {})",
                    ob_api::hint(a, rules.anchors.iter().copied()),
                    rules.anchors.join(", ")
                ));
            }
            Some(a.clone())
        }
        Some(_) => return Err("`after` must be text".to_owned()),
    };
    let query = field(&items, "query").ok_or_else(|| "a system needs a `query`".to_owned())?;
    let q = entries(query, "`query`", &["kind", "with"])?;
    let kind = field(&q, "kind")
        .and_then(Val::as_str)
        .ok_or_else(|| "`query` needs a text `kind`".to_owned())?;
    if !rules.kinds.contains(&kind) {
        return Err(format!(
            "unknown kind '{kind}' in `query`{} (known: {})",
            ob_api::hint(kind, rules.kinds.iter().copied()),
            rules.kinds.join(", ")
        ));
    }
    let with = string_list(field(&q, "with"), "`with`")?;
    let writes = string_list(field(&items, "writes"), "`writes`")?;
    Ok(SystemSpec {
        id: id.to_owned(),
        cadence,
        after,
        kind: kind.to_owned(),
        with,
        writes,
        handler,
    })
}

/// The items of a list value (an empty table counts as an empty list).
pub fn list_of<'a>(v: Option<&'a Val>, what: &str) -> Result<&'a [Val], String> {
    match v {
        None | Some(Val::Nil) => Ok(&[]),
        Some(Val::List(l)) => Ok(l),
        Some(Val::Map(m)) if m.is_empty() => Ok(&[]),
        Some(_) => Err(format!("{what} must be a list")),
    }
}

pub fn text_field(items: &[(&str, &Val)], name: &str, what: &str) -> Result<String, String> {
    field(items, name)
        .and_then(Val::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{what} needs a text `{name}`"))
}

pub fn int_field(items: &[(&str, &Val)], name: &str, what: &str) -> Result<i64, String> {
    field(items, name)
        .and_then(Val::as_int)
        .ok_or_else(|| format!("{what} needs an integer `{name}`"))
}

pub fn bool_field(
    items: &[(&str, &Val)],
    name: &str,
    default: bool,
    what: &str,
) -> Result<bool, String> {
    match field(items, name) {
        None | Some(Val::Nil) => Ok(default),
        Some(Val::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{what}: `{name}` must be true or false")),
    }
}

/// The `kind` of an entry, one of `known`.
pub fn kind_of_entry<'a>(
    items: &[(&'a str, &'a Val)],
    known: &[&str],
    what: &str,
) -> Result<&'a str, String> {
    let kind = field(items, "kind")
        .and_then(Val::as_str)
        .ok_or_else(|| format!("{what} needs a text `kind` (known: {})", known.join(", ")))?;
    if !known.contains(&kind) {
        return Err(format!(
            "unknown {what} kind '{kind}'{} (known: {})",
            ob_api::hint(kind, known.iter().copied()),
            known.join(", ")
        ));
    }
    Ok(kind)
}

/// An event kind as packs write it: dot-separated lower-case names (`task.failed`).
pub(crate) fn is_event_kind(s: &str) -> bool {
    s.len() <= 64 && !s.is_empty() && s.split('.').all(|part| is_name(part, 64))
}
