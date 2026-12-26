//! Entity identifiers (Blueprint §4.1).
//!
//! An [`EntityId`] is a `(kind, counter)` pair. Counters are per world and per kind, are only
//! incremented by the core ([`IdCounters::allocate`]) and are **never reused**. The textual form is
//! `<prefix>_<counter in lowercase base36>`, for example `pawn_1a` or `obj_3f2`.
//!
//! Ordering is by `(kind, counter)`, which is the order every table iterates in. It is *not*
//! the lexicographic order of the textual form.

use crate::canon::{Canon, ToCanon};
use crate::read::{ReadError, Reader};
use std::collections::BTreeMap;
use std::fmt;

/// The longest kind prefix, in bytes.
pub const MAX_PREFIX: usize = 6;

/// Kind numbers at or above this are reserved for the kernel and refused in a game's [`KindSet`].
pub const KERNEL_KIND_BASE: u16 = 0xFF00;

/// What sort of thing an [`EntityId`] names (Oberon seam S1, step X2, decision D-094).
///
/// A kind is a number and a short text prefix, both chosen by the game and declared once in a
/// [`KindSet`]. The number is part of the ordering (and so of every table's iteration order), the
/// prefix is the id's display form. The prefix travels inside the value, so formatting an id needs no
/// registry; only parsing does (see [`EntityId::parse`]). Numbers are never renumbered once a game has
/// shipped a world.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct KindId {
    id: u16,
    prefix: [u8; MAX_PREFIX],
}

impl KindId {
    /// Declares a kind. `prefix` is 1 to [`MAX_PREFIX`] bytes of `a-z` and `id` is not zero. A bad
    /// declaration is a compile-time error when used in a `const`, and a panic at the declaration
    /// otherwise (a programming error, never data-derived).
    #[allow(clippy::indexing_slicing)] // each index is bounded by the loop condition below
    pub const fn new(id: u16, prefix: &str) -> KindId {
        let bytes = prefix.as_bytes();
        assert!(id != 0, "kind number 0 is not allowed");
        assert!(
            !bytes.is_empty() && bytes.len() <= MAX_PREFIX,
            "kind prefix must be 1 to 6 bytes"
        );
        let mut out = [0u8; MAX_PREFIX];
        let mut i = 0;
        while i < bytes.len() {
            assert!(bytes[i].is_ascii_lowercase(), "kind prefix must be a-z");
            out[i] = bytes[i];
            i += 1;
        }
        KindId { id, prefix: out }
    }

    /// The kind number (the ordering key).
    pub const fn number(self) -> u16 {
        self.id
    }

    /// The textual prefix used in the id's display form.
    pub fn prefix(&self) -> &str {
        let len = self
            .prefix
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(MAX_PREFIX);
        self.prefix
            .get(..len)
            .and_then(|b| std::str::from_utf8(b).ok())
            .unwrap_or("")
    }
}

impl PartialOrd for KindId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for KindId {
    /// By kind number; the prefix only breaks ties between values from different sets.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.id, self.prefix).cmp(&(other.id, other.prefix))
    }
}

/// Why a set of kinds was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KindSetError {
    DuplicateNumber(u16),
    DuplicatePrefix(String),
    Reserved(u16),
}

impl fmt::Display for KindSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KindSetError::DuplicateNumber(n) => write!(f, "kind number {n} is declared twice"),
            KindSetError::DuplicatePrefix(p) => write!(f, "kind prefix '{p}' is declared twice"),
            KindSetError::Reserved(n) => write!(
                f,
                "kind number {n} is in the kernel's reserved range (from {KERNEL_KIND_BASE})"
            ),
        }
    }
}

impl std::error::Error for KindSetError {}

/// The kinds a game declares: unique numbers, unique prefixes, none in the kernel's reserved range.
/// Used to parse ids and counters from text. Iterates in ascending kind number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindSet {
    kinds: Vec<KindId>,
}

