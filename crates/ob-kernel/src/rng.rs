//! Counter-based, stateless randomness (Blueprint §5.1).
//!
//! A draw is a pure function of `(world seed, stream name, keys, counter)`. There is no hidden
//! generator state, so results never depend on the order in which systems ask for them, and adding
//! a new stream or key never perturbs an existing one.
//!
//! The construction is specified here and pinned by test vectors (see [`crate::vectors`]); it uses
//! no platform hasher and no external crate:
//!
//! * [`fnv1a64`] hashes bytes (FNV-1a, 64-bit, published constants);
//! * [`mix64`] is the SplitMix64 finalizer;
//! * [`hash_bytes`] = `mix64(fnv1a64(bytes))`;
//! * [`combine`] folds one 64-bit value into an accumulator, order-sensitively;
//! * a draw is `combine(base, counter)` truncated to its high 32 bits, where `base` folds the seed,
//!   the stream name and each key (with a domain-separating tag per key type).

use crate::id::EntityId;
use crate::num::Permille;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;

/// The SplitMix64 / golden-ratio increment.
pub const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

/// SplitMix64 output finalizer (a bijection on `u64`).
pub const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The reference SplitMix64 generator. Used only to validate [`mix64`] against published vectors
/// and by dev tools; gameplay code uses [`Rng`].
#[derive(Copy, Clone, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub const fn new(seed: u64) -> SplitMix64 {
        SplitMix64 { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GOLDEN);
        mix64(self.state)
    }
}

/// FNV-1a, 64-bit.
pub const fn fnv1a64(mut bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    while let [b, rest @ ..] = bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        bytes = rest;
    }
    hash
}

/// The project's pinned byte hash: FNV-1a followed by the SplitMix64 finalizer.
pub const fn hash_bytes(bytes: &[u8]) -> u64 {
    mix64(fnv1a64(bytes))
}

/// Folds `x` into `acc`. Not commutative: `combine(combine(a, x), y) != combine(combine(a, y), x)`.
pub const fn combine(acc: u64, x: u64) -> u64 {
    mix64(acc.rotate_left(27) ^ x.wrapping_add(GOLDEN))
}

/// The world seed, reduced to 64 bits.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Seed(pub u64);

impl Seed {
    /// Derives a seed from user-facing text (for example the seed typed into New World).
    pub fn from_text(text: &str) -> Seed {
        Seed(hash_bytes(text.as_bytes()))
    }
}

/// A stable per-draw-site key (an entity id, the number of a round, …).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Int(i64),
    Str(&'a str),
    Id(EntityId),
}

impl Key<'_> {
    /// Domain-separated hash: an `Int(5)`, `Str("5")` and an id can never collide by construction.
    fn hash(&self) -> u64 {
        match self {
            Key::Int(v) => combine(hash_bytes(&[1]), *v as u64),
            Key::Str(s) => combine(hash_bytes(&[2]), hash_bytes(s.as_bytes())),
            Key::Id(id) => combine(
                combine(hash_bytes(&[3]), u64::from(id.kind().number())),
                u64::from(id.counter()),
            ),
        }
    }
}

/// The name of one of a game's own streams. Declare them as constants next to the game's [`StreamSet`] and
/// nowhere else, so a typo cannot silently create a new stream.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamId(&'static str);

impl StreamId {
    pub const fn new(name: &'static str) -> StreamId {
        StreamId(name)
    }

    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// Why a set of streams was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamSetError {
    Blank,
    Duplicate(&'static str),
    /// `event.*` and `mod.*` belong to the kernel's own stream families.
    Reserved(&'static str),
}

impl fmt::Display for StreamSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StreamSetError::Blank => f.write_str("a random stream has no name"),
            StreamSetError::Duplicate(n) => write!(f, "random stream '{n}' is declared twice"),
            StreamSetError::Reserved(n) => {
                write!(f, "random stream '{n}' uses a prefix the kernel reserves")
            }
        }
    }
}

impl std::error::Error for StreamSetError {}

/// The random streams a game declares, in name order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamSet {
    ids: BTreeSet<StreamId>,
}

impl StreamSet {
    pub fn new(ids: impl IntoIterator<Item = StreamId>) -> Result<StreamSet, StreamSetError> {
        let mut set = StreamSet::default();
        for id in ids {
            let name = id.name();
            if name.is_empty() {
                return Err(StreamSetError::Blank);
            }
            if name.starts_with(EVENT_PREFIX) || name.starts_with(PACK_PREFIX) {
                return Err(StreamSetError::Reserved(name));
            }
            if !set.ids.insert(id) {
                return Err(StreamSetError::Duplicate(name));
            }
        }
        Ok(set)
    }

