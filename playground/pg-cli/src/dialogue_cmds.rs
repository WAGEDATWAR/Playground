//! `pg ai dialogue-test`: what the AI would be asked to say, and what the game says without it.

use crate::args::{parse, Spec};
use crate::shared::{load_content, DEFAULT_CONTENT_DIR};
use std::process::ExitCode;

const SPEC: Spec<'static> = Spec {
    values: &["seed", "reply", "tone", "filter"],
    switches: &[],
    optional: &[],
};

/// `pg ai dialogue-test`: finds the first conversation in a generated town and shows what the AI would be
/// sent, the fallback lines the game would use, and (with `--reply`) whether a given reply would be accepted.
/// Makes no network request.
pub fn dialogue_test(args: &[String]) -> Result<ExitCode, String> {
    use pg_game::commands::Command as WorldCommand;
    use pg_game::input::SimInput;
    use pg_game::pipeline::Pipeline;
    use pg_game::sim::Sim;
    use pg_game::world::WorldState;
    use pg_runtime::dialogue::prompt::{build_task, parse_lines, ContentRules};
    let p = parse(args, &SPEC)?;
    let seed = p.one("seed").unwrap_or("dialogue");
    let content = load_content(&[DEFAULT_CONTENT_DIR.to_owned()])?;
    let mut sim =
        Sim::new(WorldState::new("Dialogue", seed), Pipeline::new()).with_content(content);
    sim.submit(
        0,
        SimInput::Command {
            actor: None,
            cmd: WorldCommand::GenerateTown {
                w: 48,
                h: 36,
                water: 15,
                residents: 12,
                tone: "standard".into(),
            },
        },
    )
    .map_err(|e| e.to_string())?;
    let rules = ContentRules {
        tone_preset: p.one("tone").unwrap_or("standard").to_owned(),
        graphic_filter: p.one("filter") != Some("off"),
    };
    for _ in 0..30_000 {
        let report = sim.step().map_err(|e| e.to_string())?;
        let Some(e) = report
            .events
            .iter()
            .find(|e| e.kind == "conversation.started")
        else {
            continue;
        };
        let id = |k: &str| {
            e.detail
                .get(k)
                .and_then(|c| pg_game::id::parse_id(c.as_str()?).ok())
        };
        let (Some(a), Some(b)) = (id("a"), id("b")) else {
            continue;
        };
        let talk = sim
            .world()
            .game
            .pawns
            .get(a)
            .and_then(|p| p.talk.clone())
            .ok_or("the conversation ended at once")?;
        let (fallback, req, _) = pg_runtime::dialogue::describe(&sim, a, b, &talk, e.tick, &rules)
            .ok_or("no conversation data")?;
        let task = build_task(&req);
        println!(
            "{} and {}: {} ({} tone), {} turn(s), tick {}
",
            req.first, req.second, req.topic, req.tone, req.turns, e.tick
        );
        println!(
            "--- system (trusted) ---
{}

--- user (scene data) ---
{}
",
            task.system, task.user
        );
        println!("--- fallback lines the game uses ---");
        for (who, line) in &fallback {
            let name = if *who == a { &req.first } else { &req.second };
            println!("  {name}: {line}");
        }
        if let Some(reply) = p.one("reply") {
            println!(
                "
--- the reply you gave ---"
            );
            match parse_lines(reply, req.turns, &rules) {
                Ok(lines) => {
                    println!("accepted:");
                    for l in lines {
                        println!("  {l}");
                    }
                }
                Err(r) => println!("REFUSED: {} (the game would use the fallback lines)", r.0),
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    Err("nobody talked in two game days with this seed".into())
}
