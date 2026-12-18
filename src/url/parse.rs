//! Parsing of an absolute URL from a trimmed and validated input.

use super::authority::{is_special_scheme, parse_authority_with, remove_default_port};
use super::{Span, Url, UrlError, is_valid_scheme, path, percent};
use encoding_rs::Encoding;
use std::borrow::Cow;
use std::fmt::Write as _;

/// Parses an already trimmed and validated absolute URL.
pub(super) fn parse_absolute(input: &str, encoding: &'static Encoding) -> Result<Url, UrlError> {
    let (before_fragment, fragment) = split_once_optional(input, '#');
    let (before_query, query) = split_once_optional(before_fragment, '?');
    let (scheme, rest) = before_query
        .split_once(':')
        .ok_or(UrlError::MissingScheme)?;
    if !is_valid_scheme(scheme) {
        return Err(UrlError::InvalidScheme);
    }

    let mut text = String::with_capacity(input.len() + 16);
    for character in scheme.chars() {
        text.push(character.to_ascii_lowercase());
    }
    let scheme_end = text.len();
    let special = is_special_scheme(&text[..scheme_end]);
    let is_file = &text[..scheme_end] == "file";
    text.push(':');

    let rest: Cow<'_, str> = if (special || is_file) && rest.contains('\\') {
        Cow::Owned(rest.replace('\\', "/"))
    } else {
        Cow::Borrowed(rest)
    };

    let mut username = Span::NONE;
    let mut password = Span::NONE;
    let mut host = Span::NONE;
    let mut port = None;
    let mut path_start;
    // A special URL without `//`, as in `http:example.com/`, still reads an
    // authority: any leading slash does not matter.
    let rest: Cow<'_, str> = if special && !rest.starts_with("//") {
        Cow::Owned(format!("//{}", rest.trim_start_matches(['/', '\\'])))
    } else {
        rest
    };
    if let Some(authority_and_path) = rest.strip_prefix("//") {
        // A special URL ignores any extra slash before the authority, so
        // `http:////test` reads the host `test`.
        let authority_and_path = if special && authority_and_path.starts_with(['/', '\\']) {
            authority_and_path.trim_start_matches(['/', '\\'])
        } else {
            authority_and_path
        };
        let split = authority_and_path
            .find('/')
            .unwrap_or(authority_and_path.len());
        let host_part = &authority_and_path[..split];
        let raw_path: Cow<'_, str>;
        text.push_str("//");
        if is_file && is_windows_drive(host_part) {
            // A drive letter in the host moves into the path, and the host
            // stays empty.
            let start = text.len();
            host = Span::new(start, text.len());
            raw_path = Cow::Owned(format!("/{host_part}{}", &authority_and_path[split..]));
        } else {
            // A `file:` host is a domain that may be empty.
            let parsed = parse_authority_with(host_part, special || is_file, is_file)?;
            if is_file
                && (parsed.username.is_some() || parsed.password.is_some() || parsed.port.is_some())
            {
                return Err(UrlError::InvalidHost);
            }
            if let Some(user) = parsed.username {
                // Empty credentials, as in `https://:@test`, leave no `@`.
                let secret = parsed.password.unwrap_or("");
                if !user.is_empty() || !secret.is_empty() {
                    let start = text.len();
                    percent::encode_into(&mut text, user, percent::Set::Userinfo);
                    username = Span::new(start, text.len());
                    if !secret.is_empty() {
                        text.push(':');
                        let start = text.len();
                        percent::encode_into(&mut text, secret, percent::Set::Userinfo);
                        password = Span::new(start, text.len());
                    }
                    text.push('@');
                }
            }
            let name: &str = if is_file && parsed.host.eq_ignore_ascii_case("localhost") {
                ""
            } else {
                parsed.host.as_ref()
            };
            let start = text.len();
            if special || is_file {
                for character in name.chars() {
                    text.push(character.to_ascii_lowercase());
                }
            } else {
                // An opaque host keeps its case and its escapes.
                text.push_str(name);
            }
            host = Span::new(start, text.len());
            port = remove_default_port(&text[..scheme_end], parsed.port);
            if let Some(value) = port {
                // Writing to a `String` cannot fail.
                let _ = write!(text, ":{value}");
            }
            raw_path = Cow::Borrowed(&authority_and_path[split..]);
        }
        path_start = text.len();
        if is_file {
            let path_text = file_path(&raw_path);
            let floor = text.len() + path::drive_prefix(&path_text).map_or(0, str::len);
            path::write_with_floor(&mut text, &path_text, true, floor);
        } else if raw_path.is_empty() {
            // A special URL always has a path, which starts at the root.
            if special {
                text.push('/');
            }
        } else {
            path::write(&mut text, &raw_path, special);
        }
    } else if is_file {
        // A `file:` URL without `//` starts at the root and keeps an empty
        // host.
        text.push_str("//");
        let start = text.len();
        host = Span::new(start, text.len());
        path_start = text.len();
        path::write(&mut text, &file_path(&rest), true);
    } else {
        if special {
            return Err(UrlError::MissingAuthority);
        }
        path_start = text.len();
        if rest.starts_with('/') {
            // A non-special URL still has a normal path when it starts with a
            // slash, so its dot segments are removed.
            path::write(&mut text, &rest, false);
        } else {
            path::write_opaque(&mut text, &rest);
        }
    }
    if !special && !is_file && !host.is_some() {
        path_start = path::protect_double_slash(&mut text, path_start);
    }
    let path_range = Span::new(path_start, text.len());

    let query = query.map(|value| {
        text.push('?');
        let start = text.len();
        percent::encode_query_into(&mut text, value, special, encoding);
        Span::new(start, text.len())
    });
    let fragment = fragment.map(|value| {
        text.push('#');
        let start = text.len();
        percent::encode_into(&mut text, value, percent::Set::Fragment);
        Span::new(start, text.len())
    });
    if text.len() > u32::MAX as usize {
        return Err(UrlError::TooLong);
    }

    Ok(Url {
        text,
        scheme_end: scheme_end as u32,
        username,
        password,
        host,
        port,
        path: path_range,
        query: query.unwrap_or(Span::NONE),
        fragment: fragment.unwrap_or(Span::NONE),
    })
}

