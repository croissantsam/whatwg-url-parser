//! Percent-encoding normalization and component encoding.

use encoding_rs::{Encoding, UTF_8};
use std::borrow::Cow;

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
    /// An opaque host, which keeps its escapes and encodes every non-ASCII byte.
    C0,
}

/// Decodes percent escapes, as the host parser does before IDNA.
///
/// Invalid escapes stay as they are, and invalid UTF-8 becomes the
/// replacement character.
pub(super) fn decode(input: &str) -> Cow<'_, str> {
    if !input.contains('%') {
        return Cow::Borrowed(input);
    }
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if let Some(value) = hex_pair(bytes, index + 1) {
                output.push(value);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    Cow::Owned(String::from_utf8_lossy(&output).into_owned())
}

/// The action that the encoder takes for one byte.
const COPY: u8 = 0;
const ESCAPE: u8 = 1;
const PERCENT: u8 = 2;
const SLASH: u8 = 3;

/// Normalizes and encodes `input`, and appends the result to `output`.
///
/// Bytes that need no escape are copied in one run, not one by one, and a
/// lookup table chooses the action for every byte.
pub(super) fn encode_into(output: &mut String, input: &str, set: Set) {
    let actions = table(set);
    let bytes = input.as_bytes();
    let mut index = 0;
    let mut run_start = 0;
    while index < bytes.len() {
        let mut offset = 0;
        while index + offset < bytes.len() && actions[bytes[index + offset] as usize] == COPY {
            offset += 1;
        }
        if index + offset == bytes.len() {
            break;
        }
        index += offset;
        let byte = bytes[index];
        match actions[byte as usize] {
            PERCENT => {
                if hex_pair(bytes, index + 1).is_some() {
                    // An existing escape keeps its digits as they are.
                    index += 3;
                } else {
                    // A lone `%` is not an escape. Keep it, as URL parsers do.
                    index += 1;
                }
            }
            SLASH => {
                flush(output, input, run_start, index);
                output.push('/');
                index += 1;
                run_start = index;
            }
            ESCAPE => {
                flush(output, input, run_start, index);
                if byte.is_ascii() {
                    push_escape(output, byte);
                    index += 1;
                } else {
                    let width = utf8_width(byte);
                    for offset in 0..width {
                        push_escape(output, bytes[index + offset]);
                    }
                    index += width;
                }
                run_start = index;
            }
            _ => index += 1,
        }
    }
    flush(output, input, run_start, bytes.len());
}

/// Normalizes and percent-encodes a query with a document encoding.
///
/// UTF-8 takes the usual path. Any other encoding first turns the string into
/// its bytes, with a numeric character reference for a character that the
/// encoding cannot hold, as the URL Standard does.
pub(super) fn encode_query_into(
    output: &mut String,
    input: &str,
    special: bool,
    encoding: &'static Encoding,
) {
    let set = Set::Query { special };
    if encoding == UTF_8 {
        encode_into(output, input, set);
        return;
    }
    let (bytes, _, replacements) = encoding.encode(input);
    if replacements {
        // A character that the encoding cannot hold becomes a numeric
        // character reference, and the suite percent-encodes its punctuation.
        encode_reference(output, &bytes);
    } else {
        encode_bytes(output, &bytes, set);
    }
}

/// Writes a numeric character reference, and keeps its letters and digits.
fn encode_reference(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        if byte.is_ascii_alphanumeric() {
            output.push(*byte as char);
        } else {
            push_escape(output, *byte);
        }
    }
}

/// Encodes bytes with a component table, and keeps an existing escape.
fn encode_bytes(output: &mut String, bytes: &[u8], set: Set) {
    let actions = table(set);
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match actions[byte as usize] {
            PERCENT => {
                if hex_pair(bytes, index + 1).is_some() {
                    for offset in 0..3 {
                        output.push(bytes[index + offset] as char);
                    }
                    index += 3;
                    continue;
                }
                output.push('%');
            }
            ESCAPE => push_escape(output, byte),
            _ => output.push(byte as char),
        }
        index += 1;
    }
}

/// Copies the bytes between two escape points in one operation.
fn flush(output: &mut String, input: &str, start: usize, end: usize) {
    if start < end {
        output.push_str(&input[start..end]);
    }
}

/// Returns the number of bytes of the UTF-8 character that starts at `byte`.
fn utf8_width(byte: u8) -> usize {
    if byte >= 0xF0 {
        4
    } else if byte >= 0xE0 {
        3
    } else if byte >= 0xC0 {
        2
    } else {
        1
    }
}

/// Returns the action table for a component.
fn table(set: Set) -> &'static [u8; 256] {
    match set {
        Set::Path { special: true } => &PATH_SPECIAL,
        Set::Path { special: false } => &PATH_PLAIN,
        Set::Query { special: true } => &QUERY_SPECIAL,
        Set::Query { special: false } => &QUERY_PLAIN,
        Set::Fragment => &FRAGMENT,
        Set::Userinfo => &USERINFO,
        Set::C0 => &C0,
    }
}

