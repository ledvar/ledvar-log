//! The log configuration a component embeds in its own config file (derives `Deserialize`).

use crate::level::Level;
use serde::Deserialize;
use std::path::PathBuf;

/// How a component wants to log. Embeddable in a component's own config (derives `Deserialize`).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogConfig {
    /// Verbosity threshold (default `info`). `error`/`warn` always pass.
    pub level: Level,
    /// Write events to stderr (default `true`). Set false to silence the console (e.g. file-only).
    pub console: bool,
    /// This layer's HA replica identity (e.g. `gateway-1`). Stamped on every line as `replica` so
    /// logs from several copies of one layer are distinguishable. When unset, `validate`/`init`
    /// fall back to the system hostname; if that is also unavailable, `validate` fails. An empty
    /// string is treated as unset (falls back to the hostname).
    pub replica: Option<String>,
    /// Optional file sink (with daily rotation + retention — see [`FileLog`]).
    pub file: Option<FileLog>,
}

impl Default for LogConfig {
    fn default() -> Self {
        LogConfig {
            level: Level::Info,
            console: true,
            replica: None,
            file: None,
        }
    }
}

/// File-sink settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileLog {
    /// Destination path. Its parent is created if missing.
    pub path: PathBuf,
    /// When set, **rotate daily** (`<stem>-YYYY-MM-DD.<ext>`) and delete dated files older than `N`
    /// days. **Must be ≥ 2** (so the current day is never deleted); `0`/`1` are ignored with a
    /// warning. When absent, a single file is appended forever (no rotation).
    #[serde(default)]
    pub retention_days: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_config_defaults() {
        let c = LogConfig::default();
        assert_eq!(c.level, Level::Info);
        assert!(c.console);
        assert!(c.replica.is_none());
        assert!(c.file.is_none());
    }

    #[test]
    fn hostile_config_is_rejected_at_deserialize() {
        // The config comes from an operator-written file — a bad one must fail to parse, not panic
        // or silently coerce. (`serde_json` stands in for whatever format the consumer uses.)
        assert!(serde_json::from_str::<LogConfig>(r#"{"bogus":1}"#).is_err()); // unknown field
        assert!(serde_json::from_str::<LogConfig>(r#"{"level":"loud"}"#).is_err()); // bad level
        assert!(serde_json::from_str::<LogConfig>(r#"{"console":"yes"}"#).is_err()); // wrong type
        // negative / non-integer retention_days (u32)
        assert!(serde_json::from_str::<LogConfig>(r#"{"file":{"path":"x","retention_days":-1}}"#).is_err());
        // unknown field inside [file]
        assert!(serde_json::from_str::<LogConfig>(r#"{"file":{"path":"x","bogus":1}}"#).is_err());
        // file sink with no path
        assert!(serde_json::from_str::<LogConfig>(r#"{"file":{"retention_days":3}}"#).is_err());
        // a well-formed config still parses, defaults filling the rest
        let ok: LogConfig = serde_json::from_str(r#"{"level":"warn","file":{"path":"x"}}"#).unwrap();
        assert_eq!(ok.level, Level::Warn);
        assert!(ok.console); // defaulted
        assert!(ok.file.is_some());
    }
}
