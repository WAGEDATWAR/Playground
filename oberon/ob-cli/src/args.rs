//! A tiny flag parser shared by the commands.
//!
//! Flags are `--name value` (may repeat), `--switch` (no value), or `--name [value]` (optional value, taken
//! only if the next token is not itself a flag). Anything else is a positional argument.

use std::collections::BTreeMap;

pub struct Spec<'a> {
    /// Flags that require a value.
    pub values: &'a [&'a str],
    /// Flags with no value.
    pub switches: &'a [&'a str],
    /// Flags whose value is optional.
    pub optional: &'a [&'a str],
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub positional: Vec<String>,
    flags: BTreeMap<String, Vec<Option<String>>>,
}

impl Parsed {
    /// The last value given for `name`.
    pub fn one(&self, name: &str) -> Option<&str> {
        self.flags
            .get(name)
            .and_then(|v| v.last())
            .and_then(|v| v.as_deref())
    }

    /// Every value given for `name`, in order.
    pub fn all(&self, name: &str) -> Vec<&str> {
        self.flags
            .get(name)
            .map(|v| v.iter().filter_map(|x| x.as_deref()).collect())
            .unwrap_or_default()
    }

    /// Whether the flag appeared at all (with or without a value).
    pub fn has(&self, name: &str) -> bool {
        self.flags.contains_key(name)
    }

    /// Parses `name`'s value as `T`.
    pub fn parse<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, String>
    where
        T::Err: std::fmt::Display,
    {
        self.one(name)
            .map(|v| v.parse::<T>().map_err(|e| format!("--{name} '{v}': {e}")))
            .transpose()
    }
}

pub fn parse(args: &[String], spec: &Spec<'_>) -> Result<Parsed, String> {
    let mut out = Parsed::default();
    let mut i = 0;
    while i < args.len() {
        let Some(arg) = args.get(i) else { break };
        if let Some(name) = arg.strip_prefix("--") {
            if spec.switches.contains(&name) {
                out.flags.entry(name.to_owned()).or_default().push(None);
            } else if spec.values.contains(&name) {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| format!("--{name} needs a value"))?;
                out.flags
                    .entry(name.to_owned())
                    .or_default()
                    .push(Some(v.clone()));
            } else if spec.optional.contains(&name) {
                let next = args.get(i + 1).filter(|n| !n.starts_with("--"));
                if let Some(v) = next {
                    out.flags
                        .entry(name.to_owned())
                        .or_default()
                        .push(Some(v.clone()));
                    i += 1;
                } else {
                    out.flags.entry(name.to_owned()).or_default().push(None);
                }
            } else {
                return Err(format!("unknown option '--{name}'"));
            }
        } else {
            out.positional.push(arg.clone());
        }
        i += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| (*x).to_owned()).collect()
    }

    const SPEC: Spec<'static> = Spec {
        values: &["seed", "nudge"],
        switches: &["pretty"],
        optional: &["events"],
    };

    #[test]
    fn values_switches_and_positionals() {
        let p = parse(
            &v(&[
                "a.json", "--seed", "x", "--pretty", "--nudge", "1:2", "--nudge", "3:4", "b.json",
            ]),
            &SPEC,
        )
        .unwrap();
        assert_eq!(p.positional, ["a.json", "b.json"]);
        assert_eq!(p.one("seed"), Some("x"));
        assert_eq!(p.all("nudge"), ["1:2", "3:4"]);
        assert!(p.has("pretty") && !p.has("events"));
    }

    #[test]
    fn optional_values_are_taken_only_when_present() {
        let with = parse(&v(&["--events", "move.", "--pretty"]), &SPEC).unwrap();
        assert_eq!(with.one("events"), Some("move."));
        let without = parse(&v(&["--events", "--pretty"]), &SPEC).unwrap();
        assert!(without.has("events") && without.one("events").is_none());
        let at_end = parse(&v(&["--events"]), &SPEC).unwrap();
        assert!(at_end.has("events"));
    }

    #[test]
    fn errors_are_specific() {
        assert!(parse(&v(&["--nope"]), &SPEC)
            .unwrap_err()
            .contains("unknown option '--nope'"));
        assert!(parse(&v(&["--seed"]), &SPEC)
            .unwrap_err()
            .contains("needs a value"));
    }

    #[test]
    fn typed_parsing() {
        let p = parse(&v(&["--seed", "12"]), &SPEC).unwrap();
        assert_eq!(p.parse::<u32>("seed").unwrap(), Some(12));
        assert!(p.parse::<u32>("nudge").unwrap().is_none());
        let bad = parse(&v(&["--seed", "x"]), &SPEC).unwrap();
        assert!(bad.parse::<u32>("seed").is_err());
    }
}