/// Builds the action table of one component.
const fn build_table(set: Set) -> [u8; 256] {
    let mut table = [COPY; 256];
    let mut index = 0;
    while index < 256 {
        let byte = index as u8;
        table[index] = if byte == b'%' {
            PERCENT
        } else if matches!(set, Set::Path { special: true }) && byte == b'\\' {
            SLASH
        } else if byte >= 0x80 || should_encode(byte, set) {
            ESCAPE
        } else {
            COPY
        };
        index += 1;
    }
    table
}

static PATH_SPECIAL: [u8; 256] = build_table(Set::Path { special: true });
static PATH_PLAIN: [u8; 256] = build_table(Set::Path { special: false });
static QUERY_SPECIAL: [u8; 256] = build_table(Set::Query { special: true });
static QUERY_PLAIN: [u8; 256] = build_table(Set::Query { special: false });
static FRAGMENT: [u8; 256] = build_table(Set::Fragment);
static USERINFO: [u8; 256] = build_table(Set::Userinfo);
static C0: [u8; 256] = build_table(Set::C0);

const fn should_encode(byte: u8, set: Set) -> bool {
    if byte <= 0x20 || byte == 0x7F {
        return true;
    }
    match set {
        Set::Path { .. } => {
            matches!(byte, b'"' | b'#' | b'<' | b'>' | b'?' | b'`' | b'{' | b'}') || byte == b'^'
        }
        Set::C0 => false,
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

/// Every escape, three bytes each, so an escape costs one append.
static HEX: &str = "%00%01%02%03%04%05%06%07%08%09%0A%0B%0C%0D%0E%0F%10%11%12%13%14%15%16%17%18%19%1A%1B%1C%1D%1E%1F%20%21%22%23%24%25%26%27%28%29%2A%2B%2C%2D%2E%2F%30%31%32%33%34%35%36%37%38%39%3A%3B%3C%3D%3E%3F%40%41%42%43%44%45%46%47%48%49%4A%4B%4C%4D%4E%4F%50%51%52%53%54%55%56%57%58%59%5A%5B%5C%5D%5E%5F%60%61%62%63%64%65%66%67%68%69%6A%6B%6C%6D%6E%6F%70%71%72%73%74%75%76%77%78%79%7A%7B%7C%7D%7E%7F%80%81%82%83%84%85%86%87%88%89%8A%8B%8C%8D%8E%8F%90%91%92%93%94%95%96%97%98%99%9A%9B%9C%9D%9E%9F%A0%A1%A2%A3%A4%A5%A6%A7%A8%A9%AA%AB%AC%AD%AE%AF%B0%B1%B2%B3%B4%B5%B6%B7%B8%B9%BA%BB%BC%BD%BE%BF%C0%C1%C2%C3%C4%C5%C6%C7%C8%C9%CA%CB%CC%CD%CE%CF%D0%D1%D2%D3%D4%D5%D6%D7%D8%D9%DA%DB%DC%DD%DE%DF%E0%E1%E2%E3%E4%E5%E6%E7%E8%E9%EA%EB%EC%ED%EE%EF%F0%F1%F2%F3%F4%F5%F6%F7%F8%F9%FA%FB%FC%FD%FE%FF";

fn push_escape(output: &mut String, byte: u8) {
    let start = byte as usize * 3;
    output.push_str(&HEX[start..start + 3]);
}

#[cfg(test)]
mod tests {
    use super::{Set, decode, encode_into};

    fn encode(input: &str, set: Set) -> String {
        let mut output = String::new();
        encode_into(&mut output, input, set);
        output
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(decode("%E4%BD%A0"), "\u{4f60}");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%FF"), "\u{FFFD}");
        assert_eq!(decode("plain"), "plain");
    }

    #[test]
    fn keeps_existing_escape_digits() {
        assert_eq!(encode("/%7euser", Set::Path { special: true }), "/%7euser");
        assert_eq!(encode("a=%2f", Set::Query { special: true }), "a=%2f");
    }

    #[test]
    fn keeps_a_lone_percent() {
        assert_eq!(encode("/100%", Set::Path { special: true }), "/100%");
        assert_eq!(encode("/%zz", Set::Path { special: true }), "/%zz");
        assert_eq!(encode("/%2", Set::Path { special: true }), "/%2");
    }

    #[test]
    fn encodes_spaces_and_non_ascii_bytes() {
        assert_eq!(encode("/a b", Set::Path { special: true }), "/a%20b");
        assert_eq!(
            encode("/caf\u{e9}", Set::Path { special: true }),
            "/caf%C3%A9"
        );
        assert_eq!(encode("a b", Set::Fragment), "a%20b");
    }

    #[test]
    fn encodes_by_component() {
        assert_eq!(encode("/a?b", Set::Path { special: false }), "/a%3Fb");
        assert_eq!(encode("a'b", Set::Query { special: true }), "a%27b");
        assert_eq!(encode("a'b", Set::Query { special: false }), "a'b");
    }

    #[test]
    fn treats_backslash_as_separator_only_for_special_paths() {
        assert_eq!(encode("/a\\b", Set::Path { special: true }), "/a/b");
        assert_eq!(encode("/a\\b", Set::Path { special: false }), "/a\\b");
    }
}
