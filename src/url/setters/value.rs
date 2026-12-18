//! Setter value helpers: length check and tab removal.

use std::borrow::Cow;

/// Returns `true` when a setter value cannot fit in a 32-bit span.
pub(super) fn too_long(value: &str) -> bool {
    value.len() > u32::MAX as usize
}

/// Removes the ASCII tab and newline characters, which a setter value never
/// keeps.
pub(super) fn remove_tabs(value: &str) -> Cow<'_, str> {
    if value
        .bytes()
        .any(|byte| matches!(byte, b'\t' | b'\n' | b'\r'))
    {
        Cow::Owned(
            value
                .chars()
                .filter(|character| !matches!(character, '\t' | '\n' | '\r'))
                .collect(),
        )
    } else {
        Cow::Borrowed(value)
    }
}

/// Returns the part of a host value that the host parser reads. A separator
/// ends the host, and the rest is left out.
pub(super) fn host_value(value: &str, special: bool) -> Cow<'_, str> {
    let value = remove_tabs(value);
    let separators: &[char] = if special {
        &['/', '\\', '?', '#']
    } else {
        &['/', '?', '#']
    };
    match value.find(separators) {
        Some(end) => Cow::Owned(value[..end].to_owned()),
        None => value,
    }
}
