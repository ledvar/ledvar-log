//! Secret scrubbing for log strings — a narrow, last-resort safety net, **not** a general redactor.

/// Mask the password in Postgres connection string(s) inside `s` — **both** DSN forms Postgres
/// tools accept: a URL (`scheme://user:PASSWORD@host` → `scheme://user:***@host`) and libpq
/// key=value (`password=SECRET` / `sslpassword=SECRET` → `password=***`).
///
/// **This is NOT a general secret redactor, and must not be trusted as one.** It masks exactly one
/// thing — the password inside a Postgres DSN, in the two forms above — and nothing else. It does
/// **not** catch: API tokens, bearer/JWT tokens, passwords for other databases or protocols, secrets
/// under other field names or shapes, base64/hex-encoded secrets, or a DSN whose syntax it does not
/// recognize. A secret in any of those forms passes straight through to the log untouched.
///
/// **The real defense is architectural, in the caller: never pass a raw db/network error to the
/// event builder's `.error()`.** Log a controlled message (`error("db.connect_failed", "could not
/// reach the database")`) plus safe `.field(...)` values. Reach for this only as a last-resort scrub
/// on a string you are forced to log that might embed a Postgres DSN — never as the thing standing
/// between a secret and the log. Best-effort, dependency-free (no regex).
///
/// ```
/// assert_eq!(
///     ledvar_log::scrub_dsn_password("connect to postgres://app:s3cr3t@db:5432/x failed"),
///     "connect to postgres://app:***@db:5432/x failed"
/// );
/// // libpq key=value form (Postgres tools' other DSN syntax)
/// assert_eq!(
///     ledvar_log::scrub_dsn_password("host=db user=app password=s3cr3t dbname=x"),
///     "host=db user=app password=*** dbname=x"
/// );
/// // no password / no userinfo → unchanged
/// assert_eq!(ledvar_log::scrub_dsn_password("http://host/p"), "http://host/p");
/// ```
pub fn scrub_dsn_password(s: &str) -> String {
    scrub_kv_secrets(&scrub_url_password(s))
}

