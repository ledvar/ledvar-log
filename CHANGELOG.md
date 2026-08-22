# Changelog

All notable changes to `ledvar-log` are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/). This project uses pre-1.0 SemVer (`0.y.z`): the
**minor** bumps for features or breaking changes, the **patch** for fixes.

## [0.1.0] — 2026-08-22

First release: the Ledvar structured-log contract, shared by every operational component.

### Added
- JSON-lines structured logging: `validate` + `init(component, LogConfig)` + a fluent
  `error`/`warn`/`info`/`debug`/`trace` event builder (`origin`/`target`/`correlation_id`/`error`/`field`).
  Stable top-level fields: `timestamp`, `level`, `component`, `event`, `message` (always) and
  `replica`/`origin`/`target`/`correlation_id`/`error`/`fields` (optional, omitted when empty).
- **stderr** sink by default (stdout is reserved for data); optional **file** sink with daily rotation
  (`<stem>-YYYY-MM-DD.<ext>`) and `retention_days` retention (must be ≥ 2). Verbosity threshold via `Level`.
- `validate(&LogConfig)` — the startup precondition and single extensible validation hook: resolves the
  HA `replica` (config → system hostname → fail) and checks the file sink is openable; fails loud so a
  component never runs without an identity or with a dead log path.
- `scrub_dsn_password` — a narrow safety net that masks the password in a Postgres DSN (URL and libpq
  key=value forms). **Not** a general secret redactor.
- **Config-driven**, not env-driven: `LogConfig`/`FileLog`/`Level` derive `Deserialize` so a component
  embeds them in its own config. Dependency-light (`serde` + `serde_json`).

### Design decisions
- **Additive-only contract.** Top-level fields and `event` keys may be added, never renamed, removed, or
  repurposed; a golden test pins the exact key set so a destructive change breaks the build.
- **`replica` (HA identity)** resolves config → system hostname (`/proc/sys/kernel/hostname`) → fail.
  Duplicate replicas are the operator's responsibility (like OpenTelemetry Collector / node_exporter),
  not detected by the library.
- **Logging never crashes the process at runtime.** `init`/`emit` are best-effort; only the up-front
  `validate` can stop startup. A failed file sink is never silent — stderr is forced when it would
  otherwise be the only way to surface the failure.
- **stdout is never a log sink** — it is reserved for data (a snapshot JSONL stream); logs go to stderr
  and/or a file. Under systemd, stderr is captured by the journal. Log volume is controlled by `level`.
- **One atomic write per line** (body + `\n` in a single `write_all`), unbuffered — durability and no
  interleaving under `PIPE_BUF`, over throughput.
- **MSRV: Rust 1.96**, edition 2024. `#![forbid(unsafe_code)]`.
