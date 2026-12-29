//! Error type for up-front validation. Hand-rolled (no `thiserror`) to keep the dependency surface
//! minimal — this crate is embedded by every operational component.

use std::path::PathBuf;

/// A problem [`validate`](crate::validate) found that must stop startup. Best-effort runtime
/// logging never produces this — only the up-front check a component runs before `init`.
/// `#[non_exhaustive]` so new checks can be added without a breaking change (additive-only).
#[derive(Debug)]
#[non_exhaustive]
pub enum ValidationError {
    /// No usable `replica` in the config and the system hostname could not be read, so a log line
    /// would have no HA identity. The operator must set `replica` in the config.
    ReplicaUnresolved(std::io::Error),
    /// The configured log file could not be opened for appending, so file logging would fail at
    /// runtime. Fix the path/permissions, or disable the file sink.
    FileUnwritable {
        /// The configured path that could not be opened.
        path: PathBuf,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// `retention_days` was set to a value that cannot rotate. Rotation keeps one file per day and
    /// never deletes the current one, so it needs at least two days to mean anything; `0` and `1`
    /// have no documented meaning. `init` degrades them to a single un-rotated file with a warning,
    /// which is precisely the silent degradation this check exists to prevent — a file that grows
    /// forever under a setting the operator wrote to bound it.
    RetentionTooSmall {
        /// The configured value.
        days: u32,
    },
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValidationError::ReplicaUnresolved(e) => write!(
                f,
                "no `replica` set and reading the system hostname failed ({e}); \
                 set `replica` in the config"
            ),
            ValidationError::FileUnwritable { path, source } => write!(
                f,
                "cannot open the configured log file {}: {source}",
                path.display()
            ),
            ValidationError::RetentionTooSmall { days } => write!(
                f,
                "retention_days = {days} cannot rotate: rotation keeps one file per day and never \
                 deletes the current one, so it needs at least 2. Use 2 or more, or omit \
                 retention_days for a single file with no rotation"
            ),
        }
    }
}

impl std::error::Error for ValidationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ValidationError::ReplicaUnresolved(e) => Some(e),
            ValidationError::FileUnwritable { source, .. } => Some(source),
            ValidationError::RetentionTooSmall { .. } => None,
        }
    }
}
