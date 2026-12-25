//! The store alone. Writes, hashing and restoring on a world are tested in `crate::world`.

use super::*;

#[test]
fn errors_accumulate_into_a_quarantine_inside_a_window() {
    let mut s = ExtStore::new();
    assert!(!s.record_error("p", 10, 3, 100, false));
    assert!(!s.record_error("p", 20, 3, 100, false));
    assert!(
        s.record_error("p", 30, 3, 100, false),
        "the third error inside the window quarantines"
    );
    assert!(s.is_quarantined("p"));
    assert!(
        !s.record_error("p", 31, 3, 100, false),
        "already quarantined"
    );
    // Old errors fall out of the window.
    assert!(!s.record_error("q", 10, 3, 50, false));
    assert!(!s.record_error("q", 20, 3, 50, false));
    assert!(!s.record_error("q", 200, 3, 50, false));
    assert!(!s.is_quarantined("q"));
    // A load failure quarantines at once.
    assert!(s.record_error("r", 5, 3, 50, true));
    s.clear_health("r");
    assert!(!s.is_quarantined("r") && s.health("r").is_none());
}
