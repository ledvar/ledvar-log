//! Severity levels — the `level` field and the verbosity threshold that gates emission.

use serde::{Deserialize, Serialize};

/// Severity level. Serializes lowercase; an event is emitted when its verbosity ≤ the threshold.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Something failed.
    Error,
    /// Something noteworthy that is not a failure.
    #[serde(alias = "warning")]
    Warn,
    /// Normal operational events (the default threshold).
    #[default]
    Info,
    /// Verbose detail.
    Debug,
    /// Very verbose, step-level detail (more verbose than `debug`).
    Trace,
}

impl Level {
    /// Higher = more verbose. An event passes when its verbosity ≤ the configured threshold.
    pub(crate) fn verbosity(self) -> u8 {
        match self {
            Level::Error => 0,
            Level::Warn => 1,
            Level::Info => 2,
            Level::Debug => 3,
            Level::Trace => 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_deserializes_with_aliases_and_default() {
        #[derive(Deserialize)]
        struct W {
            #[serde(default)]
            level: Level,
        }
        assert_eq!(
            serde_json::from_str::<W>(r#"{"level":"warning"}"#).unwrap().level,
            Level::Warn
        );
        assert_eq!(
            serde_json::from_str::<W>(r#"{"level":"debug"}"#).unwrap().level,
            Level::Debug
        );
        assert_eq!(
            serde_json::from_str::<W>(r#"{"level":"trace"}"#).unwrap().level,
            Level::Trace
        );
        assert_eq!(serde_json::from_str::<W>("{}").unwrap().level, Level::Info);
        // default
    }
}
