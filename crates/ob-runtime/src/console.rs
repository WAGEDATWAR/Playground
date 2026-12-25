//! Feeding the developer console from the simulation (milestone 1.3a).

use ob_content::events::EventCatalog;
use ob_host::{Console, Severity};
use ob_kernel::event::Event;

/// Writes `events` to the console at their severities in `catalog`, as source `sim`. Debug-level events are
/// skipped (and not even formatted) unless the console wants them.
pub fn push_events(console: &Console, catalog: &EventCatalog, events: &[Event]) {
    for e in events {
        if catalog.severity_of(&e.kind) == Severity::Debug && !console.wants_debug() {
            continue;
        }
        let (sev, text) = catalog.console_line(e);
        console.push(sev, "sim", Some(e.tick), &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::orchard_events;
    use ob_kernel::canon::Canon;

    fn ev(kind: &str) -> Event {
        Event::new(5, kind, Canon::map::<String>([]))
    }

    #[test]
    fn events_arrive_at_their_severity_and_debug_waits_for_a_developer() {
        let c = Console::new();
        let push = |events: &[Event]| push_events(&c, orchard_events(), events);
        push(&[ev("rain.fell"), ev("input_rejected")]);
        let got = c.since(0);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].severity, got[0].tick), (Severity::Warn, Some(5)));
        c.set_wants_debug(true);
        push(&[ev("rain.fell")]);
        assert_eq!(c.since(0).pop().unwrap().line(), "[Debug]: rain.fell");
    }
}
