//! Percent-encoding normalization and component encoding.

/// The URL component that is being encoded.
#[derive(Clone, Copy, Debug)]
pub(super) enum Set {
    /// A path. Special schemes treat `\` as a separator, not data.
    Path { special: bool },
    /// A query, without the `?` marker.
    Query { special: bool },
    /// A fragment, without the `#` marker.
    Fragment,
    /// Userinfo, before the `@` marker.
    Userinfo,
}

/// Normalizes and encodes a path.
pub(super) fn normalize_path(input: &str, special: bool) -> String {
    encode(input, Set::Path { special })
}

/// Normalizes and encodes a query.
pub(super) fn normalize_query(input: &str, special: bool) -> String {
    encode(input, Set::Query { special })
}

/// Normalizes and encodes a fragment.
pub(super) fn normalize_fragment(input: &str) -> String {
    encode(input, Set::Fragment)
}

/// Normalizes and encodes userinfo.
pub(super) fn normalize_userinfo(input: &str) -> String {
    encode(input, Set::Userinfo)
}

fn encode(input: &str, set: Set) -> String {
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            match hex_pair(bytes, index + 1) {
                Some(value) => {
                    output.push('%');
                    output.push(hex_digit(value >> 4));
                    output.push(hex_digit(value & 0x0F));
                    index += 3;
                }
                None => {
                    // A lone `%` is not an escape. Keep it, as URL parsers do.
                    output.push('%');
                    index += 1;
                }
            }
            continue;
        }
        if matches!(set, Set::Path { special: true }) && byte == b'\\' {
            output.push('/');
            index += 1;
            continue;
        }
        if should_encode(byte, set) || !byte.is_ascii() {
            push_escape(&mut output, byte);
        } else {
            output.push(char::from(byte));
        }
        index += 1;
    }
    output
}

fn should_encode(byte: u8, set: Set) -> bool {
    if byte <= 0x20 || byte == 0x7F {
        return true;
    }
    match set {
        Set::Path { .. } => matches!(byte, b'"' | b'#' | b'<' | b'>' | b'?' | b'`' | b'{' | b'}'),
        Set::Query { special } => {
            matches!(byte, b'"' | b'#' | b'<' | b'>') || (special && byte == b'\'')
        }
        Set::Fragment => matches!(byte, b'"' | b'<' | b'>' | b'`'),
        Set::Userinfo => matches!(
            byte,
            b'"' | b'#'
                | b'<'
                | b'>'
                | b'?'
                | b'`'
                | b'{'
                | b'}'
                | b'/'
                | b':'
                | b';'
                | b'='
                | b'@'
                | b'['
                | b'\\'
                | b']'
                | b'^'
                | b'|'
        ),
    }
}

/// Reads a two-digit hex escape at `index`, when one is present.
fn hex_pair(bytes: &[u8], index: usize) -> Option<u8> {
    let high = hex_value(*bytes.get(index)?)?;
    let low = hex_value(*bytes.get(index + 1)?)?;
    Some(high << 4 | low)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn hex_digit(value: u8) -> char {
    char::from(match value {
        0..=9 => b'0' + value,
        _ => b'A' + (value - 10),
    })
}

fn push_escape(output: &mut String, byte: u8) {
    output.push('%');
    output.push(hex_digit(byte >> 4));
    output.push(hex_digit(byte & 0x0F));
}

#[cfg(test)]
mod tests {
    use super::{normalize_fragment, normalize_path, normalize_query};

    #[test]
    fn uppercases_existing_escapes() {
        assert_eq!(normalize_path("/%7euser", true), "/%7Euser");
        assert_eq!(normalize_query("a=%2f", true), "a=%2F");
    }

    #[test]
    fn keeps_a_lone_percent() {
        assert_eq!(normalize_path("/100%", true), "/100%");
        assert_eq!(normalize_path("/%zz", true), "/%zz");
        assert_eq!(normalize_path("/%2", true), "/%2");
    }

    #[test]
    fn encodes_spaces_and_non_ascii_bytes() {
        assert_eq!(normalize_path("/a b", true), "/a%20b");
        assert_eq!(normalize_path("/caf\u{e9}", true), "/caf%C3%A9");
        assert_eq!(normalize_fragment("a b"), "a%20b");
    }

    #[test]
    fn encodes_by_component() {
        assert_eq!(normalize_path("/a?b", false), "/a%3Fb");
        assert_eq!(normalize_query("a'b", true), "a%27b");
        assert_eq!(normalize_query("a'b", false), "a'b");
    }

    #[test]
    fn treats_backslash_as_separator_only_for_special_paths() {
        assert_eq!(normalize_path("/a\\b", true), "/a/b");
        assert_eq!(normalize_path("/a\\b", false), "/a\\b");
    }
}
