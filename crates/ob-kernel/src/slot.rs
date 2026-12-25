//! Pipeline slots and the total order of the systems in them (Oberon seam S2, step X2, D-094).
//!
//! A game declares its slots (a number that gives the run order, and a name that packs and tools use)
//! in a [`SlotSet`]. A system sits in a slot as the slot's own built-in, or as an extension placed
//! [`Placement::Before`] or [`Placement::After`] it. [`OrderKey`] is the one rule for the order they run
//! in: `(slot order, Before < built-in < After, registration sequence)`, with the system id as the last
//! tie-break done by the caller. The rule is exactly the one Playground's pipeline always used.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;

/// A declared slot: its position in the tick and its name.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Slot {
    order: u16,
    name: &'static str,
}

impl Slot {
    /// `order` is the run position (lower runs first) and `name` is how packs and tools refer to it.
    pub const fn new(order: u16, name: &'static str) -> Slot {
        Slot { order, name }
    }

    pub const fn order(self) -> u16 {
        self.order
    }

    pub const fn name(self) -> &'static str {
        self.name
    }
}

impl PartialOrd for Slot {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Slot {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.order, self.name).cmp(&(other.order, other.name))
    }
}

/// Before or after a slot's own system.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Placement {
    Before,
    After,
}

/// Why a set of slots was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotSetError {
    Empty,
    DuplicateOrder(u16),
    DuplicateName(String),
    BlankName(u16),
}

impl fmt::Display for SlotSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SlotSetError::Empty => f.write_str("a game needs at least one slot"),
            SlotSetError::DuplicateOrder(o) => write!(f, "two slots share run position {o}"),
            SlotSetError::DuplicateName(n) => write!(f, "slot name '{n}' is declared twice"),
            SlotSetError::BlankName(o) => write!(f, "the slot at run position {o} has no name"),
        }
    }
}

impl std::error::Error for SlotSetError {}

/// The slots a game declares, in run order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotSet {
    slots: Vec<Slot>,
}

impl SlotSet {
    pub fn new(slots: impl IntoIterator<Item = Slot>) -> Result<SlotSet, SlotSetError> {
        let mut v: Vec<Slot> = slots.into_iter().collect();
        if v.is_empty() {
            return Err(SlotSetError::Empty);
        }
        v.sort();
        let mut names = BTreeSet::new();
        let mut last = None;
        for s in &v {
            if s.name.is_empty() {
                return Err(SlotSetError::BlankName(s.order));
            }
            if last == Some(s.order) {
                return Err(SlotSetError::DuplicateOrder(s.order));
            }
            last = Some(s.order);
            if !names.insert(s.name) {
                return Err(SlotSetError::DuplicateName(s.name.to_owned()));
            }
        }
        Ok(SlotSet { slots: v })
    }

    /// Slots in run order.
    pub fn iter(&self) -> impl Iterator<Item = Slot> + '_ {
        self.slots.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn from_name(&self, name: &str) -> Option<Slot> {
        self.slots.iter().copied().find(|s| s.name == name)
    }

    pub fn contains(&self, slot: Slot) -> bool {
        self.slots.contains(&slot)
    }
}

/// Where one system runs relative to every other: the sort key of the pipeline.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderKey {
    slot: u16,
    rank: u8,
    seq: u64,
}

impl OrderKey {
    /// `placement` is `None` for the slot's own built-in system; `seq` is the registration sequence
    /// (the pack load order for extensions, 0 for built-ins).
    pub const fn new(slot: Slot, placement: Option<Placement>, seq: u64) -> OrderKey {
        let rank = match placement {
            Some(Placement::Before) => 0,
            None => 1,
            Some(Placement::After) => 2,
        };
        OrderKey {
            slot: slot.order,
            rank,
            seq,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Slot = Slot::new(1, "A");
    const B: Slot = Slot::new(2, "B");

    #[test]
    fn order_is_slot_then_before_builtin_after_then_sequence() {
        let mut keys = [
            OrderKey::new(B, None, 0),
            OrderKey::new(A, Some(Placement::After), 1),
            OrderKey::new(A, Some(Placement::Before), 9),
            OrderKey::new(A, None, 0),
            OrderKey::new(A, Some(Placement::Before), 2),
        ];
        keys.sort();
        assert_eq!(
            keys,
            [
                OrderKey::new(A, Some(Placement::Before), 2),
                OrderKey::new(A, Some(Placement::Before), 9),
                OrderKey::new(A, None, 0),
                OrderKey::new(A, Some(Placement::After), 1),
                OrderKey::new(B, None, 0),
            ]
        );
    }

    #[test]
    fn slot_sets_validate() {
        assert_eq!(SlotSet::new([]), Err(SlotSetError::Empty));
        assert_eq!(
            SlotSet::new([A, Slot::new(1, "Other")]),
            Err(SlotSetError::DuplicateOrder(1))
        );
        assert_eq!(
            SlotSet::new([A, Slot::new(3, "A")]),
            Err(SlotSetError::DuplicateName("A".into()))
        );
        assert_eq!(
            SlotSet::new([Slot::new(1, "")]),
            Err(SlotSetError::BlankName(1))
        );
    }

    #[test]
    fn a_second_game_declares_a_different_slot_list() {
        let set = SlotSet::new([
            Slot::new(20, "Mind"),
            Slot::new(10, "Sense"),
            Slot::new(30, "Ballistics"),
        ])
        .unwrap();
        let names: Vec<_> = set.iter().map(|s| s.name()).collect();
        assert_eq!(names, ["Sense", "Mind", "Ballistics"]);
        assert_eq!(set.from_name("Mind").map(|s| s.order()), Some(20));
        assert!(set.from_name("Needs").is_none());
    }
}
