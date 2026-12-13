//! URL parsing, normalization and relative resolution.
//!
//! The parser follows the RFC 3986 structure with browser defaults for special
//! schemes. It accepts absolute URLs and resolves relative references against a
//! base URL. Dot segments are removed, percent escapes are normalized to
//! uppercase and bytes that a component does not allow are percent-encoded.
//!
//! Special schemes convert a non-ASCII host with IDNA. Not implemented yet:
//! `file:` host rules; non-ASCII hosts for other schemes; and full opaque path
//! behavior beyond simple merging.

mod authority;
mod path;
mod percent;
mod relative;
mod setters;
#[cfg(test)]
mod tests;

use authority::{is_special_scheme, parse_authority_with, remove_default_port};
use encoding_rs::{Encoding, UTF_8};
use std::borrow::Cow;
use std::fmt;
use std::fmt::Write as _;

/// A byte range into the serialized string.
///
/// Spans are 32-bit, so the parser rejects a serialized URL of 4 GiB or more.
/// The empty span at offset zero marks an absent component.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: u32,
    end: u32,
}

impl Span {
    /// The absent component.
    const NONE: Self = Self { start: 0, end: 0 };

    fn new(start: usize, end: usize) -> Self {
        Self {
            start: start as u32,
            end: end as u32,
        }
    }

    fn is_some(self) -> bool {
        self.start != 0 || self.end != 0
    }
}

/// A parsed absolute URL.
///
/// Create one with [`Url::parse`], or resolve a reference against an existing
/// URL with [`Url::join`]. [`Url::as_str`] returns the normalized form.
///
/// The URL keeps one serialized string. Every component is a span into that
/// string, so a URL costs one allocation to parse and none to read.
#[derive(Clone, Debug)]
pub struct Url {
    text: String,
    scheme_end: u32,
    username: Span,
    password: Span,
    host: Span,
    port: Option<u16>,
    path: Span,
    query: Span,
    fragment: Span,
}

impl Url {
    /// Parses an absolute URL.
    ///
    /// Leading and trailing C0 controls and spaces are removed, and ASCII tabs
    /// and newlines are dropped, as the URL Standard requires. Relative
    /// references need [`Url::join`] or [`Url::parse_with_base`].
    pub fn parse(input: &str) -> Result<Self, UrlError> {
        Self::parse_with_encoding(input, UTF_8)
    }

    /// Parses an absolute URL, and encodes its query with `encoding`.
    ///
    /// A page gives the encoding of its own document, so a query that holds a
    /// non-ASCII character is percent-encoded in that encoding. The fragment
    /// always uses UTF-8.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Url::parse`].
    pub fn parse_with_encoding(input: &str, encoding: &'static Encoding) -> Result<Self, UrlError> {
        let input = preprocess(input);
        let input = validate_reference(&input)?;
        parse_absolute(input, encoding)
    }

    /// Parses `input` against an optional base URL.
    ///
    /// With a base, this is the URL constructor: `input` is resolved as a
    /// reference. Without a base, `input` must be absolute.
    ///
    /// # Errors
    ///
    /// Returns the error of the base URL when it does not parse, and the error
    /// of `input` when it is absolute and invalid.
    pub fn parse_with_base(base: Option<&str>, input: &str) -> Result<Self, UrlError> {
        Self::parse_with_base_and_encoding(base, input, UTF_8)
    }

    /// Resolves a reference against a base, and encodes its query with
    /// `encoding`.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Url::parse_with_base`].
    pub fn parse_with_base_and_encoding(
        base: Option<&str>,
        input: &str,
        encoding: &'static Encoding,
    ) -> Result<Self, UrlError> {
        match base {
            Some(base) => Self::parse(base)?.join_with_encoding(input, encoding),
            None => Self::parse_with_encoding(input, encoding),
        }
    }

    /// Returns the lowercase scheme.
    pub fn scheme(&self) -> &str {
        &self.text[..self.scheme_end as usize]
    }

    /// Returns the username, when the URL has one.
    pub fn username(&self) -> Option<&str> {
        self.optional(self.username)
    }

    /// Returns the password, when the URL has one.
    pub fn password(&self) -> Option<&str> {
        self.optional(self.password)
    }

    /// Returns the lowercase host, when the URL has one.
    pub fn host(&self) -> Option<&str> {
        self.optional(self.host)
    }

    /// Returns the explicit port, when it is not the scheme default.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Returns the encoded path.
    pub fn path(&self) -> &str {
        self.slice(self.path)
    }

