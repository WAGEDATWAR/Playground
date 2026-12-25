use super::*;
use crate::canon::json;
use crate::input::SimInput;
use crate::pipeline::Pipeline;
use crate::shadow::{verify_span, Keyframe, ShadowOutcome};
use crate::toy::{Ponds, Rain, Stock, TIDE};

type Log = ReplayLog<Ponds>;

fn stock(grams: i64) -> SimInput<Ponds> {
    SimInput::Command {
        actor: None,
        cmd: Stock(grams),
    }
}

fn run(late: i64) -> Sim<Ponds> {
    let mut s = Sim::new(World::new("Pond", "seed"), Pipeline::new());
    s.submit(0, SimInput::SettingChange(Rain(1))).unwrap();
    s.submit(2, stock(100)).unwrap();
    s.submit(34, stock(late)).unwrap();
    s.run_ticks(5 * TIDE).unwrap();
    s
}

fn log(late: i64) -> Log {
    ReplayLog::record(&run(late))
}

#[test]
fn a_log_names_its_game_and_reads_back() {
    let log = log(7);
    let text = log.to_canon().to_canonical_string();
    assert!(text.contains(r#""format":"ponds-replay""#) && text.contains(r#""version":2"#));
    assert!(
        text.contains(r#""high_tide_hashes":[{"hash":"#) && text.contains(r#""high_tide":5,"#),
        "checkpoints are written in the game's own word: {text}"
    );
    assert!(!text.contains("start"), "only trimmed logs have a start");
    let back = Log::from_canon(&json::parse(&text).unwrap()).unwrap();
    assert_eq!(back, log);
    assert!(replay(&back, None).unwrap().ok());
}

#[test]
fn logs_of_another_game_version_or_profile_are_refused() {
    let with = |key: &str, v: Canon| {
        let Canon::Map(mut m) = log(7).to_canon() else {
            panic!("a log is an object")
        };
        m.insert(key.into(), v);
        Log::from_canon(&Canon::Map(m))
    };
    let err = with("format", Canon::str("playground-replay")).unwrap_err();
    assert_eq!(err.0, "not a ponds-replay log");
    let err = with("version", Canon::Int(3)).unwrap_err();
    assert!(err.0.contains("(this build reads 2)"), "{}", err.0);
    let other = with("profile", Canon::str("lakes")).unwrap();
    assert_eq!(
        replay(&other, None),
        Err(ReplayError::UnknownProfile("lakes".into()))
    );
}

#[test]
fn content_that_was_recorded_must_be_there() {
    let mut log = log(7);
    log.content.push(ContentRefRecord {
        pack_id: "koi".into(),
        version: "1.0.0".into(),
        hash: "ab".into(),
    });
    assert_eq!(replay(&log, None), Err(ReplayError::MissingContent));
    assert_eq!(
        replay(&log, Some(Arc::new(()))),
        Err(ReplayError::ContentMismatch("pack 'koi' is missing".into()))
    );
}

#[test]
fn a_difference_is_found_in_the_log_and_then_to_the_tick() {
    let (a, b) = (log(7), log(8));
    let d = diff_logs(&a, &b);
    assert_eq!(d.first_input_difference, Some(2));
    let first = d.first_checkpoint_mismatch.unwrap();
    assert_eq!((first.period, first.tables), (4, vec!["fish".to_owned()]));
    // The search starts at the last checkpoint both agree on, also in logs that do not start at tick 0.
    assert_eq!(last_agreed_tick(&a, &b), 30);
    let trimmed = |l: &Log| l.trim(15, None).unwrap();
    for (a, b) in [(a.clone(), b.clone()), (trimmed(&a), trimmed(&b))] {
        let r = bisect(&a, &b, None).unwrap();
        assert_eq!(r.first_diff_tick, Some(34));
        assert_eq!(r.rows, [("fish".to_owned(), vec!["fish_2".to_owned()])]);
        assert_eq!((r.applied_a.len(), r.applied_b.len()), (1, 1));
    }
    // Logs that differ from their first checkpoint on are searched from the start.
    let mut early = a.clone();
    early.checkpoints[0].hash.clear();
    assert_eq!(last_agreed_tick(&a, &early), 0);
    assert_eq!(last_agreed_tick(&a, &a), 0);
}

#[test]
fn a_span_is_checked_against_what_was_recorded() {
    let mut s = Sim::new(World::<Ponds>::new("Pond", "seed"), Pipeline::new());
    s.submit(20, stock(5)).unwrap(); // queued when the keyframe is taken
    s.run_ticks(10).unwrap();
    let from = Keyframe::capture(&s, s.applied_inputs().len());
    s.submit(15, stock(6)).unwrap(); // logged after it
    s.run_ticks(20).unwrap();
    let mut to = Keyframe::capture(&s, s.applied_inputs().len());
    let check = |to: &Keyframe<Ponds>| {
        let fresh = |snapshot| Sim::restore(snapshot, Pipeline::new());
        verify_span(fresh, &from, s.applied_inputs(), to)
    };
    assert_eq!(check(&to), ShadowOutcome::Match { ticks: 20 });
    to.hash = from.hash;
    to.tables = from.tables.clone();
    let ShadowOutcome::Mismatch { tables, .. } = check(&to) else {
        panic!("a different world must not match")
    };
    assert_eq!(tables, ["clock", "fish", "id_counters"]);
}
