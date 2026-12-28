//! The process-wide logger: frozen [`Settings`], one-time [`init`], and the sink dispatch that
//! writes a rendered line to stderr and/or the file sink. Best-effort — never fatal at runtime.

use crate::config::LogConfig;
use crate::event::warn;
use crate::file::{FileCfg, FileWriter};
use crate::level::Level;
use crate::validate::resolve_replica;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// The frozen settings a line is stamped with. Set once by [`init`]; read by every `emit()`.
pub(crate) struct Settings {
    pub(crate) component: String,
    pub(crate) replica: Option<String>,
    pub(crate) threshold: u8,
    pub(crate) to_stderr: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            component: "ledvar".to_string(),
            replica: None,
            threshold: Level::Info.verbosity(),
            to_stderr: true,
        }
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static FILE_SINK: OnceLock<Mutex<FileWriter>> = OnceLock::new();

/// Configure logging once at startup with `component` (the emitting layer's name) and a
/// [`LogConfig`]. Safe to call once; later calls are ignored. Best-effort and **never fatal**: a
/// file that cannot be opened, an invalid `retention_days`, or an unresolvable `replica` all
/// downgrade gracefully (a warning, never a panic). Call [`validate`](crate::validate) first if an
/// unresolvable `replica` should instead stop the process.
pub fn init(component: &str, config: LogConfig) {
    // Fast path: already initialized — don't repeat side effects (opening the file sink).
    if SETTINGS.get().is_some() {
        warn(EV_INIT_AFTER_USE, INIT_AFTER_USE_MSG).emit();
        return;
    }

    // Resolve the replica up front. `validate()` is where this fails loud; here it is best-effort,
    // so an unresolved replica becomes `None` (omitted from the line) plus a warning below.
    let replica = resolve_replica(&config).ok();
    let replica_missing = replica.is_none();

    // Open the file sink FIRST — before freezing Settings — so we know whether it actually worked.
    // A requested-but-failed file must not leave the process with no sink and no way to say so.
    let mut warnings: Vec<(&'static str, String)> = Vec::new();
    let mut file_active = false;
    if let Some(file) = &config.file {
        // retention_days must be >= 2 (never delete the current day). 0/1 → ignore (single file).
        let keep_days = match file.retention_days {
            Some(n) if n >= 2 => Some(n),
            Some(n) => {
                warnings.push((
                    EV_RETENTION_INVALID,
                    format!("retention_days = {n} must be >= 2; logging to a single file (no rotation)"),
                ));
                None
            }
            None => None,
        };
        let fc = FileCfg {
            path: file.path.clone(),
            daily: keep_days.is_some(),
            keep_days,
        };
        match FileWriter::open(&fc) {
            Ok(fw) => {
                let _ = FILE_SINK.set(Mutex::new(fw));
                file_active = true;
            }
            Err(e) => warnings.push((
                EV_FILE_UNAVAILABLE,
                format!(
                    "cannot open log file {}: {e}; using stderr only",
                    file.path.display()
                ),
            )),
        }
    }

    let to_stderr = effective_to_stderr(config.console, config.file.is_some(), file_active);

    if SETTINGS
        .set(Settings {
            component: component.to_string(),
            replica,
            threshold: config.level.verbosity(),
            to_stderr,
        })
        .is_err()
    {
        // Lost a race with a concurrent init() (the fast path above missed it); surface it.
        warn(EV_INIT_AFTER_USE, INIT_AFTER_USE_MSG).emit();
        return;
    }

    if replica_missing {
        warn(
            EV_REPLICA_UNRESOLVED,
            "no `replica` in the config and the system hostname could not be read; log lines will \
             omit `replica` — call validate() before init() to fail fast instead",
        )
        .emit();
    }
    for (event, msg) in warnings {
        warn(event, msg).emit();
    }
}

/// Every event this crate can emit, and the level it emits at.
///
/// These reach the log of **every** component that links `ledvar-log`, so they belong to an operator's
/// alerting exactly as much as a component's own events do — and nothing was documenting them. Each
/// layer's catalogue test walks that layer's own `src/`, so a library-emitted event is outside all of
/// them by construction. The array is what the emit sites use, so it cannot drift from them, and
/// `the_documented_catalogue_matches_this_list` holds the README to it.
pub(crate) const CATALOGUE: &[(&str, &str)] = &[
    ("log.init_after_use", "warn"),
    ("log.replica_unresolved", "warn"),
    ("log.retention_invalid", "warn"),
    ("log.file_unavailable", "warn"),
];

/// Index into [`CATALOGUE`] — used at the emit sites so a rename moves both together.
pub(crate) const EV_INIT_AFTER_USE: &str = CATALOGUE[0].0;
pub(crate) const EV_REPLICA_UNRESOLVED: &str = CATALOGUE[1].0;
pub(crate) const EV_RETENTION_INVALID: &str = CATALOGUE[2].0;
pub(crate) const EV_FILE_UNAVAILABLE: &str = CATALOGUE[3].0;

const INIT_AFTER_USE_MSG: &str = "logging was already initialized (init called twice, or a line logged before init); this \
     configuration is ignored — call init() once, before any log line";

/// Whether stderr is a sink. On when the operator asked for it (`console`), OR — as an emergency —
/// when a file sink was requested but failed to open and there is thus no other sink: a logging
/// failure is never silent, even under `console = false`.
fn effective_to_stderr(console: bool, file_requested: bool, file_active: bool) -> bool {
    console || (file_requested && !file_active)
}

/// The frozen settings, defaulting on first use if a line is logged before [`init`].
pub(crate) fn cfg() -> &'static Settings {
    SETTINGS.get_or_init(Settings::default)
}

/// Write a rendered line to the configured sinks. Best-effort: a failed write is swallowed —
/// logging must never crash or block the caller.
///
/// One record = **one** `write(2)`: the body and its `\n` are joined into a single buffer and written
/// with `write_all`, not as two `writeln!` syscalls. Under `O_APPEND` each `write` is positioned
/// atomically, so for records below `PIPE_BUF` (4 KiB on Linux) two processes sharing a file can never
/// interleave a JSON body with another's newline.
pub(crate) fn write_line(line: &str) {
    let c = cfg();
    let mut record = String::with_capacity(line.len() + 1);
    record.push_str(line);
    record.push('\n');
    if c.to_stderr {
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(record.as_bytes());
    }
    if let Some(mx) = FILE_SINK.get()
        && let Ok(mut fw) = mx.lock()
    {
        let _ = fw.write_record(&record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_stays_on_when_console_true() {
        assert!(effective_to_stderr(true, false, false));
        assert!(effective_to_stderr(true, true, true));
    }

    #[test]
    fn stderr_off_when_console_false_and_no_failed_sink() {
        assert!(!effective_to_stderr(false, false, false)); // console off, no file
        assert!(!effective_to_stderr(false, true, true)); // file works → stderr not needed
    }

    #[test]
    fn stderr_forced_on_when_file_requested_but_failed() {
        // The silent-drop fix: console off + file requested + file failed → emergency stderr, so the
        // `log.file_unavailable` warning is never lost.
        assert!(effective_to_stderr(false, true, false));
    }
}
