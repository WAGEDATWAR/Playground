//! Reason codes (Blueprint §8.8, suggestion S-010).
//!
//! A decision that a person may ask about stores a [`ReasonCode`]: a stable code, **who made the decision** (the
//! game or a pack), and a small bag of integer/text/id parameters. A game's [`Sentences`] turn them into plain
//! sentences.

use crate::canon::{Canon, ToCanon};
use crate::read::{ReadError, Reader};
use std::collections::{BTreeMap, BTreeSet};

/// Who produced a decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Builtin,
    Pack(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReasonCode {
    pub code: String,
    pub source: Source,
    pub params: BTreeMap<String, Canon>,
}

fn text_of(v: &Canon) -> String {
    match v {
        Canon::Str(s) => s.clone(),
        Canon::Int(i) => i.to_string(),
        Canon::Bool(b) => b.to_string(),
        Canon::Null => "none".to_owned(),
        other => other.to_canonical_string(),
    }
}

impl ReasonCode {
    /// A decision of the game itself.
    pub fn builtin<'a>(
        code: &str,
        params: impl IntoIterator<Item = (&'a str, Canon)>,
    ) -> ReasonCode {
        ReasonCode {
            code: code.to_owned(),
            source: Source::Builtin,
            params: params.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    /// A decision made by a content pack's script.
    pub fn from_pack<'a>(
        pack: &str,
        code: &str,
        params: impl IntoIterator<Item = (&'a str, Canon)>,
    ) -> ReasonCode {
        ReasonCode {
            code: code.to_owned(),
            source: Source::Pack(pack.to_owned()),
            params: params.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    /// A reason with no parameters.
    pub fn simple(code: &str) -> ReasonCode {
        ReasonCode::builtin(code, [])
    }

    pub fn param(&self, name: &str) -> Option<&Canon> {
        self.params.get(name)
    }
}

/// The sentences of a game's own reason codes, in its built-in language. `{name}` in a sentence is replaced by
/// the parameter of that name.
#[derive(Copy, Clone, Debug)]
pub struct Sentences {
    /// `(code, sentence)`.
    pub table: &'static [(&'static str, &'static str)],
    /// Parameters a reason may leave out; their place in the sentence is then left empty.
    pub optional: &'static [&'static str],
}

impl Sentences {
    /// The built-in sentence of `code`.
    pub fn get(&self, code: &str) -> Option<&'static str> {
        self.table.iter().find(|(c, _)| *c == code).map(|(_, t)| *t)
    }

    /// Every code that has a sentence, in table order.
    pub fn codes(&self) -> impl Iterator<Item = &'static str> {
        self.table.iter().map(|(c, _)| *c)
    }

    /// The first code that is listed twice, if any. A game checks its table with this in a test.
    pub fn duplicate(&self) -> Option<&'static str> {
        let mut seen = BTreeSet::new();
        self.codes().find(|c| !seen.insert(*c))
    }

    /// A plain sentence for `reason`, with the pack named when a pack made the decision.
    pub fn explain(&self, reason: &ReasonCode) -> String {
        self.explain_with(reason, &|_| None)
    }

    /// Like [`Sentences::explain`], but a sentence that `translated(code)` supplies comes before the built-in
    /// one: normally a lookup in the active string table (S-026).
    pub fn explain_with(
        &self,
        reason: &ReasonCode,
        translated: &dyn Fn(&str) -> Option<String>,
    ) -> String {
        // A pack's code is never explained with the game's sentence, even if it has the same name.
        let template = match &reason.source {
            Source::Builtin => {
                translated(&reason.code).or_else(|| self.get(&reason.code).map(str::to_owned))
            }
            Source::Pack(_) => None,
        };
        let body = match template {
            Some(mut out) => {
                for (name, value) in &reason.params {
                    out = out.replace(&format!("{{{name}}}"), &text_of(value));
                }
                for name in self.optional {
                    out = out.replace(&format!("{{{name}}}"), "");
                }
                out
            }
            None => {
                let params = reason
                    .params
                    .iter()
                    .map(|(k, v)| format!("{k}={}", text_of(v)))
                    .collect::<Vec<_>>()
                    .join(", ");
                if params.is_empty() {
                    reason.code.clone()
                } else {
                    format!("{} ({params})", reason.code)
                }
            }
        };
        match &reason.source {
            Source::Builtin => body,
            Source::Pack(p) => format!("[{p}] {body}"),
        }
    }
}

impl ToCanon for ReasonCode {
    fn to_canon(&self) -> Canon {
        Canon::map([
            ("code", Canon::str(self.code.clone())),
            (
                "source",
                match &self.source {
                    Source::Builtin => Canon::str("builtin"),
                    Source::Pack(p) => Canon::str(format!("pack:{p}")),
                },
            ),
            ("params", Canon::Map(self.params.clone())),
        ])
    }
}

impl ReasonCode {
    /// Decodes the canonical form written by [`ToCanon`].
    pub fn from_reader(r: Reader<'_>) -> Result<ReasonCode, ReadError> {
        r.only(&["code", "source", "params"])?;
        let code = r.child("code")?.reader().str()?.to_owned();
        let source_child = r.child("source")?;
        let text = source_child.reader().str()?;
        let source = if text == "builtin" {
            Source::Builtin
        } else if let Some(pack) = text.strip_prefix("pack:") {
            Source::Pack(pack.to_owned())
        } else {
            return Err(source_child
                .reader()
                .err("expected 'builtin' or 'pack:<id>'"));
        };
        let params_child = r.child("params")?;
        let params = match params_child.reader().value() {
            Canon::Map(m) => m.clone(),
            _ => return Err(params_child.reader().err("expected an object")),
        };
        Ok(ReasonCode {
            code,
            source,
            params,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POND: Sentences = Sentences {
        table: &[
            ("fed", "The fish ate {grams} grams{late}."),
            ("slept", "It slept."),
        ],
        optional: &["late"],
    };

    #[test]
    fn a_reason_becomes_the_games_sentence() {
        let fed = ReasonCode::builtin("fed", [("grams", Canon::Int(5))]);
        assert_eq!(POND.explain(&fed), "The fish ate 5 grams.");
        let late = ReasonCode::builtin(
            "fed",
            [("grams", Canon::Int(5)), ("late", Canon::str(", at last"))],
        );
        assert_eq!(POND.explain(&late), "The fish ate 5 grams, at last.");
        // A parameter that is missing but not optional shows, so the mistake is noticed.
        let bare = ReasonCode::simple("fed");
        assert_eq!(POND.explain(&bare), "The fish ate {grams} grams.");
        let french = |code: &str| (code == "fed").then(|| "{grams} grammes".to_owned());
        assert_eq!(POND.explain_with(&fed, &french), "5 grammes");
        let slept = ReasonCode::simple("slept");
        assert_eq!(POND.explain_with(&slept, &french), "It slept.");
    }

    #[test]
    fn unknown_codes_and_packs_are_shown_as_they_are() {
        let odd = ReasonCode::builtin("odd", [("n", Canon::Int(1)), ("why", Canon::Null)]);
        assert_eq!(POND.explain(&odd), "odd (n=1, why=none)");
        let spoof = ReasonCode::from_pack("koi", "slept", []);
        assert_eq!(POND.explain(&spoof), "[koi] slept");
        let say = |_: &str| Some("anything".to_owned());
        assert_eq!(POND.explain_with(&spoof, &say), "[koi] slept");
    }

    #[test]
    fn a_code_listed_twice_is_found() {
        assert_eq!(POND.duplicate(), None);
        assert_eq!(POND.codes().collect::<Vec<_>>(), ["fed", "slept"]);
        let twice = Sentences {
            table: &[("a", "1"), ("b", "2"), ("a", "3")],
            optional: &[],
        };
        assert_eq!(twice.duplicate(), Some("a"));
    }
}
