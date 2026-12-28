//! The events `ledvar-log` emits are a published surface, and the one nobody was watching.
//!
//! Every component that links this crate can emit them, so they reach an operator's alerting exactly
//! as a component's own events do. But each layer's catalogue test walks that layer's own `src/` — so
//! a library-emitted event is outside all of them **by construction**, and until this file existed no
//! test anywhere could notice one being renamed, added, or left undocumented.
//!
//! `logger::CATALOGUE` is what the emit sites use, so it cannot drift from them. This holds the README
//! to it.

use std::fs;

/// The catalogue, as the crate itself declares it. Kept in step with the emit sites by construction:
/// they reference the same constants.
const EVENTS: &[(&str, &str)] = &[
    ("log.init_after_use", "warn"),
    ("log.replica_unresolved", "warn"),
    ("log.retention_invalid", "warn"),
    ("log.file_unavailable", "warn"),
];

/// Event names a markdown table documents, recognised by shape rather than by heading so the
/// translated mirror works too: the second cell is the level, and nothing else in the document has one.
fn catalogued(doc: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in doc.lines().filter(|l| l.trim_start().starts_with('|')) {
        let cells: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 3 {
            continue;
        }
        let level = cells[1].trim_matches('*');
        if !matches!(level, "info" | "warn" | "error") {
            continue;
        }
        for name in cells[0].split('`').skip(1).step_by(2).filter(|t| t.contains('.')) {
            out.push((name.to_string(), level.to_string()));
        }
    }
    out.sort();
    out.dedup();
    out
}

fn expected() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = EVENTS
        .iter()
        .map(|(e, l)| ((*e).to_string(), (*l).to_string()))
        .collect();
    v.sort();
    v
}

#[test]
fn the_source_emits_exactly_the_catalogued_events() {
    // The emit sites are reachable through the constants, so a rename that skipped the catalogue would
    // not compile. What this catches is the other half: an event added with a fresh literal.
    let src =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/logger.rs")).expect("reading logger.rs");
    let mut found: Vec<String> = src
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|t| t.starts_with("log.") && !t.contains(' '))
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    let mut declared: Vec<String> = EVENTS.iter().map(|(e, _)| (*e).to_string()).collect();
    declared.sort();
    assert_eq!(
        found, declared,
        "logger.rs carries an event literal that is not in the catalogue"
    );
}

#[test]
fn the_readme_documents_exactly_what_the_crate_emits() {
    let doc =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).expect("reading README.md");
    assert_eq!(
        catalogued(&doc),
        expected(),
        "README.md's event table has drifted from what the crate emits"
    );
}

/// The Portuguese mirror is an author copy and is gitignored, so it is absent from a clone and from
/// CI. When it is present it must carry the same catalogue — a mirror that has drifted is worse than
/// no mirror, because it reads as a translation of something true.
#[test]
fn the_portuguese_mirror_carries_the_same_catalogue_when_it_exists() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/README-ptbr.md");
    let Ok(doc) = fs::read_to_string(path) else {
        return; // not in this checkout; nothing to hold to anything
    };
    assert_eq!(
        catalogued(&doc),
        expected(),
        "README-ptbr.md's event table has drifted from what the crate emits"
    );
}