/// Mask the password in URL DSN(s) (`scheme://user:PASSWORD@host` → `…:***@host`). The URL half of
/// [`scrub_dsn_password`].
fn scrub_url_password(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(rel) = rest.find("://") {
        let auth_start = rel + 3;
        out.push_str(&rest[..auth_start]); // up to and including "://"
        // The authority runs until the path/query/fragment or any character that ends a URL inside
        // prose (whitespace, quotes, brackets, comma, …).
        let end = rest[auth_start..]
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace() || "\"'`,)>|\\".contains(c))
            .map_or(rest.len(), |p| auth_start + p);
        let authority = &rest[auth_start..end];
        // userinfo is everything before the last '@'; a ':' within it separates user from password.
        match authority.rfind('@') {
            Some(at) => {
                let (userinfo, host) = (&authority[..at], &authority[at..]); // host keeps the '@'
                match userinfo.find(':') {
                    Some(colon) => {
                        out.push_str(&userinfo[..=colon]); // "user:"
                        out.push_str("***");
                        out.push_str(host); // "@host…"
                    }
                    None => out.push_str(authority), // userinfo without a password
                }
            }
            None => out.push_str(authority), // no userinfo
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Mask libpq `password=`/`sslpassword=` values (the key=value DSN form — e.g.
/// `host=db user=app password=secret`). A value is either bare (ends at whitespace) or single/double
/// quoted (may contain spaces). Only masks a key at a token boundary (start, whitespace, or a
/// `?`/`&`/`;` separator) so a substring like `mypassword=` is left alone. The kv half of
/// [`scrub_dsn_password`].
fn scrub_kv_secrets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    // `sslpassword=` ends in `password=`, so one search for the shorter key finds both; we then extend
    // the key start backwards over `ssl` when present.
    while let Some(pos) = rest.find("password=") {
        let eq = pos + "password".len(); // byte index of the '='
        let key_start = if rest[..pos].ends_with("ssl") {
            pos - 3
        } else {
            pos
        };
        let boundary = key_start == 0
            || rest[..key_start]
                .chars()
                .next_back()
                .is_none_or(|p| p.is_whitespace() || "?&;".contains(p));
        out.push_str(&rest[..=eq]); // everything up to and including the '='
        let after = &rest[eq + 1..];
        if boundary {
            let span = value_span(after);
            if span > 0 {
                out.push_str("***");
            }
            rest = &after[span..];
        } else {
            // Not a real key token (e.g. `mypassword=`) — leave its value, keep scanning past the '='.
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Byte length of the value token right after a `password=` — a single/double-quoted run (quotes
/// included) or a bare run up to the next whitespace; `0` when there is no value.
fn value_span(after_eq: &str) -> usize {
    match after_eq.as_bytes().first() {
        None => 0,
        Some(b'\'') => after_eq[1..].find('\'').map_or(after_eq.len(), |c| c + 2),
        Some(b'"') => after_eq[1..].find('"').map_or(after_eq.len(), |c| c + 2),
        Some(_) => after_eq.find(char::is_whitespace).unwrap_or(after_eq.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_dsn_password_masks_url_form() {
        // basic DSN
        assert_eq!(
            scrub_dsn_password("postgres://app:s3cr3t@db:5432/x"),
            "postgres://app:***@db:5432/x"
        );
        // embedded in an error string, authority ended by whitespace (no path)
        assert_eq!(
            scrub_dsn_password("connect mysql://u:p@h:3306 refused"),
            "connect mysql://u:***@h:3306 refused"
        );
        // no password, and no userinfo → unchanged
        assert_eq!(scrub_dsn_password("postgres://app@db/x"), "postgres://app@db/x");
        assert_eq!(scrub_dsn_password("http://host/p?q=1"), "http://host/p?q=1");
        // a literal '@' inside the password (unencoded) still masked
        assert_eq!(scrub_dsn_password("redis://u:p@ss@h/0"), "redis://u:***@h/0");
        // multiple URLs in one line
        assert_eq!(
            scrub_dsn_password("a=postgres://x:y@h1 b=mysql://m:n@h2/d"),
            "a=postgres://x:***@h1 b=mysql://m:***@h2/d"
        );
        // no URL → unchanged
        assert_eq!(scrub_dsn_password("permission denied"), "permission denied");
    }

    #[test]
    fn scrub_dsn_password_masks_libpq_key_value_form() {
        // bare value, ends at whitespace; other keys untouched
        assert_eq!(
            scrub_dsn_password("host=db user=app password=s3cr3t dbname=x"),
            "host=db user=app password=*** dbname=x"
        );
        // sslpassword is a distinct key and also masked
        assert_eq!(
            scrub_dsn_password("password=a sslpassword=b end"),
            "password=*** sslpassword=*** end"
        );
        // single/double-quoted value (may contain spaces) masked whole
        assert_eq!(
            scrub_dsn_password("password='a b c' dbname=x"),
            "password=*** dbname=x"
        );
        assert_eq!(scrub_dsn_password(r#"password="p q""#), "password=***");
        // password at end of string
        assert_eq!(
            scrub_dsn_password("dbname=x password=zzz"),
            "dbname=x password=***"
        );
        // a substring key (not at a boundary) is left alone
        assert_eq!(scrub_dsn_password("mypassword=keepme"), "mypassword=keepme");
        // both forms in one string
        assert_eq!(
            scrub_dsn_password("url=postgres://u:pw@h kv: password=secret"),
            "url=postgres://u:***@h kv: password=***"
        );
        // no secret → unchanged
        assert_eq!(scrub_dsn_password("host=db user=app"), "host=db user=app");
    }

    #[test]
    fn scrub_is_idempotent() {
        // Scrubbing an already-masked string must not re-mask or corrupt the `***`.
        let once = scrub_dsn_password("host=db password=s3cr3t url=postgres://u:p@h/x");
        assert_eq!(
            scrub_dsn_password(&once),
            once,
            "masking a masked string must be a no-op"
        );
    }

    #[test]
    fn scrub_survives_multibyte_utf8_without_panicking() {
        // The functions slice by byte index — a multi-byte char at a boundary would panic. Feed
        // unicode around both DSN forms; each call must return (no panic) and mask correctly.
        assert_eq!(
            scrub_dsn_password("café password=naïve dbname=x"),
            "café password=*** dbname=x"
        );
        assert_eq!(scrub_dsn_password("password=café"), "password=***");
        assert_eq!(
            scrub_dsn_password("sslpassword=ção sslmode=require"),
            "sslpassword=*** sslmode=require"
        );
        // unicode user/host in a URL — the ASCII password is masked, the multibyte parts survive
        assert_eq!(
            scrub_dsn_password("postgres://üser:p@høst/x"),
            "postgres://üser:***@høst/x"
        );
        // `password=` not at a token boundary (preceded by a multibyte char) is left alone
        assert_eq!(scrub_dsn_password("🔥password=🔥 end"), "🔥password=🔥 end");
        // a lone multibyte string with no DSN is returned untouched
        assert_eq!(scrub_dsn_password("erro ünïcödé sem dsn"), "erro ünïcödé sem dsn");
    }

    #[test]
    fn scrub_handles_pathological_dsn_fragments() {
        // `password=` with no value (end of string) — nothing to mask, no slice/None panic.
        assert_eq!(scrub_dsn_password("password="), "password=");
        // `password=` with an empty value (immediately whitespace) — also nothing to mask.
        assert_eq!(scrub_dsn_password("a password= b"), "a password= b");
        // unclosed quote runs to end of string and is masked whole.
        assert_eq!(scrub_dsn_password("password=\"unclosed"), "password=***");
        // repeated keys are each masked.
        assert_eq!(
            scrub_dsn_password("password=a password=b password=c"),
            "password=*** password=*** password=***"
        );
        // a bare `://` with no authority does not panic and is unchanged.
        assert_eq!(scrub_dsn_password("://"), "://");
        // many `://` in a row terminates (no infinite loop) and is unchanged (no userinfo).
        let many = "://".repeat(1000);
        assert_eq!(scrub_dsn_password(&many), many);
    }
}
