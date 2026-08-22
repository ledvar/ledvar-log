//! The optional file sink: append-only writes with daily rotation and dated-file retention.

use crate::time::{civil_from_epoch, days_from_civil, epoch_days, now_ms};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The resolved file-sink settings [`init`](crate::init) hands to [`FileWriter::open`] — the
/// public [`FileLog`](crate::FileLog) after `retention_days` has been validated.
pub(crate) struct FileCfg {
    pub(crate) path: PathBuf,
    pub(crate) daily: bool,
    pub(crate) keep_days: Option<u32>,
}

/// An append-only file sink that rotates by day (when configured) and prunes dated files past the
/// retention window.
pub(crate) struct FileWriter {
    base: PathBuf,
    daily: bool,
    keep_days: Option<u32>,
    current: PathBuf,
    file: std::fs::File,
}

impl FileWriter {
    pub(crate) fn open(cfg: &FileCfg) -> std::io::Result<Self> {
        let current = if cfg.daily {
            dated_path(&cfg.path, now_ms())
        } else {
            cfg.path.clone()
        };
        let file = open_append(&current)?;
        // Prune on open too, not only on a day-rollover: a one-shot process (the collector) or a
        // service restarted daily before midnight never rolls over within a run, so rollover-triggered
        // pruning alone would let dated files pile up forever despite `retention_days`.
        if cfg.daily
            && let Some(k) = cfg.keep_days
        {
            prune(&cfg.path, k, now_ms());
        }
        Ok(FileWriter {
            base: cfg.path.clone(),
            daily: cfg.daily,
            keep_days: cfg.keep_days,
            current,
            file,
        })
    }

    /// Append one already-newline-terminated record with a single `write_all` (see the sink note in
    /// `logger::write_line`).
    pub(crate) fn write_record(&mut self, record: &str) -> std::io::Result<()> {
        if self.daily {
            let want = dated_path(&self.base, now_ms());
            if want != self.current {
                self.file = open_append(&want)?;
                self.current = want;
                if let Some(k) = self.keep_days {
                    prune(&self.base, k, now_ms());
                }
            }
        }
        self.file.write_all(record.as_bytes())
    }
}

/// Verify the configured log path can be opened for appending (create + append), so a bad file sink
/// fails at `validate` time instead of degrading silently at runtime. This **creates** the file and
/// any missing parent dirs — validating a log file is not side-effect-free, by design.
pub(crate) fn check_openable(path: &Path) -> std::io::Result<()> {
    open_append(path).map(|_| ())
}

fn open_append(path: &Path) -> std::io::Result<std::fs::File> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// `/var/log/app.log` + a day → `/var/log/app-YYYY-MM-DD.log` (no extension → `app-YYYY-MM-DD`).
fn dated_path(base: &Path, epoch_ms: i64) -> PathBuf {
    let (y, m, d) = civil_from_epoch(epoch_ms);
    let date = format!("{y:04}-{m:02}-{d:02}");
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = match base.extension() {
        Some(ext) => format!("{stem}-{date}.{}", ext.to_string_lossy()),
        None => format!("{stem}-{date}"),
    };
    match base.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(name),
        _ => PathBuf::from(name),
    }
}

/// Delete dated files older than `keep_days`, matching ONLY this base's `<stem>-YYYY-MM-DD(.ext)`
/// pattern (never touches unrelated files). Best-effort.
fn prune(base: &Path, keep_days: u32, now_ms: i64) {
    let dir = match base.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = base.extension().map(|s| s.to_string_lossy().into_owned());
    let cutoff = epoch_days(now_ms) - keep_days as i64;
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in rd.flatten() {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if let Some(days) = dated_file_days(&fname, &stem, ext.as_deref())
            && days < cutoff
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Parse `<stem>-YYYY-MM-DD(.ext)` → epoch-days, or `None` if it isn't one of our dated files.
fn dated_file_days(fname: &str, stem: &str, ext: Option<&str>) -> Option<i64> {
    let rest = fname.strip_prefix(&format!("{stem}-"))?;
    let date = match ext {
        Some(e) => rest.strip_suffix(&format!(".{e}"))?,
        None => rest,
    };
    let p: Vec<&str> = date.split('-').collect();
    if p.len() != 3 || p[0].len() != 4 || p[1].len() != 2 || p[2].len() != 2 {
        return None;
    }
    Some(days_from_civil(
        p[0].parse().ok()?,
        p[1].parse().ok()?,
        p[2].parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TS: i64 = 1_780_968_225_678; // 2026-06-09T01:23:45.678Z

    #[test]
    fn writer_appends_each_record_to_the_file() {
        // Covers the non-rotating write path: open, then two appends land as two lines verbatim.
        let dir = std::env::temp_dir().join(format!("ledvar-log-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.log");
        let cfg = FileCfg {
            path: path.clone(),
            daily: false,
            keep_days: None,
        };
        let mut w = FileWriter::open(&cfg).unwrap();
        w.write_record("{\"a\":1}\n").unwrap();
        w.write_record("{\"a\":2}\n").unwrap();
        let body = std::fs::read_to_string(&path).unwrap();
        assert_eq!(body.lines().collect::<Vec<_>>(), ["{\"a\":1}", "{\"a\":2}"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_on_a_hostile_path_errs_without_panicking() {
        // `init` downgrades a bad file sink to a warning + stderr; that hinges on `open` returning
        // Err, never panicking. A directory used as a file:
        let as_dir = FileCfg {
            path: std::env::temp_dir(),
            daily: false,
            keep_days: None,
        };
        assert!(FileWriter::open(&as_dir).is_err());

        // A path whose parent is a regular file (so no child can be created under it):
        let dir = std::env::temp_dir().join(format!("ledvar-log-adv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a_file = dir.join("iamafile");
        std::fs::write(&a_file, b"x").unwrap();
        let under_a_file = FileCfg {
            path: a_file.join("child.log"),
            daily: false,
            keep_days: None,
        };
        assert!(FileWriter::open(&under_a_file).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dated_path_inserts_the_day_before_the_extension() {
        assert_eq!(
            dated_path(Path::new("/var/log/app.log"), TS),
            Path::new("/var/log/app-2026-06-09.log")
        );
        assert_eq!(dated_path(Path::new("app"), TS), Path::new("app-2026-06-09"));
    }

    #[test]
    fn prune_deletes_only_old_dated_files() {
        let dir = std::env::temp_dir().join(format!("ledvar-log-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("app.log");
        let day = 86_400_000i64;
        for back in [0, 2, 10] {
            std::fs::write(dated_path(&base, TS - back * day), b"x\n").unwrap();
        }
        std::fs::write(dir.join("keep-me.log"), b"x\n").unwrap();

        prune(&base, 5, TS); // keep 5 days → the 10-days-old one goes

        assert!(dated_path(&base, TS).exists(), "today kept");
        assert!(dated_path(&base, TS - 2 * day).exists(), "2 days old kept");
        assert!(!dated_path(&base, TS - 10 * day).exists(), "10 days old pruned");
        assert!(dir.join("keep-me.log").exists(), "unrelated file untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_with_extreme_retention_does_not_overflow() {
        // keep_days = u32::MAX drives the cutoff far negative; must be a no-op, never an overflow
        // panic (debug builds check) nor deleting today's file.
        let dir = std::env::temp_dir().join(format!("ledvar-log-prunemax-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("app.log");
        std::fs::write(dated_path(&base, TS), b"x\n").unwrap();
        prune(&base, u32::MAX, TS);
        assert!(
            dated_path(&base, TS).exists(),
            "today's file must survive max retention"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
