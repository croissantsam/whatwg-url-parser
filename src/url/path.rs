//! Path merging and dot-segment removal.

use super::percent::{self, Set};

/// Encodes a path and removes its dot segments, and appends it to `output`.
pub(super) fn write(output: &mut String, input: &str, special: bool) {
    let set = Set::Path { special };
    let floor = output.len();
    if needs_dot_removal(input) {
        write_loop(output, input, set, floor);
    } else {
        percent::encode_into(output, input, set);
    }
}

/// Resolves a relative path against a base path and appends it to `output`.
///
/// This is [`merge`] followed by [`write`], without the merged string: the base
/// directory is copied, leading dot segments pop it, and the rest is encoded.
pub(super) fn write_joined(output: &mut String, base: &str, reference: &str, special: bool) {
    let set = Set::Path { special };
    let floor = output.len();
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
        write_loop(output, rest, set, floor);
    } else {
        percent::encode_into(output, rest, set);
    }
}

/// Returns `true` when a path can contain a `.` or `..` segment.
pub(super) fn needs_dot_removal(input: &str) -> bool {
    input.contains("/.")
        || input == "."
        || input == ".."
        || input.starts_with("./")
        || input.starts_with("../")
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
fn write_loop(output: &mut String, input: &str, set: Set, floor: usize) {
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("../") {
            rest = after;
        } else if let Some(after) = rest.strip_prefix("./") {
            rest = after;
        } else if rest.starts_with("/./") {
            rest = &rest[2..];
        } else if rest == "/." {
            rest = "/";
        } else if rest.starts_with("/../") {
            rest = &rest[3..];
            pop_segment(output, floor);
        } else if rest == "/.." {
            rest = "/";
            pop_segment(output, floor);
        } else if rest == "." || rest == ".." {
            rest = "";
        } else {
            let end = match rest.find('/') {
                Some(0) => rest[1..].find('/').map_or(rest.len(), |offset| offset + 1),
                Some(position) => position,
                None => rest.len(),
            };
            percent::encode_into(output, &rest[..end], set);
            rest = &rest[end..];
        }
    }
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
        write_joined(&mut output, base, reference, true);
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
