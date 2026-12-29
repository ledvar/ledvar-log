//! `ledvar-log` — the Ledvar structured-log contract (the operational journal shared by every
//! operational component: collector, gateway, police, alert). The protocol crate (`ledvar-rs`)
//! does not use it — it returns data to its caller and does no operational logging.
//!
//! Every component emits operational events as **one JSON object per line**. The default sink is
//! **stderr** — stdout is reserved for data (snapshot payloads), so logs never corrupt a `--stdout`
//! pipe. JSON lines ingest natively into Loki, Vector, Datadog, etc.; the fields below are the
//! stable contract:
//!
//! ```json
//! {
//!   "timestamp":      "2026-06-22T01:23:45.678Z",  // RFC3339 UTC, millisecond precision
//!   "level":          "info",                       // trace | debug | info | warn | error
//!   "component":      "ledvar-collector",           // which layer emitted (one binary per layer)
//!   "replica":        "gw-2",                        // optional: which HA replica (see below)
//!   "event":          "collector.completed",        // dotted, machine-routable key (stable)
//!   "message":        "collected and validated",    // human-readable text
//!   "origin":         "srv-1",                       // optional: the observed host/account/cluster
//!   "target":         "/etc/ssh/sshd_config",        // optional: the resource the event is about
//!   "correlation_id": "c-9f3a2b",                    // optional: trace one flow across layers
//!   "error":          "permission denied",           // optional: present on warn/error
//!   "fields":         { "provider": "sysctl", "nodes": 12 }  // optional: layer-specific context
//! }
//! ```
//!
//! Contract rules (so dashboards/alerts built on one component keep working for the next). The
//! contract is **additive-only**: a new field or `event` key may be added, but an existing one is
//! **never** renamed, removed, or repurposed — change the `message`, not the key. A golden test
//! pins the exact top-level key set so a destructive change breaks the build.
//! - `timestamp`, `level`, `component`, `event`, `message` are ALWAYS present.
//! - `event` is a stable dotted key (`<area>.<outcome>`); `component` carries the layer, so the
//!   area is the subsystem/concern (`lifecycle.started` is shared by every layer).
//! - `replica`/`origin`/`target`/`correlation_id`/`error`/`fields` are optional and omitted when
//!   empty. Anything layer-specific (a collector's `provider`, a gateway's `peer`) goes in
//!   `fields` — only concepts every layer shares earn a top-level field.
//! - `replica` is the HA replica identity (which copy of a layer is emitting: `gw-2`). It is
//!   resolved once at startup: an explicit `LogConfig.replica`, else the system hostname; if
//!   neither is available, [`validate`] fails so the component refuses to start without an
//!   identity. `correlation_id` is generated at a flow's start and propagated across layers to
//!   trace a fact/request end-to-end.
//!
//! Unlike most log frameworks this is **config-driven, not env-driven**: a component builds a
//! [`LogConfig`] (e.g. from its own config file), calls [`validate`] at startup (surfacing any
//! error as a non-zero exit), then [`init`] once. The crate is deliberately dependency-light
//! (serde + std). A logging-subsystem problem at runtime is a warning, never fatal — the up-front
//! [`validate`] is the only place logging setup can stop the process.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod config;
mod error;
mod event;
mod file;
mod level;
mod logger;
mod scrub;
mod time;
mod validate;

#[cfg(test)]
mod catalogue_tests;

pub use config::{FileLog, LogConfig};
pub use error::ValidationError;
pub use event::{Event, UNICODE_LINE_BREAKS, debug, error, info, trace, warn};
pub use level::Level;
pub use logger::init;
pub use scrub::scrub_dsn_password;
pub use validate::validate;