impl KindSet {
    pub fn new(kinds: impl IntoIterator<Item = KindId>) -> Result<KindSet, KindSetError> {
        let mut v: Vec<KindId> = kinds.into_iter().collect();
        v.sort();
        for pair in v.windows(2) {
            if let [a, b] = pair {
                if a.id == b.id {
                    return Err(KindSetError::DuplicateNumber(a.id));
                }
            }
        }
        let mut prefixes = std::collections::BTreeSet::new();
        for k in &v {
            if k.id >= KERNEL_KIND_BASE {
                return Err(KindSetError::Reserved(k.id));
            }
            if !prefixes.insert(k.prefix().to_owned()) {
                return Err(KindSetError::DuplicatePrefix(k.prefix().to_owned()));
            }
        }
        Ok(KindSet { kinds: v })
    }

    /// Every kind, in ascending kind number.
    pub fn iter(&self) -> impl Iterator<Item = KindId> + '_ {
        self.kinds.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.kinds.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    pub fn contains(&self, kind: KindId) -> bool {
        self.kinds.binary_search(&kind).is_ok()
    }

    /// The kind with this display prefix.
    pub fn from_prefix(&self, prefix: &str) -> Option<KindId> {
        self.kinds.iter().copied().find(|k| k.prefix() == prefix)
    }
}

/// A stable identifier for a world entity.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    kind: KindId,
    n: u32,
}

impl EntityId {
    /// Builds an id directly. Production code allocates through [`IdCounters`]; this exists for
    /// tests, fixtures and import remapping.
    pub const fn new(kind: KindId, n: u32) -> EntityId {
        EntityId { kind, n }
    }

    pub const fn kind(self) -> KindId {
        self.kind
    }

    /// The per-kind counter value.
    pub const fn counter(self) -> u32 {
        self.n
    }
}

const BASE36: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

fn write_base36(mut n: u32, out: &mut String) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut digits = [0u8; 7]; // u32::MAX is 7 digits in base 36
    let mut len = 0usize;
    while n > 0 {
        let d = (n % 36) as usize;
        if let (Some(slot), Some(&c)) = (digits.get_mut(len), BASE36.get(d)) {
            *slot = c;
        }
        len += 1;
        n /= 36;
    }
    for &c in digits.iter().take(len).rev() {
        out.push(char::from(c));
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = String::with_capacity(12);
        s.push_str(self.kind.prefix());
        s.push('_');
        write_base36(self.n, &mut s);
        f.write_str(&s)
    }
}

/// Why an id string could not be parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseIdError {
    /// No `_` separator.
    Malformed,
    /// The prefix is not in the [`KindSet`].
    UnknownKind(String),
    /// The counter is empty, not lowercase base36, too large, or has leading zeros.
    BadCounter(String),
}

impl fmt::Display for ParseIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseIdError::Malformed => f.write_str("expected <kind>_<counter>"),
            ParseIdError::UnknownKind(k) => write!(f, "unknown entity kind '{k}'"),
            ParseIdError::BadCounter(c) => write!(f, "bad entity counter '{c}'"),
        }
    }
}

impl std::error::Error for ParseIdError {}

impl EntityId {
    /// Parses only the canonical form: re-formatting the parsed id must reproduce the input, so
    /// `pawn_01`, `pawn_1A` and `pawn_+1` are all rejected. The prefix must be in `kinds`.
    pub fn parse(kinds: &KindSet, s: &str) -> Result<EntityId, ParseIdError> {
        let (prefix, counter) = s.split_once('_').ok_or(ParseIdError::Malformed)?;
        let kind = kinds
            .from_prefix(prefix)
            .ok_or_else(|| ParseIdError::UnknownKind(prefix.to_owned()))?;
        let bad = || ParseIdError::BadCounter(counter.to_owned());
        if counter.is_empty()
            || !counter
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
        {
            return Err(bad());
        }
        let n = u32::from_str_radix(counter, 36).map_err(|_| bad())?;
        let id = EntityId { kind, n };
        if id.to_string() == s {
            Ok(id)
        } else {
            Err(bad())
        }
    }
}

/// Returned when a kind has handed out every counter value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdsExhausted(pub KindId);

impl fmt::Display for IdsExhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ids exhausted for kind '{}'", self.0.prefix())
    }
}

impl std::error::Error for IdsExhausted {}

/// Per-world, per-kind id counters (`WorldState.id_counters`). Counters start at 1 and only grow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdCounters {
    next: BTreeMap<KindId, u32>,
}

impl IdCounters {
    pub fn new() -> IdCounters {
        IdCounters::default()
    }