    pub fn iter(&self) -> impl Iterator<Item = StreamId> + '_ {
        self.ids.iter().copied()
    }

    pub fn from_name(&self, name: &str) -> Option<StreamId> {
        self.iter().find(|id| id.name() == name)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

const EVENT_PREFIX: &str = "event.";
const PACK_PREFIX: &str = "mod.";

/// A named random stream (Blueprint §5.1, suggestion S-005).
///
/// A game names its streams once, as [`StreamId`] constants in a [`StreamSet`]. Pack scripts draw only from
/// their own namespaced streams ([`Stream::Pack`]). [`Stream::Raw`] exists for tests and developer tools that
/// need an arbitrary name; a test fails if it appears in shipped (non-test) code outside this module and
/// `vectors`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stream<'a> {
    /// One of the game's declared streams.
    Game(StreamId),
    /// `event.<category>`.
    Event(&'a str),
    /// `mod.<pack>.<name>`: the only streams scripts may draw from.
    Pack { pack: &'a str, name: &'a str },
    /// An arbitrary name. Tests and developer tools only.
    Raw(&'a str),
}

impl<'a> Stream<'a> {
    /// The canonical stream name that is hashed into every draw.
    pub fn name(&self) -> Cow<'a, str> {
        match self {
            Stream::Game(id) => Cow::Borrowed(id.name()),
            Stream::Event(category) => Cow::Owned(format!("{EVENT_PREFIX}{category}")),
            Stream::Pack { pack, name } => Cow::Owned(format!("{PACK_PREFIX}{pack}.{name}")),
            Stream::Raw(name) => Cow::Borrowed(name),
        }
    }

    /// Maps a stream name to its typed form: one of the game's `streams`, an `event.*` or `mod.*.*` stream, or
    /// `Raw`.
    pub fn parse(streams: &StreamSet, name: &'a str) -> Stream<'a> {
        if let Some(id) = streams.from_name(name) {
            return Stream::Game(id);
        }
        if let Some(category) = name.strip_prefix(EVENT_PREFIX) {
            return Stream::Event(category);
        }
        if let Some((pack, name)) = name
            .strip_prefix(PACK_PREFIX)
            .and_then(|rest| rest.split_once('.'))
        {
            return Stream::Pack { pack, name };
        }
        Stream::Raw(name)
    }
}

/// A random stream bound to `(seed, stream, keys)`. Draws are pure functions of a counter.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    base: u64,
}

/// Rejection-sampling attempts before falling back to a (negligibly biased) multiply-shift.
const MAX_ATTEMPTS: u32 = 64;

impl Rng {
    pub fn new(seed: Seed, stream: Stream<'_>, keys: &[Key<'_>]) -> Rng {
        let mut base = combine(seed.0, hash_bytes(stream.name().as_bytes()));
        for key in keys {
            base = combine(base, key.hash());
        }
        base = combine(base, keys.len() as u64);
        Rng { base }
    }

    fn draw_attempt(&self, counter: u32, attempt: u32) -> u32 {
        let x = u64::from(counter) | (u64::from(attempt) << 32);
        (combine(self.base, x) >> 32) as u32
    }

    /// The raw 32-bit draw for `counter`.
    pub fn draw(&self, counter: u32) -> u32 {
        self.draw_attempt(counter, 0)
    }

    /// A uniform value in `0..n` (Lemire's method with deterministic redraws), or `None` if `n == 0`.
    pub fn range(&self, counter: u32, n: u32) -> Option<u32> {
        if n == 0 {
            return None;
        }
        let threshold = n.wrapping_neg() % n;
        for attempt in 0..MAX_ATTEMPTS {
            let m = u64::from(self.draw_attempt(counter, attempt)) * u64::from(n);
            if (m as u32) >= threshold {
                return Some((m >> 32) as u32);
            }
        }
        let m = u64::from(self.draw_attempt(counter, MAX_ATTEMPTS)) * u64::from(n);
        Some((m >> 32) as u32)
    }

    /// A uniform integer in `min..=max`, or `None` if `min > max` or the span exceeds `u32::MAX`.
    pub fn int_in(&self, counter: u32, min: i32, max: i32) -> Option<i32> {
        if min > max {
            return None;
        }
        let span = i64::from(max) - i64::from(min) + 1;
        let span = u32::try_from(span).ok()?;
        let offset = self.range(counter, span)?;
        i32::try_from(i64::from(min) + i64::from(offset)).ok()
    }

    /// `true` with probability `p / 1000`. `0` never, `1000` always.
    pub fn chance(&self, counter: u32, p: Permille) -> bool {
        self.range(counter, 1000)
            .is_some_and(|r| r < p.get() as u32)
    }

    /// A uniformly chosen element, or `None` for an empty slice.
    pub fn pick<'a, T>(&self, counter: u32, items: &'a [T]) -> Option<&'a T> {
        let n = u32::try_from(items.len()).ok()?;
        let i = self.range(counter, n)?;
        items.get(i as usize)
    }

    /// Picks an index with probability proportional to `weights` (S-006). Zero weights are never chosen.
    /// Returns `None` if every weight is zero or the total does not fit in 32 bits.
    pub fn weighted_pick(&self, counter: u32, weights: &[u32]) -> Option<usize> {
        let total = weights
            .iter()
            .try_fold(0u32, |acc, w| acc.checked_add(*w))?;
        let mut roll = self.range(counter, total)?;
        for (i, w) in weights.iter().enumerate() {
            if roll < *w {
                return Some(i);
            }
            roll -= *w;
        }
        None
    }

    /// Fisher–Yates shuffle driven by this stream. The result depends only on the stream and the
    /// input order, never on anything else.
    pub fn shuffle<T>(&self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let (Ok(counter), Ok(n)) = (u32::try_from(i), u32::try_from(i + 1)) else {
                return;
            };
            if let Some(j) = self.range(counter, n) {
                items.swap(i, j as usize);
            }
        }
    }
}

