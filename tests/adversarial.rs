//! Adversarial pass: feed hostile input through the real `init → emit → file sink` pipeline and
//! prove the contract holds — no log-injection (one JSON object per line, always), no top-level
//! spoofing via `fields`, and no panic on nasty values. One test binary, one `init`, many attacks.

use ledvar_log::{FileLog, Level, LogConfig, info, init};
use serde_json::Value;

#[test]
fn hostile_input_cannot_break_the_line_contract() {
    let dir = std::env::temp_dir().join(format!("ledvar-log-adv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.jsonl");

    let cfg = LogConfig {
        level: Level::Trace, // let everything through so line-count == emit-count
        console: false,
        replica: Some("real-replica".to_string()),
        file: Some(FileLog {
            path: path.clone(),
            retention_days: None,
        }),
    };
    init("ledvar-adversary", cfg);

    // Each of these is one emit(); after all of them the file MUST have exactly this many lines.
    let attacks = 11;

    // 1. newline + a forged JSON object inside the message — the classic log-injection.
    info(
        "adv.inject",
        "legit line\n{\"forged\":\"evil\",\"level\":\"error\"}",
    )
    .emit();
    // 2. quotes and backslashes.
    info("adv.quote", "he said \"hi\" and a \\ backslash").emit();
    // 3. control chars incl. NUL and ESC.
    info("adv.control", "tab\tnul\0esc\u{1b}end").emit();
    // 4. newlines smuggled through the optional string fields.
    info("adv.field_inject", "x")
        .origin("a\nb")
        .target("c\nd")
        .correlation_id("e\nf")
        .emit();
    // 5. try to spoof top-level fields via `fields` — must land under `fields`, never override.
    info("adv.spoof", "x")
        .field("component", "SPOOF")
        .field("level", "error")
        .field("timestamp", "1999")
        .field("replica", "SPOOF")
        .emit();
    // 6. duplicate field key.
    info("adv.dup", "x")
        .field("k", "first")
        .field("k", "second")
        .emit();
    // 7. non-finite float field values.
    info("adv.nan", "x")
        .field("nan", f64::NAN)
        .field("inf", f64::INFINITY)
        .emit();
    // 8. a huge message (well over PIPE_BUF) — single writer, so still one line.
    info("adv.huge", "A".repeat(200_000)).emit();
    // 9. unicode: RTL override, emoji, accents.
    info("adv.unicode", "\u{202e}reversed 🔥 café naïve").emit();
    // 10. everything empty: empty event key, empty message, empty field key.
    info("", "").field("", "").emit();

    // 11. the line breaks JSON does NOT escape: NEL, LINE SEPARATOR, PARAGRAPH SEPARATOR. Valid raw
    //     inside a JSON string, and a new line to any reader that splits on Unicode line boundaries.
    //     The list is the crate's own, not a copy: a character added there is attacked here too.
    let unicode_breaks = ledvar_log::UNICODE_LINE_BREAKS;
    let smuggled: String = unicode_breaks.iter().flat_map(|c| ['x', *c]).collect();
    info("adv.unicode_breaks", smuggled.clone())
        .origin(smuggled.clone())
        .field(&smuggled, smuggled.clone())
        .emit();

    let body = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = body.lines().collect();

    // 11. none of them reached the file raw — so a reader splitting on them counts the same lines.
    assert!(
        !body.contains(unicode_breaks),
        "a Unicode line break was written raw: one event would read as several lines"
    );

    // The load-bearing anti-injection invariant: N emits → exactly N lines.
    assert_eq!(lines.len(), attacks, "a hostile input forged extra lines");

    // Every line must be a single well-formed JSON object.
    let objs: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l).expect("every emitted line must be valid JSON"))
        .collect();
    let by_event = |ev: &str| objs.iter().find(|o| o["event"] == ev).unwrap();

    // 1. the forged object is a string inside `message`, not a real key or a new line.
    let inject = by_event("adv.inject");
    assert!(inject.get("forged").is_none(), "forged key leaked to top level");
    assert!(inject["message"].as_str().unwrap().contains("forged"));
    assert_eq!(inject["level"], "info"); // NOT the forged "error"

    // 5. spoof attempt is quarantined under `fields`; top level is the real values.
    let spoof = by_event("adv.spoof");
    assert_eq!(spoof["component"], "ledvar-adversary");
    assert_eq!(spoof["level"], "info");
    assert_eq!(spoof["replica"], "real-replica");
    assert!(spoof["timestamp"].as_str().unwrap().ends_with('Z'));
    assert_eq!(spoof["fields"]["component"], "SPOOF");
    assert_eq!(spoof["fields"]["level"], "error");
    assert_eq!(spoof["fields"]["replica"], "SPOOF");

    // 6. duplicate key collapses to one entry (last wins), no crash.
    let dup = by_event("adv.dup");
    assert_eq!(dup["fields"].as_object().unwrap().len(), 1);
    assert_eq!(dup["fields"]["k"], "second");

    // 7. non-finite floats did not panic; they serialize to null (or are dropped → still null on read).
    let nan = by_event("adv.nan");
    assert!(nan["fields"]["nan"].is_null());
    assert!(nan["fields"]["inf"].is_null());

    // 9. unicode round-trips intact and stayed on one line.
    let uni = by_event("adv.unicode");
    assert!(uni["message"].as_str().unwrap().contains("café naïve"));

    // 11. and a JSON reader gets the original characters back, key included.
    let breaks = by_event("adv.unicode_breaks");
    assert_eq!(breaks["message"], smuggled.as_str());
    assert_eq!(breaks["origin"], smuggled.as_str());
    assert_eq!(breaks["fields"][&smuggled], smuggled.as_str());

    // 10. empty everything is still a valid object with an empty event.
    let empty = objs.iter().find(|o| o["event"] == "").unwrap();
    assert_eq!(empty["message"], "");

    let _ = std::fs::remove_dir_all(&dir);
}
