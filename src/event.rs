//! The event builder — the public API components use to emit one contract line, plus the pure
//! rendering that turns an event into the frozen JSON shape.

use crate::level::Level;
use crate::logger::{cfg, write_line};
use crate::time::{now_ms, rfc3339_utc_millis};
use serde::Serialize;
use serde_json::{Map, Value};

/// One diagnostic event, built fluently and `emit()`-ted.
#[must_use = "an Event does nothing until .emit() is called"]
pub struct Event {
    level: Level,
    event: &'static str,
    message: String,
    target: Option<String>,
    origin: Option<String>,
    correlation_id: Option<String>,
    error: Option<String>,
    fields: Map<String, Value>,
}

impl Event {
    fn new(level: Level, event: &'static str, message: impl Into<String>) -> Self {
        Event {
            level,
            event,
            message: message.into(),
            target: None,
            origin: None,
            correlation_id: None,
            error: None,
            fields: Map::new(),
        }
    }

    /// The resource the event concerns (a path, a rule, a URL, …). Anything layer-specific that is
    /// not a shared top-level field — a collector's `provider`, a gateway's `peer` — goes in
    /// [`field`](Event::field) instead.
    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// The observed thing the event is about — a host, an account, a cluster (the fact's `origin`).
    /// Distinct from `replica` (which HA copy is emitting) and from a layer's own source, which
    /// lives in [`field`](Event::field) (e.g. a collector's `provider`).
    pub fn origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    /// Correlation id for a whole flow (one collection, one user request), generated at the start and
    /// propagated across layers so a fact/request can be traced end-to-end (`collector → gateway →
    /// police → alert`).
    pub fn correlation_id(mut self, id: impl Into<String>) -> Self {
        self.correlation_id = Some(id.into());
        self
    }

    /// Attach an error detail (anything `Display`).
    pub fn error(mut self, error: impl std::fmt::Display) -> Self {
        self.error = Some(error.to_string());
        self
    }

    /// Add one extra structured field. A value whose `Serialize` **fails** is dropped silently
    /// (logging is best-effort and never fatal) — don't rely on `field` for a value that can fail to
    /// serialize; pass an already-valid value (most `Serialize` impls never fail).
    pub fn field(mut self, key: &str, value: impl Serialize) -> Self {
        if let Ok(v) = serde_json::to_value(value) {
            self.fields.insert(key.to_string(), v);
        }
        self
    }

    /// Serialize to a single JSON line, or `None` if filtered out by the threshold. Pure (the
    /// timestamp is passed in) so it is unit-testable.
    fn render_at(&self, component: &str, replica: Option<&str>, threshold: u8, ts_ms: i64) -> Option<String> {
        if self.level.verbosity() > threshold {
            return None;
        }
        #[derive(Serialize)]
        struct Record<'a> {
            timestamp: String,
            level: Level,
            component: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            replica: Option<&'a str>,
            event: &'a str,
            message: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            origin: &'a Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            target: &'a Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            correlation_id: &'a Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            error: &'a Option<String>,
            #[serde(skip_serializing_if = "Map::is_empty")]
            fields: &'a Map<String, Value>,
        }
        let line = serde_json::to_string(&Record {
            timestamp: rfc3339_utc_millis(ts_ms),
            level: self.level,
            component,
            replica,
            event: self.event,
            message: &self.message,
            origin: &self.origin,
            target: &self.target,
            correlation_id: &self.correlation_id,
            error: &self.error,
            fields: &self.fields,
        })
        .ok()?;
        Some(escape_unicode_line_breaks(line))
    }

    /// Emit the event as a JSON line to the configured sinks (subject to the verbosity threshold).
    pub fn emit(self) {
        let c = cfg();
        if let Some(line) = self.render_at(&c.component, c.replica.as_deref(), c.threshold, now_ms()) {
            write_line(&line);
        }
    }
}

/// The characters, besides the ones JSON already escapes, that a reader may take for the end of a
/// line: NEL, LINE SEPARATOR and PARAGRAPH SEPARATOR.
///
/// JSON requires escaping only what is below U+0020, so `serde_json` writes these three as they are
/// — valid JSON, and one event that reads as several lines to anything that splits on Unicode line
/// boundaries. Together with the control characters `serde_json` escapes (`\n`, `\r`, U+000B, U+000C,
/// U+001C–U+001E), this is the whole set such a reader recognises. This array is the single place the
/// set is written: the escape below and every test are derived from it. It is public so that a
/// consumer checking the one-event-one-line guarantee does not have to keep a copy of the list — and
/// a slice rather than a fixed-size array, so that adding a character later is an addition to the
/// API and not a change of type.
pub const UNICODE_LINE_BREAKS: &[char] = &['\u{0085}', '\u{2028}', '\u{2029}'];