    /// Hands out the next id of `kind`. The id is never handed out again.
    pub fn allocate(&mut self, kind: KindId) -> Result<EntityId, IdsExhausted> {
        let n = self.next.get(&kind).copied().unwrap_or(1);
        let following = n.checked_add(1).ok_or(IdsExhausted(kind))?;
        self.next.insert(kind, following);
        Ok(EntityId { kind, n })
    }

    /// The counter value the next allocation of `kind` would use.
    pub fn peek(&self, kind: KindId) -> u32 {
        self.next.get(&kind).copied().unwrap_or(1)
    }

    /// Counters in ascending kind order, for canonical serialization.
    pub fn iter(&self) -> impl Iterator<Item = (KindId, u32)> + '_ {
        self.next.iter().map(|(k, n)| (*k, *n))
    }
}

impl ToCanon for EntityId {
    fn to_canon(&self) -> Canon {
        Canon::Str(self.to_string())
    }
}

impl ToCanon for IdCounters {
    fn to_canon(&self) -> Canon {
        Canon::Map(
            self.iter()
                .map(|(kind, n)| (kind.prefix().to_owned(), n.to_canon()))
                .collect(),
        )
    }
}

impl IdCounters {
    /// Decodes the canonical form: `{ "<kind prefix>": <next counter>, ... }`.
    pub fn from_reader(kinds: &KindSet, r: Reader<'_>) -> Result<IdCounters, ReadError> {
        let mut c = IdCounters::new();
        for (prefix, child) in r.entries()? {
            let kind = kinds
                .from_prefix(&prefix)
                .ok_or_else(|| child.reader().err(format!("unknown id kind '{prefix}'")))?;
            let next = child.reader().u32()?;
            if next == 0 {
                return Err(child.reader().err("an id counter starts at 1"));
            }
            c.next.insert(kind, next);
        }
        Ok(c)
    }
}

#[cfg(test)]
/// Kinds shaped like Playground's, so the id text formats keep their published examples.
#[allow(non_upper_case_globals)]
pub(crate) mod test_kinds {
    use super::KindId;
    pub const Map: KindId = KindId::new(1, "map");
    pub const Pawn: KindId = KindId::new(2, "pawn");
    pub const Household: KindId = KindId::new(3, "hh");
    pub const Object: KindId = KindId::new(4, "obj");
    pub const Plot: KindId = KindId::new(5, "plot");
    pub const Building: KindId = KindId::new(6, "bld");
    pub const Commitment: KindId = KindId::new(7, "cmt");
    pub const Reservation: KindId = KindId::new(8, "res");
    pub const Conversation: KindId = KindId::new(9, "conv");
    pub const Memory: KindId = KindId::new(10, "mem");
    pub const ALL: [KindId; 10] = [
        Map,
        Pawn,
        Household,
        Object,
        Plot,
        Building,
        Commitment,
        Reservation,
        Conversation,
        Memory,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    use super::test_kinds as Kind;

    fn set() -> KindSet {
        KindSet::new(Kind::ALL).unwrap()
    }

    fn parse(s: &str) -> Result<EntityId, ParseIdError> {
        EntityId::parse(&set(), s)
    }

    #[test]
    fn kind_sets_refuse_duplicates_and_reserved_numbers() {
        let a = KindId::new(1, "aa");
        assert_eq!(
            KindSet::new([a, KindId::new(1, "bb")]),
            Err(KindSetError::DuplicateNumber(1))
        );
        assert_eq!(
            KindSet::new([a, KindId::new(2, "aa")]),
            Err(KindSetError::DuplicatePrefix("aa".into()))
        );
        assert_eq!(
            KindSet::new([KindId::new(KERNEL_KIND_BASE, "k")]),
            Err(KindSetError::Reserved(KERNEL_KIND_BASE))
        );
        assert_eq!(KindSet::new([]).unwrap().len(), 0);
    }

    #[test]
    fn a_second_game_declares_its_own_kinds_with_the_same_machinery() {
        let soldier = KindId::new(1, "sol");
        let round = KindId::new(2, "round");
        let set = KindSet::new([round, soldier]).unwrap();
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![soldier, round]);
        let id = EntityId::new(round, 36);
        assert_eq!(id.to_string(), "round_10");
        assert_eq!(EntityId::parse(&set, "round_10"), Ok(id));
        assert!(EntityId::parse(&set, "pawn_1").is_err());
    }

