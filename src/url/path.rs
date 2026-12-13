//! Path merging and dot-segment removal.

use super::percent::{self, Set};
use std::borrow::Cow;

/// Encodes a path and removes its dot segments, and appends it to `output`.
pub(super) fn write(output: &mut String, input: &str, special: bool) {
    let floor = output.len();
    write_with_floor(output, input, special, floor);
}

/// Writes a path, but never removes what is before `floor`. A `file:` path
/// keeps its drive letter above every parent directory.
pub(super) fn write_with_floor(output: &mut String, input: &str, special: bool, floor: usize) {
    let set = Set::Path { special };
    if needs_dot_removal(input) {
        write_loop(output, input, set, floor, special);
    } else {
        percent::encode_into(output, input, set);
    }
}

/// Resolves a relative path against a base path and appends it to `output`.
///
/// This is [`merge`] followed by [`write`], without the merged string: the base
/// directory is copied, leading dot segments pop it, and the rest is encoded.
pub(super) fn write_joined(
    output: &mut String,
    base: &str,
    reference: &str,
    special: bool,
    floor: usize,
) {
    let set = Set::Path { special };
    let cut = base.rfind('/').map_or(0, |position| position + 1);
    output.push_str(&base[..cut]);

    let mut rest = reference;
    loop {
        if let Some(after) = rest.strip_prefix("../") {
            pop_directory(output, floor);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("./") {
            rest = after;
        } else if rest == ".." {
            pop_directory(output, floor);
            rest = "";
        } else if rest == "." {
            rest = "";
        } else {
            break;
        }
    }
    if rest.is_empty() {
        return;
    }
    if needs_dot_removal(rest) {
        write_loop(output, rest, set, floor, special);
    } else {
        percent::encode_into(output, rest, set);
    }
}

/// Writes an opaque path, which keeps a space unless it follows another
/// space, as the URL Standard does before a query or a fragment.
pub(super) fn write_opaque(output: &mut String, input: &str) {
    let (body, trailing_space) = match input.strip_suffix(' ') {
        Some(body) => (body, true),
        None => (input, false),
    };
    let mut rest = body;
    while let Some(position) = rest.find(' ') {
        percent::encode_into(output, &rest[..position], Set::C0);
        output.push(' ');
        rest = &rest[position + 1..];
    }
    percent::encode_into(output, rest, Set::C0);
    if trailing_space {
        output.push_str("%20");
    }
}

/// Adds a `/.` marker before a path that starts with `//`, so a reader does
/// not take it for an authority. Returns the new start of the path.
pub(super) fn protect_double_slash(output: &mut String, path_start: usize) -> usize {
    if output[path_start..].starts_with("//") {
        output.insert_str(path_start, "/.");
        path_start + 2
    } else {
        path_start
    }
}

/// Returns `true` when a path can contain a `.` or `..` segment.
pub(super) fn needs_dot_removal(input: &str) -> bool {
    input.contains("/.")
        || input == "."
        || input == ".."
        || input.starts_with("./")
        || input.starts_with("../")
        || has_encoded_dot(input)
}

/// Returns `true` when the path has a `%2e` escape, which counts as a dot.
fn has_encoded_dot(input: &str) -> bool {
    if !input.contains('%') {
        return false;
    }
    input.as_bytes().windows(3).any(|window| {
        window[0] == b'%' && window[1] == b'2' && window[2].eq_ignore_ascii_case(&b'e')
    })
}

/// Returns `true` for a segment that is a single dot, with `%2e` accepted.
fn is_dot_segment(segment: &str) -> bool {
    segment == "." || segment.eq_ignore_ascii_case("%2e")
}

/// Returns `true` for a segment that is a double dot, with `%2e` accepted.
fn is_dot_dot_segment(segment: &str) -> bool {
    segment == ".."
        || segment.eq_ignore_ascii_case(".%2e")
        || segment.eq_ignore_ascii_case("%2e.")
        || segment.eq_ignore_ascii_case("%2e%2e")
}

/// Merges a relative path into the directory part of a base path.
///
/// The base path keeps everything up to and including its last `/`. A base path
/// without a `/` leaves the reference unchanged.
pub(super) fn merge(base: &str, reference: &str) -> String {
    match base.rfind('/') {
        Some(position) => {
            let mut merged = String::with_capacity(position + 1 + reference.len());
            merged.push_str(&base[..=position]);
            merged.push_str(reference);
            merged
        }
        None => reference.to_owned(),
    }
}

/// Removes `.` and `..` segments while encoding, as RFC 3986 section 5.2.4
/// describes.
///
/// Empty segments stay in place, so `/a//b` keeps its double slash. A `..` that
/// escapes above the root is dropped, so `/../../x` becomes `/x`.
fn write_loop(output: &mut String, input: &str, set: Set, floor: usize, special: bool) {
    let mut rest = input;
    let is_separator = |byte: u8| byte == b'/' || (special && byte == b'\\');
    while !rest.is_empty() {
        let slash = rest
            .as_bytes()
            .first()
            .is_some_and(|byte| is_separator(*byte));
        let body = if slash { &rest[1..] } else { rest };
        let end = body
            .as_bytes()
            .iter()
            .position(|byte| is_separator(*byte))
            .unwrap_or(body.len());
        let segment = &body[..end];
        let tail = &body[end..];
        if is_dot_segment(segment) {
            rest = if slash && tail.is_empty() { "/" } else { tail };
        } else if is_dot_dot_segment(segment) {
            pop_segment(output, floor);
            rest = if slash && tail.is_empty() { "/" } else { tail };
        } else {
            if slash {
                output.push('/');
            }
            percent::encode_into(output, segment, set);
            rest = tail;
        }
    }
}

/// Returns the drive prefix of a file path, such as `/c:`.
pub(super) fn drive_prefix(path: &str) -> Option<&str> {
    let bytes = path.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        Some(&path[..3])
    } else {
        None
    }
}

