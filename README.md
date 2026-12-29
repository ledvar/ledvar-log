<p align="center">
  <img src="assets/ledvar-256.png" alt="Ledvar" width="88">
</p>

# ledvar-log

> The Ledvar structured-log contract — one JSON object per line, shared by every operational component.

**Documentation:** [ledvar.org](https://ledvar.org)

`ledvar-log` is the shared operational-log library for the Ledvar ecosystem. Every operational
component — collector, gateway, police, alert — emits its diagnostics through it, so they all produce
**byte-identical event shapes** (a dashboard or alert built on one keeps working for the next). The
protocol crate [`ledvar-rs`](https://github.com/ledvar/ledvar-rs) does **not** use it: it returns data
to its caller and does no operational logging.

- **stderr by default** — stdout is reserved for data (a snapshot JSONL stream), so logs never corrupt
  a `--stdout` pipe. Optional **file sink** with daily rotation + retention.
- **config-driven** (`LogConfig`), not env-driven — a component builds it from its own config file.
- **dependency-light** (`serde` + `serde_json`), `#![forbid(unsafe_code)]`. A logging problem at
  runtime is a warning, never fatal.

## The contract (stable fields)

Every line is one JSON object. The field set is **additive-only**: a field or `event` key may be
added, but an existing one is never renamed, removed, or repurposed — change the `message`, not the
key. A golden test pins the exact top-level key set so a destructive change breaks the build.

| Field | Always? | Notes |
|-------|:------:|-------|
| `timestamp` | ✅ | RFC3339 UTC, millisecond precision |
| `level` | ✅ | `error` / `warn` / `info` / `debug` / `trace` |
| `component` | ✅ | which layer emitted (one binary per layer) |
| `event` | ✅ | stable dotted key (`<area>.<outcome>`) — change the `message`, not the key |
| `message` | ✅ | human-readable |
| `replica` | — | which HA replica is emitting (see [Replica](#replica-ha-identity)) |
| `correlation_id` | — | per-flow id, generated at a flow's start and propagated across layers (end-to-end trace) |
| `origin` | — | the observed host/account/cluster (the fact's `origin`) |
| `target` | — | the resource the event concerns (a path, a rule, a URL) |
| `error` | — | the underlying cause, when the event wraps one — attached explicitly, not by level. Most `warn`/`error` lines carry their reason in `message` or `fields` and have no `error` at all: do not filter on its presence to find failures |
| `fields` | — | layer-specific structured context — a collector's `provider`, a gateway's `peer` |

Anything specific to one layer goes in `fields`; only a concept every layer shares earns a top-level
field. `component` carries the layer, so `event` areas are subsystems — `lifecycle.started` is shared
by every component.

## Use

```rust
use ledvar_log::{init, validate, info, LogConfig};

let cfg = LogConfig::default();        // stderr, level = info, replica = system hostname
validate(&cfg)?;                        // startup precondition — fails loud on a bad replica or file path
init("ledvar-collector", cfg);          // once, before any log line

info("collector.completed", "snapshot collected and validated")
    .origin("web-prod-3")
    .field("provider", "sysctl")        // layer-specific → fields, never a top-level field
    .field("nodes", 775)
    .emit();
```

The two steps are deliberate: `validate` is the up-front check a component runs at startup (and in its
`--check`); it may fail, and the component surfaces that as a non-zero exit. `init`/`emit` are
best-effort and **never fatal** at runtime.

## Configuration

`LogConfig` derives `Deserialize`, so a component embeds it in its own config file (any serde format).

| Key | Default | Meaning |
|---|---|---|
| `level` | `info` | verbosity threshold; `error`/`warn` always pass |
| `console` | `true` | write to **stderr** (stdout is reserved for data) |
| `replica` | *(system hostname)* | HA replica id — see below |
| `file.path` | *(unset)* | enable the file sink at this path |
| `file.retention_days` | *(unset)* | `≥ 2` → daily rotation + prune; unset → a single file |

### Replica (HA identity)

`replica` says **which copy of a layer** is emitting (`gw-2`), so logs from several replicas are
distinguishable. It resolves, in order: an explicit `replica` in the config → else the **system
hostname** (`/proc/sys/kernel/hostname`) → else `validate` **fails loud** and the component refuses to
start without an identity. It is available to every layer, including the collector.

Duplicate replicas (e.g. two collectors on one host with the same hostname) are the **operator's**
responsibility, not the library's — the same stance as OpenTelemetry Collector or node_exporter.

## File logging & rotation

- `file.path` set → write to a file (parent dirs created if missing).
- `retention_days = N` (**N ≥ 2**) → one file per day (`<stem>-YYYY-MM-DD.<ext>`) + delete dated files
  older than N days. `0`/`1` are **refused by `validate`**: rotation never deletes the current day, so
  it needs at least two to mean anything, and a value that cannot rotate would otherwise leave the log
  growing forever under a setting written to bound it.
- `retention_days` absent → a single file, appended forever (no rotation).

Each record (body + newline) is written with a **single `write_all`** under `O_APPEND`, so on Linux
each line is atomic while it stays under `PIPE_BUF` (4 KiB) — normal JSON log lines do. The file lock
is a per-process `Mutex`; it does not coordinate across processes. In HA, prefer **stderr** (the
default, collected by your aggregator) or **one file per replica** — it removes any doubt for oversized
lines and gives clean per-replica attribution.

## Events this crate emits

`ledvar-log` emits four events of its own. They land in the log of **every** component that links it,
so an operator's alerting sees them alongside that component's events — and each of them says the
logging setup is not doing what the operator asked:

| Event | Level | When |
|---|---|---|
| `log.init_after_use` | warn | `init` was called twice, or a line was logged before it. **The configuration was ignored** — the defaults are frozen for the process |
| `log.replica_unresolved` | warn | no `replica` and no readable hostname; every line will omit the HA identity |
| `log.retention_invalid` | warn | `retention_days` below 2; **the file will never rotate**. `validate` refuses this, so it only appears when a component calls `init` without validating first |
| `log.file_unavailable` | warn | the configured file could not be opened; **stderr is carrying the log instead**, and whatever reads that file is receiving nothing |

Each component's own catalogue lists only its own events, because each catalogue test walks that
component's source tree — these four are outside all of them by construction, which is why they are
listed here.

## Where logs go

The library writes to **stderr** and/or a **file** — never to **stdout**, which is reserved for data.
It has no native journald sink: under systemd the unit's stderr is captured by the journal
automatically. Log *volume* is controlled by the `level` threshold, not by moving logs to another
stream.

## Security — never log a secret ("metadata, never value")

`.error()` and `.field()` log whatever you hand them, so the log is the one place a secret can leak by
accident: an error from a DB/HTTP client can embed a DSN, a token, or user input. This is a **shared
contract used by every layer**, so each consuming layer polices what it emits — the library does not
redact for you.

- **Primary defense (in the caller):** don't pass a raw `sqlx`/`ureq`/`hyper` error to `.error()`. Log
  a **controlled message** (`.error("could not reach the database")`) plus safe context in `.field(...)`.
- **Focused safety net (here):** `scrub_dsn_password` masks the password in a Postgres DSN — both the
  URL form (`scheme://user:PASSWORD@host` → `…:***@host`) and the libpq key=value form
  (`password=…`/`sslpassword=…` → `password=***`). The URL form is read by Postgres's own rule
  (RFC 3986): the password runs to the last `@` before the first `/`, `?` or `#`, so one holding a
  comma, a quote, a space, a `:` or an `@` is masked. When nothing is masked, either the URL has no
  password or it is malformed — a raw `/`, `?` or `#` inside a password must be percent-encoded, and a
  driver refuses it otherwise. It is **NOT a general secret redactor**: it catches
  only that one pattern and nothing else — no API tokens, no other databases, no encoded secrets. Use
  it only as a last resort on a string you must log that might embed a DSN, never as the thing standing
  between a secret and the log.

## License

Apache-2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
