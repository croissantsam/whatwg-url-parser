//! Path merging and dot-segment removal.

use super::percent;

/// Encodes a path and removes its dot segments, and appends it to `output`.
pub(super) fn write(output: &mut String, input: &str, special: bool) {
    if needs_dot_removal(input) {
        let normalized = remove_dot_segments(input);
        percent::encode_into(output, &normalized, percent::Set::Path { special });
    } else {
        percent::encode_into(output, input, percent::Set::Path { special });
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

/// Removes `.` and `..` segments, as RFC 3986 section 5.2.4 describes.
///
/// Empty segments stay in place, so `/a//b` keeps its double slash. A `..` that
/// escapes above the root is dropped, so `/../../x` becomes `/x`.
pub(super) fn remove_dot_segments(path: &str) -> String {
    let mut output = String::with_capacity(path.len());
    let mut input = path;
    while !input.is_empty() {
        if let Some(rest) = input.strip_prefix("../") {
            input = rest;
        } else if let Some(rest) = input.strip_prefix("./") {
            input = rest;
        } else if input.starts_with("/./") {
            input = &input[2..];
        } else if input == "/." {
            input = "/";
        } else if input.starts_with("/../") {
            input = &input[3..];
            pop_segment(&mut output);
        } else if input == "/.." {
            input = "/";
            pop_segment(&mut output);
        } else if input == "." || input == ".." {
            input = "";
        } else {
            let end = match input.find('/') {
                Some(0) => input[1..]
                    .find('/')
                    .map_or(input.len(), |offset| offset + 1),
                Some(position) => position,
                None => input.len(),
            };
            output.push_str(&input[..end]);
            input = &input[end..];
        }
    }
    output
}

fn pop_segment(output: &mut String) {
    match output.rfind('/') {
        Some(position) => output.truncate(position),
        None => output.clear(),
    }
}

#[cfg(test)]
mod tests {
    use super::{merge, needs_dot_removal, remove_dot_segments, write};

    fn normalize(input: &str, special: bool) -> String {
        let mut output = String::new();
        write(&mut output, input, special);
        output
    }

    #[test]
    fn removes_dot_segments() {
        assert_eq!(remove_dot_segments("/a/./b"), "/a/b");
        assert_eq!(remove_dot_segments("/a/b/../c"), "/a/c");
        assert_eq!(remove_dot_segments("/a/.."), "/");
        assert_eq!(remove_dot_segments("/a/."), "/a/");
        assert_eq!(remove_dot_segments("/.."), "/");
        assert_eq!(remove_dot_segments("/../.."), "/");
        assert_eq!(remove_dot_segments("/../../x"), "/x");
        assert_eq!(remove_dot_segments("/a//b"), "/a//b");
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
