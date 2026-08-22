//! End-to-end test of the public API: `validate` → `init` → emit → file sink.
//!
//! `init` sets process-global state, so this lives in its own test binary and drives one flow —
//! exercising the real glue the in-module unit tests can't reach: init stamping the line with
//! `component`/`replica`, the verbosity threshold gating emission, and the sink dispatch actually
//! writing a contract line to the file.

use ledvar_log::{FileLog, Level, LogConfig, debug, error, info, init, validate};

#[test]
fn init_then_emit_writes_contract_lines_to_the_file_sink() {
    let dir = std::env::temp_dir().join(format!("ledvar-log-emit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.jsonl");

    let cfg = LogConfig {
        level: Level::Info,
        console: false, // file-only, so the assertions read a deterministic file (no stderr noise)
        replica: Some("gw-7".to_string()),
        file: Some(FileLog {
            path: path.clone(),
            retention_days: None,
        }),
    };

    validate(&cfg).expect("an explicit replica validates");
    init("ledvar-gateway", cfg);

    info("gateway.forwarded", "relayed")
        .origin("srv-1")
        .correlation_id("c-1")
        .emit();
    debug("gateway.trace", "verbose").emit(); // below the info threshold → must NOT appear
    error("peer.unreachable", "down").target("police-1").emit();

    let body = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "info + error emitted, debug filtered; got:\n{body}"
    );

    let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first["component"], "ledvar-gateway");
    assert_eq!(first["replica"], "gw-7");
    assert_eq!(first["level"], "info");
    assert_eq!(first["event"], "gateway.forwarded");
    assert_eq!(first["message"], "relayed");
    assert_eq!(first["origin"], "srv-1");
    assert_eq!(first["correlation_id"], "c-1");
    // a real timestamp was stamped (not the test's fixed 0)
    assert!(first["timestamp"].as_str().unwrap().ends_with('Z'));

    let second: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(second["level"], "error");
    assert_eq!(second["event"], "peer.unreachable");
    assert_eq!(second["target"], "police-1");
    assert_eq!(second["replica"], "gw-7");

    let _ = std::fs::remove_dir_all(&dir);
}
