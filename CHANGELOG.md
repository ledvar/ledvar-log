# Changelog

All notable changes to `ledvar-log` are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/). This project uses pre-1.0 SemVer (`0.y.z`): the
**minor** bumps for features or breaking changes, the **patch** for fixes.

## [0.2.1] — 2026-12-29

### Fixed
- **The `LICENSE` file is now the verbatim text of the Apache License 2.0. This is not a change of
  licence.** This crate has been under the Apache License 2.0 since the first release, and
  `Cargo.toml`, the README and `NOTICE` have said so all along. The `LICENSE` file, though, was not
  a faithful copy of that licence: several clauses were worded differently from the official text.
  It is now the official text, byte for byte, as published at
  <https://www.apache.org/licenses/LICENSE-2.0.txt> (SHA-256
  `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30`). The copyright notice is where
  it has always been, in `NOTICE`. Versions published before this one carry the earlier file; they
  are offered under the Apache License 2.0 all the same.

## [0.2.0] — 2026-12-28

A **MINOR** release, which before 1.0 is where a breaking change goes: `validate` refuses a
configuration it used to accept (see *Changed*). Depend on it as `ledvar-log = "0.2"`.

### Changed
- **`validate` refuses a `retention_days` that cannot rotate (`0` or `1`).** It was already documented
  as needing `≥ 2`, and `init` degraded a smaller value to a single un-rotated file with a warning —
  but `validate` did not look at it, so `--check` reported the configuration valid and exited `0`
  while the log the operator had written that setting to bound grew forever. Measured on a real
  gateway `--check`: `log.retention_invalid` on stderr, `config.valid`, exit `0`, and an undated file.
  That is the exact silent degradation `validate` exists to prevent, and the only value it had no
  opinion about. Omitting `retention_days` remains the documented way to ask for a single file.
- New `ValidationError::RetentionTooSmall` — additive, the enum is `#[non_exhaustive]`. Every
  component already propagates `validate`'s error before `init`, so this becomes a non-zero exit with
  no change on their side.

### Fixed
- **`scrub_dsn_password` let the whole password through when it held ordinary punctuation.** To find
  where a URL ends inside free text, the function ended the `user:password@host` part at any of twelve
  characters — among them the comma, quotes, parentheses and the space. A password containing one of
  them ended the part *before* the `@`, so no password was found and the string came back unchanged:
  `postgres://u:pa,ss@h/db` was returned verbatim. Measured: twelve of twelve. Nine of those are
  passwords a real driver accepts (checked with the `url` crate, which `sqlx` uses). The function now
  reads the URL by Postgres's own rule (RFC 3986) — the part ends at `/`, `?` or `#` and nothing else —
  so every password a driver would accept is masked. What is left is not a password to a driver
  either: a raw `/`, `?` or `#` makes the URL malformed, and must be percent-encoded. The docs now say
  that when nothing is masked, the URL has no password or is malformed.
- **One event is now one line to every reader, not only to those that split on `\n`.** JSON requires
  escaping only what is below U+0020, so NEL (U+0085), LINE SEPARATOR (U+2028) and PARAGRAPH SEPARATOR
  (U+2029) were written raw: valid JSON, and several lines to anything that splits on Unicode line
  boundaries. Measured through the real `init → emit → file` path: three events, three lines by `\n`,
  **six** by Python's `splitlines()`. `SECURITY.md` calls any input that "produces more than one line"
  log injection; this did. The three are now written as `\u0085`, `\u2028` and `\u2029` wherever
  they occur — message, optional strings, field values and field keys. A JSON reader gets the same
  characters back; only the bytes on the line change. The set is exported as `UNICODE_LINE_BREAKS`.
- **The contract table said `error` is "present on `warn`/`error`" — it is not.** The field is
  attached by an explicit call on the builder, not by the level. Measured on 596 `warn`/`error` lines
  from real logs of the three layers: **27 carry the field, 569 do not** — and the ones that do not are
  the ones that matter most (`ingest.certificate_expired`, `snapshot.oversize`,
  `ingest.unauthenticated`, `ingest.quota`), which put the reason in `message` or in `fields`. Anyone
  who read the table and wrote an alert filtering on the presence of `error` would miss 95% of the
  failures. The row now says what the field is and warns against filtering on it.

### Added
- **The four events this crate emits are now catalogued, and a test holds the README to them.** They
  reach the log of every component that links `ledvar-log`, so an operator's alerting sees them
  alongside that component's own events — and each says the logging setup is not doing what was asked
  (`log.file_unavailable` in particular means whatever reads the configured file is receiving nothing).
  No catalogue in the ecosystem named them: each layer's catalogue test walks that layer's own `src/`,
  so a library-emitted event is outside all of them **by construction**. The names now live in one
  array that the emit sites use, so a rename cannot skip the catalogue, and a new event added with a
  fresh literal fails the build.
- CI — a `msrv` job compiles the crate, test targets included, with the `rust-version` it
  declares (read from `Cargo.toml`, not repeated in the workflow). The declared minimum was a promise
  nothing verified: the gate ran on `stable` only. Checked with Rust 1.96 before adding the job: it
  already held.
- CI — a `registry-only` job refuses a change in which any dependency comes from somewhere other
  than crates.io: a sibling directory, a git URL or a `[patch]`. It asks Cargo where each dependency
  is actually resolved from, so `Cargo.toml` and `Cargo.lock` are both covered. `main` is reached only
  through a pull request, so nothing that builds only on one machine can land there.
- **A release page for every version, and a release that cannot be done out of order.** A `release`
  workflow runs on a `v*` tag and drafts the GitHub release page from this file. It refuses unless
  the tagged commit is on `main`, the tag is the version in `Cargo.toml`, the changelog section
  exists, is dated and has every entry under a heading, and the version is already on crates.io. The steps are written in
  `RELEASING.md`.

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
