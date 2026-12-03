//! LIKE escaping, the counterpart of `internal/shared/like`. Identical output to Go (ADR-0027 section 3),
//! including its one quirk: a backslash is passed through unchanged (Go's replacer maps `\` to `\`), so a
//! search behaves the same on both backends.

/// Escapes `%` and `_` so user input matches literally inside `ILIKE '%' || $1 || '%'`.
#[must_use]
pub fn escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if matches!(c, '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::escape;

    // The same table as apps/server/internal/shared/like/like_test.go.
    #[test]
    fn matches_go() {
        for (input, want) in [
            ("plain", "plain"),
            ("50%", r"50\%"),
            ("a_b", r"a\_b"),
            (r"back\sl", r"back\sl"),
            (r"%_\", r"\%\_\"),
            ("", ""),
        ] {
            assert_eq!(escape(input), want, "escape({input:?})");
        }
    }
}