/// One-shot form matching the Blueprint signature: `rand(world_seed, stream, keys, counter) -> u32`.
pub fn rand(seed: Seed, stream: Stream<'_>, keys: &[Key<'_>], counter: u32) -> u32 {
    Rng::new(seed, stream, keys).draw(counter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::test_kinds as Kind;
    use proptest::prelude::*;
    // Explicit import wins over the two glob imports, which both export an `Rng`.
    use super::Rng;

    fn rng(stream: &str) -> Rng {
        Rng::new(
            Seed::from_text("town-1"),
            Stream::Raw(stream),
            &[Key::Int(7)],
        )
    }

    #[test]
    fn same_inputs_same_draw() {
        assert_eq!(rng("a").draw(5), rng("a").draw(5));
        assert_eq!(
            rand(Seed(1), Stream::Raw("s"), &[Key::Str("k")], 3),
            rand(Seed(1), Stream::Raw("s"), &[Key::Str("k")], 3)
        );
    }

    #[test]
    fn every_input_changes_the_draw() {
        let base = rand(Seed(1), Stream::Raw("s"), &[Key::Int(1)], 0);
        assert_ne!(
            base,
            rand(Seed(2), Stream::Raw("s"), &[Key::Int(1)], 0),
            "seed"
        );
        assert_ne!(
            base,
            rand(Seed(1), Stream::Raw("t"), &[Key::Int(1)], 0),
            "stream"
        );
        assert_ne!(
            base,
            rand(Seed(1), Stream::Raw("s"), &[Key::Int(2)], 0),
            "key"
        );
        assert_ne!(
            base,
            rand(Seed(1), Stream::Raw("s"), &[Key::Int(1)], 1),
            "counter"
        );
        assert_ne!(
            base,
            rand(Seed(1), Stream::Raw("s"), &[Key::Int(1), Key::Int(1)], 0),
            "key count"
        );
    }

    #[test]
    fn key_types_are_domain_separated() {
        let a = rand(Seed(1), Stream::Raw("s"), &[Key::Int(5)], 0);
        let b = rand(Seed(1), Stream::Raw("s"), &[Key::Str("5")], 0);
        let c = rand(
            Seed(1),
            Stream::Raw("s"),
            &[Key::Id(EntityId::new(Kind::Pawn, 5))],
            0,
        );
        assert!(a != b && b != c && a != c);
    }

    #[test]
    fn key_order_matters() {
        let a = rand(Seed(1), Stream::Raw("s"), &[Key::Int(1), Key::Int(2)], 0);
        let b = rand(Seed(1), Stream::Raw("s"), &[Key::Int(2), Key::Int(1)], 0);
        assert_ne!(a, b);
    }

    #[test]
    fn draws_do_not_depend_on_call_order() {
        let r = rng("order");
        let forward: Vec<u32> = (0..16).map(|c| r.draw(c)).collect();
        let mut backward: Vec<u32> = (0..16).rev().map(|c| r.draw(c)).collect();
        backward.reverse();
        assert_eq!(forward, backward);
    }

    #[test]
    fn range_edge_cases() {
        let r = rng("edge");
        assert_eq!(r.range(0, 0), None);
        assert_eq!(r.range(0, 1), Some(0));
        assert!(r.range(0, u32::MAX).is_some());
        assert_eq!(r.int_in(0, 5, 4), None);
        assert_eq!(
            r.int_in(0, i32::MIN, i32::MAX),
            None,
            "span 2^32 does not fit u32"
        );
        assert_eq!(r.int_in(0, 3, 3), Some(3));
        assert!(r.int_in(0, i32::MIN, i32::MAX - 1).is_some());
    }

    #[test]
    fn chance_extremes() {
        let r = rng("chance");
        for c in 0..200 {
            assert!(!r.chance(c, Permille::new(0).unwrap()));
            assert!(r.chance(c, Permille::new(1000).unwrap()));
        }
    }

    #[test]
    fn chance_is_roughly_calibrated() {
        let r = rng("calibration");
        let p = Permille::new(300).unwrap();
        let hits = (0..20_000u32).filter(|&c| r.chance(c, p)).count();
        // Expect ~6000; 5-sigma is about 330.
        assert!((5600..6400).contains(&hits), "hits = {hits}");
    }

    #[test]
    fn range_is_roughly_uniform() {
        let r = rng("uniform");
        let mut buckets = [0u32; 10];
        for c in 0..50_000u32 {
            if let Some(slot) = r.range(c, 10).and_then(|v| buckets.get_mut(v as usize)) {
                *slot += 1;
            }
        }
        for (i, &b) in buckets.iter().enumerate() {
            assert!((4500..5500).contains(&b), "bucket {i} = {b}");
        }
    }

    const SKY: StreamId = StreamId::new("toy.sky");
    const SEA: StreamId = StreamId::new("toy.sea");

    #[test]
    fn stream_sets_refuse_unusable_names() {
        let set = StreamSet::new([SKY, SEA]).unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(set.from_name("toy.sky"), Some(SKY));
        assert_eq!(set.from_name("toy.sun"), None);
        assert_eq!(
            StreamSet::new([SKY, SEA, SKY]),
            Err(StreamSetError::Duplicate("toy.sky"))
        );
        assert_eq!(
            StreamSet::new([StreamId::new("")]),
            Err(StreamSetError::Blank)
        );
        for reserved in ["event.crime", "mod.coffee.roll"] {
            assert_eq!(
                StreamSet::new([StreamId::new(reserved)]),
                Err(StreamSetError::Reserved(reserved)),
                "a game stream must not be able to collide with an event or a pack"
            );
        }
    }

    #[test]
    fn stream_names_round_trip() {
        let set = StreamSet::new([SKY, SEA]).unwrap();
        for stream in [
            Stream::Game(SKY),
            Stream::Event("crime"),
            Stream::Pack {
                pack: "coffee",
                name: "roll",
            },
            Stream::Raw("anything.else"),
            Stream::Raw("mod.nodot"),
        ] {
            assert_eq!(Stream::parse(&set, &stream.name()), stream);
        }
        assert_eq!(Stream::Event("crime").name(), "event.crime");
        assert_eq!(
            Stream::parse(&set, "mod.coffee.roll").name(),
            "mod.coffee.roll"
        );
        assert_eq!(
            Stream::parse(&StreamSet::default(), "toy.sky"),
            Stream::Raw("toy.sky"),
            "another game does not know this stream"
        );
    }

    #[test]
    fn a_stream_draws_the_same_whichever_way_it_is_named() {
        let a = rand(Seed(5), Stream::Game(SKY), &[Key::Int(1)], 0);
        let b = rand(Seed(5), Stream::Raw("toy.sky"), &[Key::Int(1)], 0);
        assert_eq!(a, b, "the typed stream hashes its canonical name");
    }

    /// Shipped code must use registered streams: `Stream::Raw` is for tests and tools (S-005).
    #[test]
    fn raw_streams_do_not_appear_in_shipped_code() {
        fn visit(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        visit(&p, out);
                    } else if p.extension().is_some_and(|x| x == "rs") {
                        out.push(p);
                    }
                }
            }
        }
        let mut files = Vec::new();
        visit(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        assert!(
            files.len() >= 7,
            "the scan should find the kernel source tree"
        );
        let mut offenders = Vec::new();
        for f in files {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // The registry itself, the vector tests, and dedicated test files may name raw streams.
            if name == "rng.rs" || name == "vectors.rs" || name == "tests.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            let shipped = text.split("#[cfg(test)]").next().unwrap_or("");
            if shipped.contains("Stream::Raw(") {
                offenders.push(f.display().to_string());
            }
        }
        assert!(
            offenders.is_empty(),
            "Stream::Raw used in shipped code: {offenders:?}"
        );
    }

    #[test]
    fn weighted_pick_edge_cases() {
        let r = rng("weights");
        assert_eq!(r.weighted_pick(0, &[]), None);
        assert_eq!(r.weighted_pick(0, &[0, 0]), None);
        assert_eq!(
            r.weighted_pick(0, &[0, 5, 0]),
            Some(1),
            "zero weights are never chosen"
        );
        assert_eq!(r.weighted_pick(0, &[7]), Some(0));
        assert_eq!(
            r.weighted_pick(0, &[u32::MAX, 1]),
            None,
            "a total that overflows u32 is refused"
        );
    }

    #[test]
    fn weighted_pick_follows_the_weights() {
        let r = rng("weights");
        let mut counts = [0u32; 3];
        for c in 0..30_000u32 {
            if let Some(slot) = r
                .weighted_pick(c, &[1, 2, 3])
                .and_then(|i| counts.get_mut(i))
            {
                *slot += 1;
            }
        }
        // Expected 5000 / 10000 / 15000.
        assert!((4500..5500).contains(&counts[0]), "{counts:?}");
        assert!((9500..10500).contains(&counts[1]), "{counts:?}");
        assert!((14_300..15_700).contains(&counts[2]), "{counts:?}");
    }

    #[test]
    fn pick_and_shuffle_on_empty_and_singleton() {
        let r = rng("pick");
        let empty: [u8; 0] = [];
        assert_eq!(r.pick(0, &empty), None);
        assert_eq!(r.pick(0, &[42]), Some(&42));
        let mut one = [1];
        r.shuffle(&mut one);
        assert_eq!(one, [1]);
    }

    proptest! {
        #[test]
        fn range_is_always_below_n(seed in any::<u64>(), counter in any::<u32>(), n in 1u32..) {
            let v = Rng::new(Seed(seed), Stream::Raw("p"), &[]).range(counter, n).unwrap();
            prop_assert!(v < n);
        }

        #[test]
        fn int_in_stays_in_bounds(seed in any::<u64>(), counter in any::<u32>(), a in any::<i32>(), b in any::<i32>()) {
            let (min, max) = if a <= b { (a, b) } else { (b, a) };
            if let Some(v) = Rng::new(Seed(seed), Stream::Raw("p"), &[]).int_in(counter, min, max) {
                prop_assert!((min..=max).contains(&v));
            }
        }

        #[test]
        fn shuffle_is_a_permutation(seed in any::<u64>(), len in 0usize..64) {
            let mut v: Vec<usize> = (0..len).collect();
            Rng::new(Seed(seed), Stream::Raw("shuf"), &[]).shuffle(&mut v);
            let mut sorted = v.clone();
            sorted.sort_unstable();
            prop_assert_eq!(sorted, (0..len).collect::<Vec<_>>());
        }

        #[test]
        fn shuffle_is_deterministic(seed in any::<u64>(), len in 0usize..64) {
            let mut a: Vec<usize> = (0..len).collect();
            let mut b = a.clone();
            Rng::new(Seed(seed), Stream::Raw("shuf"), &[]).shuffle(&mut a);
            Rng::new(Seed(seed), Stream::Raw("shuf"), &[]).shuffle(&mut b);
            prop_assert_eq!(a, b);
        }

        #[test]
        fn streams_are_independent_of_unrelated_streams(seed in any::<u64>(), counter in any::<u32>()) {
            // Drawing from another stream first (or not at all) cannot change this stream's draw.
            let target = Rng::new(Seed(seed), Stream::Raw("target"), &[]);
            let before = target.draw(counter);
            let _ = Rng::new(Seed(seed), Stream::Raw("noise"), &[]).draw(counter);
            prop_assert_eq!(before, target.draw(counter));
        }
    }
}
