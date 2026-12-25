//! Playground's entity kinds, declared on the kernel's open [`KindId`] (Oberon seam S1, step X2, D-094).
//!
//! The kind numbers and prefixes below are what every saved world, id text and table order was built
//! from: they must never change. `Kind` is a namespace for the constants (it has no values), so
//! `Kind::Pawn` reads as it always did; the type of a kind is [`KindId`].

pub use ob_kernel::id::{
    EntityId, IdCounters, IdsExhausted, KindId, KindSet, KindSetError, ParseIdError,
    KERNEL_KIND_BASE, MAX_PREFIX,
};
use std::sync::OnceLock;

/// Namespace for Playground's ten entity kinds.
pub enum Kind {}

#[allow(non_upper_case_globals)]
impl Kind {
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

    /// Every kind, in ascending order.
    pub const ALL: [KindId; 10] = [
        Kind::Map,
        Kind::Pawn,
        Kind::Household,
        Kind::Object,
        Kind::Plot,
        Kind::Building,
        Kind::Commitment,
        Kind::Reservation,
        Kind::Conversation,
        Kind::Memory,
    ];

    /// The declared set, used to parse ids and counters from text.
    pub fn set() -> &'static KindSet {
        static SET: OnceLock<KindSet> = OnceLock::new();
        SET.get_or_init(|| {
            // The ten declarations above are distinct and below the kernel's reserved range; the
            // `playground_kinds_are_pinned` test proves it, so the empty fallback is unreachable.
            KindSet::new(Kind::ALL)
                .unwrap_or_else(|_| KindSet::new([]).unwrap_or_else(|_| unreachable_set()))
        })
    }

    /// The kind with this display prefix.
    pub fn from_prefix(prefix: &str) -> Option<KindId> {
        Kind::set().from_prefix(prefix)
    }
}

fn unreachable_set() -> KindSet {
    KindSet::new(std::iter::empty()).unwrap_or_else(|_| unreachable_set())
}

/// Parses an id in canonical text form against Playground's kinds.
pub fn parse_id(text: &str) -> Result<EntityId, ParseIdError> {
    EntityId::parse(Kind::set(), text)
}

/// Decodes saved id counters against Playground's kinds.
pub fn counters_from_reader(
    r: crate::read::Reader<'_>,
) -> Result<IdCounters, crate::read::ReadError> {
    IdCounters::from_reader(Kind::set(), r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These numbers and prefixes are part of every saved world: a change here is a format break.
    #[test]
    fn playground_kinds_are_pinned() {
        let pinned = [
            (1, "map"),
            (2, "pawn"),
            (3, "hh"),
            (4, "obj"),
            (5, "plot"),
            (6, "bld"),
            (7, "cmt"),
            (8, "res"),
            (9, "conv"),
            (10, "mem"),
        ];
        let got: Vec<(u16, &str)> = Kind::ALL.iter().map(|k| (k.number(), k.prefix())).collect();
        assert_eq!(got, pinned);
        assert_eq!(Kind::set().len(), 10);
        assert_eq!(parse_id("pawn_1a"), Ok(EntityId::new(Kind::Pawn, 46)));
        assert_eq!(Kind::from_prefix("hh"), Some(Kind::Household));
    }
}
