//! How Playground's sims are built, for the engine's keyframes, time scrub and shadow verification
//! ([`ob_runtime::keyframes`]).

pub use ob_runtime::keyframes::{rewind, verify_span, PipelineFn, RewindError, ShadowOutcome};

use crate::exec::ScopedThreads;
use pg_core::content::ContentSet;
use pg_core::pipeline::Pipeline;
use pg_core::sim::TownSim;
use pg_core::world::Playground;
use pg_script::host::ScriptPackInput;
use pg_script::PlaygroundScripts;
use std::sync::Arc;

pub type SimFactory = ob_runtime::keyframes::SimFactory<Playground>;
pub type Keyframe = ob_runtime::keyframes::Keyframe<Playground>;
pub type KeyframeRing = ob_runtime::keyframes::KeyframeRing<Playground>;

/// The factories of Playground towns. Path batches are solved on `threads` threads, and the scripts of the
/// content's packs run unless [`SimFactory::safe_mode`] turns them off.
pub trait TownFactory: Sized {
    /// The dev pipeline (the dev plan source and scaffolding systems).
    fn dev(content: Option<Arc<ContentSet>>, threads: usize) -> Self;

    fn with_pipeline(
        pipeline: Arc<PipelineFn<Playground>>,
        content: Option<Arc<ContentSet>>,
        threads: usize,
    ) -> Self;
}

impl TownFactory for SimFactory {
    fn dev(content: Option<Arc<ContentSet>>, threads: usize) -> SimFactory {
        SimFactory::with_pipeline(
            Arc::new(|| {
                let mut p = Pipeline::new();
                pg_core::dev::install(&mut p);
                p
            }),
            content,
            threads,
        )
    }

    fn with_pipeline(
        pipeline: Arc<PipelineFn<Playground>>,
        content: Option<Arc<ContentSet>>,
        threads: usize,
    ) -> SimFactory {
        let packs = content.as_ref().map_or_else(Vec::new, |c| {
            c.script_packs()
                .iter()
                .map(ScriptPackInput::from_content)
                .collect()
        });
        SimFactory::new(pipeline)
            .with_content(content)
            .with_scripts::<PlaygroundScripts>(packs)
            .with_thread_setup(|sim, threads| {
                sim.set_executor(Box::new(ScopedThreads::new(threads)))
            })
            .with_threads(threads)
    }
}

#[cfg(test)]
mod tests;
