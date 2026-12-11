use super::cast::trim_pg_space;

/// PostgreSQL's `boolin`, accepting case-insensitive abbreviations and surrounding ASCII blanks.
///
/// ```
/// use sql_values::postgres::parse_bool;
///
/// assert_eq!(parse_bool("true"), Some(true));
/// assert_eq!(parse_bool("TrU"), Some(true));
/// assert_eq!(parse_bool(" \tYeS\n\r\u{b}\u{c}"), Some(true));
/// assert_eq!(parse_bool("Fa"), Some(false));
/// assert_eq!(parse_bool("falsey"), None);
/// assert_eq!(parse_bool("yesterday"), None);
/// assert_eq!(parse_bool("n"), Some(false));
/// assert_eq!(parse_bool("on"), Some(true));
/// assert_eq!(parse_bool("of"), Some(false));
/// assert_eq!(parse_bool("off"), Some(false));
/// assert_eq!(parse_bool("o"), None);
/// assert_eq!(parse_bool("1"), Some(true));
/// assert_eq!(parse_bool("0"), Some(false));
/// assert_eq!(parse_bool("01"), None);
/// assert_eq!(parse_bool(""), None);
/// assert_eq!(parse_bool("garbage"), None);
/// assert_eq!(parse_bool("\u{a0}true"), None);
/// ```
pub fn parse_bool(text: &str) -> Option<bool> {
    let word = trim_pg_space(text.as_bytes());
    let abbreviates = |full: &[u8]| {
        full.get(..word.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(word))
    };
    let value = match word {
        [b't' | b'T', ..] if abbreviates(b"true") => true,
        [b'f' | b'F', ..] if abbreviates(b"false") => false,
        [b'y' | b'Y', ..] if abbreviates(b"yes") => true,
        [b'n' | b'N', ..] if abbreviates(b"no") => false,
        [b'o' | b'O', _, ..] if abbreviates(b"on") => true,
        [b'o' | b'O', _, ..] if abbreviates(b"off") => false,
        b"1" => true,
        b"0" => false,
        _ => return None,
    };
    Some(value)
}
