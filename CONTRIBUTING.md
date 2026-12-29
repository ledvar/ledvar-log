# Contributing to ledvar-log

`ledvar-log` is the shared operational-log contract for the [Ledvar](https://github.com/ledvar/ledvar)
ecosystem — every operational component emits through it, so the shape of a log line is a **contract**,
not an implementation detail. A dashboard or alert built on one component must keep working for the
next.

## Before you start

- **A bug, a missing test, a clearer message, a faster path?** Send the PR.
- **A change to the log line shape** (a top-level field, an `event` key)? The contract is
  **additive-only**: you may ADD a field or key, never rename, remove, or repurpose one. A change that
  would break the golden test is a breaking change — open an issue first.
- **A new dependency?** Open an issue first. The crate is deliberately `serde` + `serde_json` only.

## Getting set up

Stable Rust, **1.96+** (the MSRV). Pure Rust, no system dependencies — `cargo` fetches everything.

```bash
cargo test
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo audit
```

Run those before you push.

## The contract is additive-only

The top-level fields and the `event` keys are frozen. A golden test pins the exact top-level key set,
so a rename or removal breaks the build on purpose. Dashboards and alerts survive across components
only if the shape never shifts under them: **add, never change.** Anything specific to one layer goes
in `fields`, not in a new top-level field.

## Tests, including the hostile half

Every change comes with tests for everything that makes sense: the happy path, the **adversarial** path
(log injection, spoofed fields, hostile file paths, non-finite values, UTF-8 boundaries, concurrency),
and the contract (the golden shape). The adversarial half is the one people forget, and it is the half
that keeps a forged log line out.

## Never log a secret

This crate is the one place a secret can leak into a log. Do not widen `scrub_dsn_password` into a
pretend general redactor — the real defense is not passing raw db/network errors to `.error()`. See
[`SECURITY.md`](SECURITY.md).

## Pull requests

Work on a branch, open a PR against `main`, keep the diff to one idea. Every job of the gate must be
green: `check` (fmt, clippy, tests), `msrv`, `registry-only` and `audit`. No CLA, no sign-off ritual.

Cutting a version is a separate matter, and its steps are written in [`RELEASING.md`](RELEASING.md).

## License

By contributing, you agree that your contribution is licensed under **Apache-2.0**
([`LICENSE`](LICENSE)). You keep your copyright; nothing is assigned to anyone.