    #[test]
    fn entity_ids_stay_small() {
        assert_eq!(std::mem::size_of::<KindId>(), 8);
        assert_eq!(std::mem::size_of::<EntityId>(), 12);
    }

    #[test]
    fn counters_serialize_by_kind_prefix() {
        let mut c = IdCounters::new();
        c.allocate(Kind::Pawn).unwrap();
        c.allocate(Kind::Pawn).unwrap();
        c.allocate(Kind::Object).unwrap();
        assert_eq!(c.to_canon().to_canonical_string(), r#"{"obj":2,"pawn":3}"#);
    }

    #[test]
    fn display_matches_spec_examples() {
        assert_eq!(
            EntityId::new(Kind::Pawn, 10 * 36 + 10).to_string(),
            "pawn_aa"
        );
        assert_eq!(EntityId::new(Kind::Pawn, 36 + 10).to_string(), "pawn_1a");
        assert_eq!(
            EntityId::new(Kind::Object, 3 * 1296 + 15 * 36 + 2).to_string(),
            "obj_3f2"
        );
        assert_eq!(EntityId::new(Kind::Plot, 9).to_string(), "plot_9");
        assert_eq!(EntityId::new(Kind::Map, 0).to_string(), "map_0");
    }

    #[test]
    fn parse_round_trips_every_kind() {
        for kind in Kind::ALL {
            for n in [0, 1, 35, 36, 1295, 1296, u32::MAX] {
                let id = EntityId::new(kind, n);
                assert_eq!(parse(&id.to_string()), Ok(id));
            }
        }
    }

    #[test]
    fn parse_rejects_non_canonical_and_garbage() {
        for bad in [
            "",
            "pawn",
            "pawn_",
            "pawn_01",
            "pawn_1A",
            "pawn_+1",
            "pawn_-1",
            "dog_1",
            "pawn_zzzzzzzz",
            "_1",
            "pawn__1",
            "pawn_1 ",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn ordering_is_kind_then_counter() {
        let a = EntityId::new(Kind::Map, 99);
        let b = EntityId::new(Kind::Pawn, 1);
        let c = EntityId::new(Kind::Pawn, 2);
        assert!(a < b && b < c);
        // Textual order differs from id order: "pawn_a" (10) sorts after "pawn_1z" textually only
        // by coincidence of digits, so we never rely on it.
        assert!(EntityId::new(Kind::Pawn, 36) > EntityId::new(Kind::Pawn, 35));
    }

    #[test]
    fn counters_start_at_one_never_repeat_and_are_per_kind() {
        let mut c = IdCounters::new();
        assert_eq!(c.peek(Kind::Pawn), 1);
        let p1 = c.allocate(Kind::Pawn).unwrap();
        let p2 = c.allocate(Kind::Pawn).unwrap();
        let o1 = c.allocate(Kind::Object).unwrap();
        assert_eq!((p1.counter(), p2.counter(), o1.counter()), (1, 2, 1));
        assert_ne!(p1, p2);
        assert_eq!(c.peek(Kind::Pawn), 3);
    }

    #[test]
    fn counters_report_exhaustion_instead_of_wrapping() {
        let mut c = IdCounters::new();
        c.next.insert(Kind::Plot, u32::MAX);
        assert_eq!(c.allocate(Kind::Plot), Err(IdsExhausted(Kind::Plot)));
        // The failed allocation must not have changed anything.
        assert_eq!(c.peek(Kind::Plot), u32::MAX);
    }

    proptest! {
        #[test]
        fn any_id_round_trips(kind_idx in 0usize..9, n in any::<u32>()) {
            let kind = Kind::ALL[kind_idx];
            let id = EntityId::new(kind, n);
            prop_assert_eq!(parse(&id.to_string()), Ok(id));
        }

        #[test]
        fn distinct_ids_have_distinct_text(k1 in 0usize..9, n1 in any::<u32>(), k2 in 0usize..9, n2 in any::<u32>()) {
            let a = EntityId::new(Kind::ALL[k1], n1);
            let b = EntityId::new(Kind::ALL[k2], n2);
            prop_assert_eq!(a == b, a.to_string() == b.to_string());
        }
    }
}
