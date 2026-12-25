use super::*;
use crate::canon::json;
use crate::toy::{pond, Ponds, Rain, Stock, FISH};

fn stock(actor: Option<u32>, grams: i64) -> SimInput<Ponds> {
    SimInput::Command {
        actor: actor.map(|n| EntityId::new(FISH, n)),
        cmd: Stock(grams),
    }
}

fn quarantine(actor: Option<u32>, pack: &str, reason: &str) -> SimInput<Ponds> {
    SimInput::Kernel {
        actor: actor.map(|n| EntityId::new(FISH, n)),
        cmd: KernelCommand::QuarantinePack {
            pack: pack.into(),
            reason: reason.into(),
        },
    }
}

/// These forms are in saved logs: a change makes old logs unreadable.
#[test]
fn the_logged_form_is_pinned_and_reads_back() {
    for (input, form) in [
        (
            stock(None, 5),
            r#"{"actor":null,"cmd":{"grams":5,"type":"stock"},"kind":"command"}"#,
        ),
        (
            quarantine(Some(3), "koi", "slow"),
            r#"{"actor":"fish_3","cmd":{"pack":"koi","reason":"slow","type":"quarantine_pack"},"kind":"command"}"#,
        ),
        (
            SimInput::SettingChange(Rain(2)),
            r#"{"change":2,"kind":"setting"}"#,
        ),
    ] {
        assert_eq!(input.to_canon().to_canonical_string(), form);
        let stamped = StampedInput {
            tick: 4,
            seq: 9,
            input,
        };
        let back = StampedInput::from_canon(&stamped.to_canon()).unwrap();
        assert_eq!(back, stamped);
    }
}

#[test]
fn malformed_inputs_are_refused() {
    for bad in [
        r#"{"kind":"teleport"}"#,
        r#"{"kind":"command","actor":"pawn_1","cmd":{"type":"stock","grams":1}}"#,
        r#"{"kind":"command","actor":null,"cmd":{"type":"stock"}}"#,
        r#"{"kind":"command","actor":null,"cmd":{"type":"quarantine_pack","pack":"koi"}}"#,
        r#"{"kind":"command","actor":null,"cmd":{"type":"quarantine_pack","pack":1,"reason":""}}"#,
        r#"{"kind":"setting","change":"wet"}"#,
        r#"{"kind":"setting"}"#,
    ] {
        let c = json::parse(bad).unwrap();
        assert!(SimInput::<Ponds>::from_canon(&c).is_err(), "{bad}");
    }
}

/// Every kernel type name decodes as a kernel command, so a game's command can never take its place.
#[test]
fn kernel_type_names_are_the_kernels() {
    for t in KernelCommand::TYPES {
        let c = Canon::map([("type", Canon::str(t))]);
        let err = KernelCommand::from_canon(&c).unwrap_err();
        assert!(!err.0.contains("unknown command"), "{t}: {}", err.0);
    }
    let c = Canon::map([("type", Canon::str("stock"))]);
    assert!(KernelCommand::from_canon(&c).is_err());
}

#[test]
fn settings_come_first_then_commands_of_both_sorts_by_actor_and_sequence() {
    let mut q = InputQueue::new();
    for input in [
        stock(Some(2), 1),
        quarantine(Some(1), "koi", ""),
        stock(None, 1),
        quarantine(None, "koi", ""),
        SimInput::SettingChange(Rain(1)),
        stock(Some(1), 1),
    ] {
        q.submit(0, 7, input).unwrap();
    }
    q.submit(0, 8, stock(None, 9)).unwrap();
    let restored = {
        let (pending, next) = q.snapshot();
        InputQueue::restore(next, pending)
    };
    for mut q in [q, restored] {
        let order: Vec<u64> = q.drain_for(7).iter().map(|s| s.seq).collect();
        assert_eq!(order, [4, 2, 3, 1, 5, 0]);
        assert_eq!(q.len(), 1);
        assert!(q.submit(9, 8, stock(None, 1)).is_err(), "in the past");
    }
}

#[test]
fn a_recorded_watchdog_verdict_quarantines_the_pack_once() {
    let mut w = pond(&[]);
    let mut events = Vec::new();
    let q = quarantine(None, "slowpoke", "system slowpoke.spin ran for 2500 ms");
    q.apply(&mut w, None, 40, &mut events);
    assert!(w.ext.is_quarantined("slowpoke"));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "script.quarantined");
    // Applying it again (a replay that also tripped, say) changes nothing more.
    q.apply(&mut w, None, 41, &mut events);
    assert_eq!(events.len(), 1);
    let before = w.clone();
    for (pack, reason) in [
        ("", "x".to_owned()),
        ("koi", "x".repeat(401)),
        (&*"k".repeat(65), String::new()),
    ] {
        quarantine(None, pack, &reason).apply(&mut w, None, 42, &mut events);
        assert_eq!(events.pop().unwrap().kind, "input_rejected");
    }
    assert_eq!(w, before);
}