/// Rewrites a leading `/c|` as `/c:`, the drive form that stays.
pub(super) fn normalize_drive(path: &str) -> Cow<'_, str> {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b'|'
        && (bytes.len() == 3 || bytes[3] == b'/')
    {
        let mut text = String::with_capacity(path.len());
        text.push_str(&path[..2]);
        text.push(':');
        text.push_str(&path[3..]);
        Cow::Owned(text)
    } else {
        Cow::Borrowed(path)
    }
}

/// Returns `true` for a path that starts with a drive letter.
pub(super) fn is_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && matches!(bytes[1], b':' | b'|')
        && (bytes.len() == 2 || bytes[2] == b'/')
}

/// Removes the last directory from the output, and keeps a trailing `/`.
fn pop_directory(output: &mut String, floor: usize) {
    if output.ends_with('/') {
        output.pop();
    }
    pop_segment(output, floor);
    output.push('/');
}

/// Removes the last path segment, and never touches bytes before `floor`.
fn pop_segment(output: &mut String, floor: usize) {
    let position = output.rfind('/').map_or(floor, |found| found.max(floor));
    output.truncate(position);
}

#[cfg(test)]
mod tests {
    use super::{merge, needs_dot_removal, write, write_joined};

    fn normalize(input: &str, special: bool) -> String {
        let mut output = String::new();
        write(&mut output, input, special);
        output
    }

    fn joined(base: &str, reference: &str) -> String {
        let mut output = String::new();
        write_joined(&mut output, base, reference, true, 0);
        output
    }

    #[test]
    fn removes_dot_segments() {
        assert_eq!(normalize("/a/./b", true), "/a/b");
        assert_eq!(normalize("/a/b/../c", true), "/a/c");
        assert_eq!(normalize("/a/..", true), "/");
        assert_eq!(normalize("/a/.", true), "/a/");
        assert_eq!(normalize("/..", true), "/");
        assert_eq!(normalize("/../..", true), "/");
        assert_eq!(normalize("/../../x", true), "/x");
        assert_eq!(normalize("/a//b", true), "/a//b");
    }

    #[test]
    fn merges_against_the_base_directory() {
        assert_eq!(merge("/a/b/c", "d"), "/a/b/d");
        assert_eq!(merge("/a/b/", "d"), "/a/b/d");
        assert_eq!(merge("/", "d"), "/d");
        assert_eq!(merge("", "d"), "d");
        assert_eq!(merge("/a", "../d"), "/../d");
    }

    #[test]
    fn joins_without_a_merged_string() {
        assert_eq!(joined("/a/b/c", "d"), "/a/b/d");
        assert_eq!(joined("/a/b/", "d"), "/a/b/d");
        assert_eq!(joined("/", "d"), "/d");
        assert_eq!(joined("/a/b/c", "../d"), "/a/d");
        assert_eq!(joined("/a/b/c", "../../d"), "/d");
        assert_eq!(joined("/a/b/c", "./d"), "/a/b/d");
        assert_eq!(joined("/a/b/c", "d/../e"), "/a/b/e");
        assert_eq!(joined("/a/b/c", "."), "/a/b/");
        assert_eq!(joined("/a/b/c", ".."), "/a/");
    }

    #[test]
    fn normalizes_encoded_paths() {
        assert_eq!(normalize("/a/./b/../c d", true), "/a/c%20d");
    }

    #[test]
    fn finds_paths_that_need_dot_removal() {
        assert!(needs_dot_removal("/a/./b"));
        assert!(needs_dot_removal("/a/.."));
        assert!(needs_dot_removal("../a"));
        assert!(!needs_dot_removal("/a/b"));
        assert!(!needs_dot_removal("/a.b"));
    }
}