    /// Returns the encoded query without the `?` marker.
    pub fn query(&self) -> Option<&str> {
        self.optional(self.query)
    }

    /// Returns the encoded fragment without the `#` marker.
    pub fn fragment(&self) -> Option<&str> {
        self.optional(self.fragment)
    }

    /// Returns the origin of the URL, or `None` when the origin is opaque,
    /// which the URL Standard writes as `null`.
    ///
    /// A special scheme reports its tuple, so `https://example.test:8443/a`
    /// gives `https://example.test:8443`. A `blob:` URL reports the origin of
    /// the URL in its path when that URL uses `http:` or `https:`. Every other
    /// scheme has an opaque origin, and so does a `blob:` URL whose path is not
    /// an `http:` or `https:` URL.
    pub fn origin(&self) -> Option<String> {
        match self.scheme() {
            "http" | "https" | "ws" | "wss" | "ftp" => {
                let mut origin = format!("{}://", self.scheme());
                origin.push_str(self.host().unwrap_or_default());
                if let Some(port) = self.port {
                    origin.push(':');
                    origin.push_str(&port.to_string());
                }
                Some(origin)
            }
            "blob" => {
                let inner = Self::parse(self.path()).ok()?;
                matches!(inner.scheme(), "http" | "https")
                    .then(|| inner.origin())
                    .flatten()
            }
            _ => None,
        }
    }

    /// Returns the serialized URL in normalized form.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Returns a component as a slice of the serialized string.
    fn slice(&self, span: Span) -> &str {
        &self.text[span.start as usize..span.end as usize]
    }

    fn optional(&self, span: Span) -> Option<&str> {
        if span.is_some() {
            Some(self.slice(span))
        } else {
            None
        }
    }

    /// Returns the length of the URL without its fragment and `#` marker.
    fn end_without_fragment(&self) -> usize {
        if self.fragment.is_some() {
            (self.fragment.start as usize).saturating_sub(1)
        } else {
            self.text.len()
        }
    }
}

impl PartialEq for Url {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Url {}

impl fmt::Display for Url {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}

/// Converts a domain name to ASCII, as the URL Standard's domain to ASCII.
///
/// Percent escapes are not decoded here: the host parser does that first. An
/// ASCII name is lowercased without IDNA, so an existing `xn--` label stays as
/// it is. A non-ASCII name goes through UTS 46 with the URL deny list.
///
/// # Errors
///
/// Returns [`UrlError::InvalidHost`] when the name is empty, contains a
/// forbidden domain code point, or IDNA rejects it.
pub fn domain_to_ascii(input: &str) -> Result<String, UrlError> {
    if input.is_empty() {
        return Err(UrlError::InvalidHost);
    }
    if input.is_ascii() {
        authority::validate_domain(input)?;
        if input.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Ok(input.to_ascii_lowercase());
        }
        return Ok(input.to_owned());
    }
    let ascii = idna::domain_to_ascii_cow(input.as_bytes(), idna::AsciiDenyList::URL)
        .map_err(|_| UrlError::InvalidHost)?;
    let ascii = ascii.as_ref();
    authority::validate_domain(ascii)?;
    Ok(ascii.to_owned())
}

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

/// Returns `true` for a syntactically valid URL scheme.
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

pub(super) fn is_valid_scheme(scheme: &str) -> bool {
    let mut characters = scheme.chars();
    matches!(characters.next(), Some(first) if first.is_ascii_alphabetic())
        && characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        })
}

/// An invalid URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// The input is empty or only whitespace.
    Empty,
    /// No scheme was found where one is required.
    MissingScheme,
    /// The scheme contains invalid characters.
    InvalidScheme,
    /// A special scheme has no `//` authority.
    MissingAuthority,
    /// The host is empty or invalid.
    InvalidHost,
    /// The port is not a valid 16-bit number.
    InvalidPort,
    /// The input contains whitespace or control characters.
    InvalidCharacter,
    /// The serialized URL is 4 GiB or more.
    TooLong,
}

impl fmt::Display for UrlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Empty => "URL is empty",
            Self::MissingScheme => "URL has no scheme",
            Self::InvalidScheme => "URL scheme is invalid",
            Self::MissingAuthority => "URL requires an authority",
            Self::InvalidHost => "URL host is invalid",
            Self::InvalidPort => "URL port is invalid",
            Self::InvalidCharacter => "URL contains whitespace or control characters",
            Self::TooLong => "URL is too long",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for UrlError {}
