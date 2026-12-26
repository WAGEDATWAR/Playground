//! Moved from `rng.rs` with the kernel extraction (X1, D-092): the kernel scans its own source, this scans
//! the game crate. Shipped code must name its RNG streams through `Streams` (or the event and pack forms), never
//! `Stream::Raw`, and must not declare a stream outside the registry in `rng.rs`.

use std::path::{Path, PathBuf};

fn visit(dir: &Path, out: &mut Vec<PathBuf>) {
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

#[test]
fn raw_streams_do_not_appear_in_shipped_code() {
    let mut files = Vec::new();
    visit(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.len() > 10, "the scan should find the source tree");
    let mut offenders = Vec::new();
    for f in files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "tests.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        let shipped = text.split("#[cfg(test)]").next().unwrap_or("");
        if shipped.contains("Stream::Raw(")
            || (name != "rng.rs" && shipped.contains("StreamId::new("))
        {
            offenders.push(f.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "unregistered random streams in shipped code: {offenders:?}"
    );
}
