//! Randomness: the kernel's construction, and the streams Playground draws from.
//!
//! Every stream the game uses is declared here and nowhere else, so a typo can never silently create a "new"
//! stream: the compiler rejects it. The names are hashed into every draw, so changing one changes every world.

pub use ob_kernel::rng::*;
use std::sync::OnceLock;

/// Namespace for Playground's streams, as `Kind` is for its entity kinds.
pub enum Streams {}

#[allow(non_upper_case_globals)]
impl Streams {
    pub const WorldgenTerrain: Stream<'static> = Stream::Game(StreamId::new("worldgen.terrain"));
    pub const WorldgenRoads: Stream<'static> = Stream::Game(StreamId::new("worldgen.roads"));
    pub const WorldgenPlots: Stream<'static> = Stream::Game(StreamId::new("worldgen.plots"));
    pub const WorldgenPeople: Stream<'static> = Stream::Game(StreamId::new("worldgen.people"));
    pub const SchedVariation: Stream<'static> = Stream::Game(StreamId::new("sched.variation"));
    pub const SchedTiebreak: Stream<'static> = Stream::Game(StreamId::new("sched.tiebreak"));
    pub const SocialTopic: Stream<'static> = Stream::Game(StreamId::new("social.topic"));
    pub const SocialOutcome: Stream<'static> = Stream::Game(StreamId::new("social.outcome"));
    pub const SocialProposal: Stream<'static> = Stream::Game(StreamId::new("social.proposal"));
    pub const PathTiebreak: Stream<'static> = Stream::Game(StreamId::new("path.tiebreak"));
    // DEFERRED: DF-007 (see docs/DEFERRALS.md): streams for the developer fixtures.
    pub const DevProbe: Stream<'static> = Stream::Game(StreamId::new("dev.probe"));
    pub const DevWander: Stream<'static> = Stream::Game(StreamId::new("dev.wander"));
    pub const DevMap: Stream<'static> = Stream::Game(StreamId::new("dev.map"));
    pub const DevSpawn: Stream<'static> = Stream::Game(StreamId::new("dev.spawn"));
    pub const DevPlan: Stream<'static> = Stream::Game(StreamId::new("dev.plan"));

    /// Every stream above.
    pub const ALL: [Stream<'static>; 15] = [
        Streams::WorldgenTerrain,
        Streams::WorldgenRoads,
        Streams::WorldgenPlots,
        Streams::WorldgenPeople,
        Streams::SchedVariation,
        Streams::SchedTiebreak,
        Streams::SocialTopic,
        Streams::SocialOutcome,
        Streams::SocialProposal,
        Streams::PathTiebreak,
        Streams::DevProbe,
        Streams::DevWander,
        Streams::DevMap,
        Streams::DevSpawn,
        Streams::DevPlan,
    ];

    /// The declared set, used to read a stream name from text.
    pub fn set() -> &'static StreamSet {
        static SET: OnceLock<StreamSet> = OnceLock::new();
        SET.get_or_init(|| {
            // `playground_streams_are_pinned` proves the declarations valid, so the fallback is unreachable.
            StreamSet::new(Streams::ALL.into_iter().filter_map(|s| match s {
                Stream::Game(id) => Some(id),
                _ => None,
            }))
            .unwrap_or_default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names are hashed into every draw: a change here changes every world.
    #[test]
    fn playground_streams_are_pinned() {
        let names: Vec<_> = Streams::ALL.iter().map(Stream::name).collect();
        assert_eq!(
            names,
            [
                "worldgen.terrain",
                "worldgen.roads",
                "worldgen.plots",
                "worldgen.people",
                "sched.variation",
                "sched.tiebreak",
                "social.topic",
                "social.outcome",
                "social.proposal",
                "path.tiebreak",
                "dev.probe",
                "dev.wander",
                "dev.map",
                "dev.spawn",
                "dev.plan",
            ]
        );
        assert_eq!(Streams::set().len(), Streams::ALL.len());
        for s in Streams::ALL {
            assert_eq!(Stream::parse(Streams::set(), &s.name()), s);
        }
    }
}
