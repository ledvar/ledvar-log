//! Concurrency stress: many threads emit at once. The per-process `Mutex` around the file sink plus
//! the single atomic `write_all` per record must keep every line intact and complete under
//! contention — no torn, interleaved, or dropped lines.

use ledvar_log::{FileLog, Level, LogConfig, info, init};
use serde_json::Value;

#[test]
fn concurrent_emits_produce_intact_lines() {
    let dir = std::env::temp_dir().join(format!("ledvar-log-conc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.jsonl");

    init(
        "ledvar-conc",
        LogConfig {
            level: Level::Info,
            console: false,
            replica: Some("r".to_string()),
            file: Some(FileLog {
                path: path.clone(),
                retention_days: None,
            }),
        },
    );

    let threads = 8;
    let per_thread = 200;
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            std::thread::spawn(move || {
                for i in 0..per_thread {
                    info("conc.line", "payload").field("t", t).field("i", i).emit();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }

    let body = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(
        lines.len(),
        threads * per_thread,
        "lines were lost or torn under contention"
    );
    for l in &lines {
        let _: Value = serde_json::from_str(l).expect("a line was torn/interleaved");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
