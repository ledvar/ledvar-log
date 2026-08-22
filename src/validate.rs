//! Up-front validation a component runs before `init` — currently resolving the HA `replica`
//! (an explicit config value, else the system hostname) and failing loud if neither is available.

use crate::config::LogConfig;
use crate::error::ValidationError;
use crate::file::check_openable;

/// Validate a [`LogConfig`] before `init` — the up-front check a component runs at startup (and in
/// its `--check`). Checks, and **fails loud** on:
/// - the HA `replica` (an explicit config value, else the system hostname; neither ⇒ error), so a
///   component never runs without an identity on its log lines;
/// - the file sink, when configured: the `path` must be openable for appending (creates it), so a
///   bad log path fails here instead of silently degrading to stderr at runtime.
///
/// This is the single, extensible validation hook — future checks are added here without changing
/// call sites. Unlike `init` (best-effort, never fatal at runtime), this returns an error the
/// component is expected to surface as a non-zero exit. Note it is **not** side-effect-free: a
/// configured log file (and its parent dirs) is created as part of the check.
pub fn validate(config: &LogConfig) -> Result<(), ValidationError> {
    resolve_replica(config)?;
    if let Some(file) = &config.file {
        check_openable(&file.path).map_err(|source| ValidationError::FileUnwritable {
            path: file.path.clone(),
            source,
        })?;
    }
    Ok(())
}

/// Resolve the replica identity: an explicit non-empty `config.replica`, else the system hostname
/// (read straight from the kernel on Linux — the same source the collector uses for `origin_id`).
pub(crate) fn resolve_replica(config: &LogConfig) -> Result<String, ValidationError> {
    resolve_replica_with(config.replica.as_deref(), || {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
    })
}

/// Pure core of [`resolve_replica`] with the hostname source injected, so the config-wins,
/// hostname-fallback, and fail paths are all unit-testable without touching `/proc`.
fn resolve_replica_with(
    config_replica: Option<&str>,
    hostname: impl FnOnce() -> std::io::Result<String>,
) -> Result<String, ValidationError> {
    if let Some(r) = config_replica
        && !r.is_empty()
    {
        return Ok(r.to_string());
    }
    match hostname() {
        Ok(h) => {
            let h = h.trim();
            if h.is_empty() {
                Err(ValidationError::ReplicaUnresolved(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "system hostname is empty",
                )))
            } else {
                Ok(h.to_string())
            }
        }
        Err(e) => Err(ValidationError::ReplicaUnresolved(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replica_prefers_config_value_over_hostname() {
        // config wins — and the hostname source is not even consulted (the closure would panic).
        let got = resolve_replica_with(Some("gw-2"), || panic!("hostname must not be read")).unwrap();
        assert_eq!(got, "gw-2");
    }

    #[test]
    fn replica_empty_config_falls_back_to_hostname() {
        let got = resolve_replica_with(Some(""), || Ok("host-1".to_string())).unwrap();
        assert_eq!(got, "host-1");
    }

    #[test]
    fn replica_no_config_uses_hostname_trimmed() {
        let got = resolve_replica_with(None, || Ok("host-1\n".to_string())).unwrap();
        assert_eq!(got, "host-1");
    }

    #[test]
    fn replica_fails_loud_when_hostname_unreadable() {
        let e = resolve_replica_with(None, || {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no /proc"))
        })
        .unwrap_err();
        assert!(matches!(e, ValidationError::ReplicaUnresolved(_)));
    }

    #[test]
    fn replica_fails_loud_when_hostname_empty() {
        let e = resolve_replica_with(None, || Ok("  \n".to_string())).unwrap_err();
        assert!(matches!(e, ValidationError::ReplicaUnresolved(_)));
    }

    #[test]
    fn validate_ok_with_explicit_replica() {
        // Deterministic (no /proc dependency): an explicit replica always validates.
        let cfg = LogConfig {
            replica: Some("police-1".to_string()),
            ..LogConfig::default()
        };
        assert!(validate(&cfg).is_ok());
    }

    #[test]
    fn validate_opens_a_writable_file() {
        let dir = std::env::temp_dir().join(format!("ledvar-log-val-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.jsonl");
        let cfg = LogConfig {
            replica: Some("r".to_string()),
            file: Some(crate::config::FileLog {
                path: path.clone(),
                retention_days: None,
            }),
            ..LogConfig::default()
        };
        assert!(validate(&cfg).is_ok());
        assert!(path.exists(), "validate must open (create) the configured file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_fails_loud_on_an_unwritable_file() {
        // Hostile file sink: the path's parent is a regular file, so nothing can be created under it.
        let dir = std::env::temp_dir().join(format!("ledvar-log-valbad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a_file = dir.join("iamafile");
        std::fs::write(&a_file, b"x").unwrap();
        let cfg = LogConfig {
            replica: Some("r".to_string()),
            file: Some(crate::config::FileLog {
                path: a_file.join("child.jsonl"),
                retention_days: None,
            }),
            ..LogConfig::default()
        };
        assert!(matches!(
            validate(&cfg),
            Err(ValidationError::FileUnwritable { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn cfg_with_file(path: std::path::PathBuf) -> LogConfig {
        LogConfig {
            replica: Some("r".to_string()),
            file: Some(crate::config::FileLog {
                path,
                retention_days: None,
            }),
            ..LogConfig::default()
        }
    }

    #[test]
    fn validate_rejects_hostile_file_paths_without_panicking() {
        // empty path
        assert!(matches!(
            validate(&cfg_with_file("".into())),
            Err(ValidationError::FileUnwritable { .. })
        ));
        // an existing directory used as a file
        assert!(matches!(
            validate(&cfg_with_file(std::env::temp_dir())),
            Err(ValidationError::FileUnwritable { .. })
        ));
        // a symlink that points at itself → ELOOP on open
        let dir = std::env::temp_dir().join(format!("ledvar-log-loop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let loop_link = dir.join("loop");
        std::os::unix::fs::symlink(&loop_link, &loop_link).unwrap();
        assert!(matches!(
            validate(&cfg_with_file(loop_link)),
            Err(ValidationError::FileUnwritable { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