/// The JSON escape for a character of the Basic Multilingual Plane: `\uXXXX`.
fn json_escape(c: char) -> String {
    format!("\\u{:04x}", c as u32)
}

/// Write every [`UNICODE_LINE_BREAKS`] character in `line` as its JSON escape, so that one event is
/// one line to every reader — not only to those that split on `\n`.
///
/// `line` is a serialized JSON object, where a character outside ASCII can only occur inside a string
/// (a key or a value). Inside a string the escape and the raw character mean the same thing, so the
/// result parses back to exactly the same event.
fn escape_unicode_line_breaks(line: String) -> String {
    if !line.contains(UNICODE_LINE_BREAKS) {
        return line; // the overwhelmingly common case: nothing to do, no allocation
    }
    let mut out = String::with_capacity(line.len() + 16);
    for c in line.chars() {
        if UNICODE_LINE_BREAKS.contains(&c) {
            out.push_str(&json_escape(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// Start an `error`-level event.
pub fn error(event: &'static str, message: impl Into<String>) -> Event {
    Event::new(Level::Error, event, message)
}
/// Start a `warn`-level event.
pub fn warn(event: &'static str, message: impl Into<String>) -> Event {
    Event::new(Level::Warn, event, message)
}
/// Start an `info`-level event.
pub fn info(event: &'static str, message: impl Into<String>) -> Event {
    Event::new(Level::Info, event, message)
}
/// Start a `debug`-level event.
pub fn debug(event: &'static str, message: impl Into<String>) -> Event {
    Event::new(Level::Debug, event, message)
}
/// Start a `trace`-level event (most verbose).
pub fn trace(event: &'static str, message: impl Into<String>) -> Event {
    Event::new(Level::Trace, event, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_emits_the_contract_fields() {
        let line = info("collector.completed", "done")
            .origin("srv-1")
            .target("kernel/hostname")
            .correlation_id("c-1")
            .field("provider", "sysctl")
            .field("nodes", 12)
            .render_at("ledvar-collector", Some("web-prod-3"), Level::Info.verbosity(), 0)
            .expect("info passes at info threshold");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["timestamp"], "1970-01-01T00:00:00.000Z");
        assert_eq!(v["level"], "info");
        assert_eq!(v["component"], "ledvar-collector");
        assert_eq!(v["replica"], "web-prod-3");
        assert_eq!(v["event"], "collector.completed");
        assert_eq!(v["message"], "done");
        assert_eq!(v["origin"], "srv-1");
        assert_eq!(v["target"], "kernel/hostname");
        assert_eq!(v["correlation_id"], "c-1");
        // layer-specific context lives in `fields`, never as a top-level field
        assert_eq!(v["fields"]["provider"], "sysctl");
        assert_eq!(v["fields"]["nodes"], 12);
        assert!(
            v.get("provider").is_none(),
            "provider must not be a top-level field"
        );
    }

    #[test]
    fn optional_fields_are_omitted_when_empty() {
        let line = warn("x.y", "m")
            .render_at("c", None, Level::Debug.verbosity(), 0)
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        for k in ["replica", "origin", "target", "correlation_id", "error", "fields"] {
            assert!(v.get(k).is_none(), "{k} must be omitted when empty");
        }
        // provider is not a top-level field at all — it belongs in `fields`
        assert!(v.get("provider").is_none(), "provider is never top-level");
    }

    #[test]
    fn threshold_filters_more_verbose_events() {
        let warn_threshold = Level::Warn.verbosity();
        assert!(info("a.b", "m").render_at("c", None, warn_threshold, 0).is_none());
        assert!(
            debug("a.b", "m")
                .render_at("c", None, warn_threshold, 0)
                .is_none()
        );
        assert!(
            trace("a.b", "m")
                .render_at("c", None, warn_threshold, 0)
                .is_none()
        );
        assert!(warn("a.b", "m").render_at("c", None, warn_threshold, 0).is_some());
        assert!(
            error("a.b", "m")
                .render_at("c", None, warn_threshold, 0)
                .is_some()
        );
        // trace is the most verbose — passes only at the trace threshold.
        assert!(
            trace("a.b", "m")
                .render_at("c", None, Level::Trace.verbosity(), 0)
                .is_some()
        );
    }

    #[test]
    fn golden_top_level_keys_are_frozen() {
        // Additive-only guard: this pins the EXACT set of top-level keys. Renaming or removing a
        // field breaks this test; adding one forces a deliberate update here. Every optional field
        // is set so the maximal shape is asserted.
        let line = info("area.outcome", "m")
            .origin("o")
            .target("t")
            .correlation_id("c")
            .error("e")
            .field("k", "v")
            .render_at("comp", Some("repl"), Level::Trace.verbosity(), 0)
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "component",
                "correlation_id",
                "error",
                "event",
                "fields",
                "level",
                "message",
                "origin",
                "replica",
                "target",
                "timestamp",
            ]
        );
    }

    #[test]
    fn hostile_component_and_replica_stay_one_escaped_line() {
        // component/replica come from config or the hostname and land on EVERY line — a newline or
        // quote there must be escaped by the renderer, never split the line or break the JSON.
        let line = error("evt", "msg\nsecond")
            .render_at("comp\n\"x\"", Some("rep\nl\"i\"ca"), Level::Error.verbosity(), 0)
            .unwrap();
        assert_eq!(line.lines().count(), 1, "a raw newline escaped into the line");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["component"], "comp\n\"x\"");
        assert_eq!(v["replica"], "rep\nl\"i\"ca");
        assert_eq!(v["message"], "msg\nsecond");
    }

    /// One event is one line to every reader. A reader that splits on Unicode line boundaries must
    /// see exactly one line whatever the event carries — in the message, in a field value, in a field
    /// KEY, in the optional strings — and a JSON reader must get the original characters back.
    #[test]
    fn unicode_line_breaks_are_escaped_everywhere_and_round_trip() {
        for &c in UNICODE_LINE_BREAKS {
            let text = format!("a{c}b");
            let line = info("a.b", text.clone())
                .origin(text.clone())
                .target(text.clone())
                .correlation_id(text.clone())
                .error(text.clone())
                .field(&text, text.clone())
                .render_at("c", Some(&text), Level::Info.verbosity(), 0)
                .unwrap();

            assert!(
                !line.contains(UNICODE_LINE_BREAKS),
                "U+{:04X} left raw in the line",
                c as u32
            );
            assert_eq!(
                line.matches(&json_escape(c)).count(),
                8,
                "U+{:04X}: message, origin, target, correlation_id, error, replica, field key and \
                 field value must each carry the escape",
                c as u32
            );

            let v: serde_json::Value = serde_json::from_str(&line).expect("still valid JSON");
            for key in [
                "message",
                "origin",
                "target",
                "correlation_id",
                "error",
                "replica",
            ] {
                assert_eq!(v[key], text, "{key} must read back with the original character");
            }
            assert_eq!(v["fields"][&text], text, "field key and value read back intact");
        }
    }

    /// The escape is exactly JSON's `\uXXXX`, lowercase hex, four digits — derived from the
    /// character, never typed out a second time.
    #[test]
    fn the_escape_is_the_json_form_of_the_character() {
        let escapes: Vec<String> = UNICODE_LINE_BREAKS.iter().map(|c| json_escape(*c)).collect();
        assert_eq!(escapes, ["\\u0085", "\\u2028", "\\u2029"]);
        for (c, esc) in UNICODE_LINE_BREAKS.iter().zip(&escapes) {
            let back: String = serde_json::from_str(&format!("\"{esc}\"")).unwrap();
            assert_eq!(back, c.to_string());
        }
    }

    /// A line without any of them comes back as the very same allocation's content, byte for byte —
    /// the escape must not touch other non-ASCII text (accents, emoji, the RTL override).
    #[test]
    fn a_line_without_line_breaks_is_left_byte_for_byte() {
        let line = info("a.b", "café 🔥 \u{202e}rtl naïve")
            .render_at("c", None, Level::Info.verbosity(), 0)
            .unwrap();
        assert!(line.contains("café 🔥 \u{202e}rtl naïve"));
        assert_eq!(escape_unicode_line_breaks(line.clone()), line);
    }
}
