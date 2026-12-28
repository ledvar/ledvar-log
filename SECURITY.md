# Security policy

## Reporting a vulnerability

**Do not open a public issue.**

Report privately through GitHub: **[Security → Report a vulnerability](https://github.com/ledvar/ledvar-log/security/advisories/new)**.
If that is unavailable to you, email **maykon.lma@gmail.com** — encrypted with the
[project signing key](https://ledvar.org/ledvar-public-key.asc) if you prefer
(fingerprint `750F 73CA 0EC5 9FB3 D945  CA12 911C CB7A 80D3 49FB`).

Please include the version, the input that triggers it, and what you expected instead. A failing test
is the most useful thing you can send.

You will get an acknowledgement within **7 days**. There is no bounty; there is credit, if you want it.

## What counts as a vulnerability

This crate turns arbitrary caller strings into log lines that land in files, journals, and log
pipelines. Treat as security issues:

- **Log injection.** Any input to `message`/`event`/`replica`/a field that produces more than one line,
  breaks the one-JSON-object-per-line contract, or forges a second event. Newlines and control
  characters must be escaped, never emitted raw — and so are the Unicode line breaks JSON does not
  require escaping (U+0085, U+2028, U+2029; the list is `UNICODE_LINE_BREAKS`), so the line count is
  the same for a reader that splits on `\n` and for one that splits on Unicode line boundaries.
- **A secret written verbatim by the library itself.** The caller is responsible for what it passes,
  but a bug where the library *adds* a secret to a line — or where `scrub_dsn_password` fails to mask
  the DSN password it claims to — is a hole. (That helper is deliberately narrow: not masking something
  it never claimed to cover is not a vulnerability.)
- **A panic, hang, or unbounded allocation on hostile input.** A hostile config, `replica`, file path,
  or field value must fail with an error or degrade gracefully, never crash the process.
- **A dependency with a known advisory.** `cargo audit` runs on every change; tell us if you spot one
  it misses.

Ordinary bugs — a confusing message, a slow path — are not security issues. Open them publicly.

## Supported versions

Only the **latest** published version. Pre-1.0, a fix ships as a new MINOR or PATCH — there are no
backports to older lines.

## The unsafe surface

`#![forbid(unsafe_code)]`. The crate depends only on `serde` and `serde_json` — no C, no `unsafe`.