/// Removes the characters that the URL Standard drops before parsing.
///
/// Leading and trailing C0 controls and spaces are removed, and every ASCII tab
/// or newline is removed, even inside a component.
pub(super) fn preprocess(input: &str) -> Cow<'_, str> {
    // A byte above a space can start or end the text, because a byte of a
    // multi-byte character is above a space too.
    let bytes = input.as_bytes();
    let start = bytes
        .iter()
        .position(|byte| *byte > b' ')
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| *byte > b' ')
        .map_or(start, |position| position + 1);
    let trimmed = &input[start..end];
    if trimmed
        .as_bytes()
        .iter()
        .any(|byte| matches!(byte, b'\t' | b'\n' | b'\r'))
    {
        Cow::Owned(
            trimmed
                .chars()
                .filter(|character| !matches!(character, '\t' | '\n' | '\r'))
                .collect(),
        )
    } else if trimmed.len() == input.len() {
        Cow::Borrowed(input)
    } else {
        Cow::Borrowed(trimmed)
    }
}

/// Rejects empty input. The caller trims the surrounding whitespace before
/// this call, and a space inside a component is data.
pub(super) fn validate_reference(input: &str) -> Result<&str, UrlError> {
    if input.is_empty() {
        return Err(UrlError::Empty);
    }
    Ok(input)
}

/// Splits at the first delimiter and reports whether the delimiter was found.
pub(super) fn split_once_optional(input: &str, delimiter: char) -> (&str, Option<&str>) {
    match input.split_once(delimiter) {
        Some((before, after)) => (before, Some(after)),
        None => (input, None),
    }
}

/// Returns `true` for a Windows drive letter, as a `file:` host accepts.
fn is_windows_drive(host: &str) -> bool {
    let bytes = host.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && matches!(bytes[1], b':' | b'|')
}

/// Returns a `file:` path that starts at the root, with a normal drive letter.
fn file_path(raw: &str) -> Cow<'_, str> {
    if raw.starts_with('/') {
        return path::normalize_drive(raw);
    }
    let owned = format!("/{raw}");
    match path::normalize_drive(&owned) {
        Cow::Owned(text) => Cow::Owned(text),
        Cow::Borrowed(_) => Cow::Owned(owned),
    }
}
