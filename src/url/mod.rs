//! URL parsing, normalization and relative resolution.
//!
//! The parser follows the RFC 3986 structure with browser defaults for special
//! schemes. It accepts absolute URLs and resolves relative references against a
//! base URL. Dot segments are removed, percent escapes are normalized to
//! uppercase and bytes that a component does not allow are percent-encoded.
//!
//! Not implemented yet: IDNA conversion, so hosts must be ASCII; `file:` host
//! rules; and full opaque path behavior beyond simple merging.

mod authority;
mod path;
mod percent;
mod relative;
#[cfg(test)]
mod tests;

use authority::{is_special_scheme, parse_authority, remove_default_port};
use std::borrow::Cow;
use std::fmt;

/// A parsed absolute URL.
///
/// Create one with [`Url::parse`], or resolve a reference against an existing
/// URL with [`Url::join`]. [`Url::as_str`] serializes the normalized form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    scheme: String,
    username: Option<String>,
    password: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

impl Url {
    /// Parses an absolute URL.
    ///
    /// Leading and trailing C0 controls and spaces are removed, and ASCII tabs
    /// and newlines are dropped, as the URL Standard requires. Relative
    /// references need [`Url::join`] or [`Url::parse_with_base`].
    pub fn parse(input: &str) -> Result<Self, UrlError> {
        let input = preprocess(input);
        let input = validate_reference(&input)?;
        parse_absolute(input)
    }

    /// Parses `input` against an optional base URL.
    ///
    /// With a base, this is the URL constructor: `input` is resolved as a
    /// reference. Without a base, `input` must be absolute.
    ///
    /// # Errors
    ///
    /// Returns the error of the base URL when it does not parse, the error of
    /// `input` when it is absolute and invalid, and [`UrlError::InvalidCharacter`]
    /// when a relative reference contains whitespace.
    pub fn parse_with_base(base: Option<&str>, input: &str) -> Result<Self, UrlError> {
        match base {
            Some(base) => Self::parse(base)?.join(input),
            None => Self::parse(input),
        }
    }

    /// Returns the lowercase scheme.
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// Returns the username, when the URL has one.
    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }

    /// Returns the password, when the URL has one.
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Returns the lowercase host, when the URL has one.
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// Returns the explicit port, when it is not the scheme default.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Returns the encoded path.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Returns the encoded query without the `?` marker.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// Returns the encoded fragment without the `#` marker.
    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// Serializes the URL in normalized form.
    pub fn as_str(&self) -> String {
        let mut output = String::with_capacity(
            self.scheme.len()
                + self.path.len()
                + self.host.as_ref().map_or(0, String::len)
                + self.query.as_ref().map_or(0, String::len)
                + self.fragment.as_ref().map_or(0, String::len)
                + 8,
        );
        output.push_str(&self.scheme);
        output.push(':');

        if let Some(host) = &self.host {
            output.push_str("//");
            if let Some(username) = &self.username {
                output.push_str(username);
                if let Some(password) = &self.password {
                    output.push(':');
                    output.push_str(password);
                }
                output.push('@');
            }
            output.push_str(host);
            if let Some(port) = self.port {
                output.push(':');
                output.push_str(&port.to_string());
            }
        }
        output.push_str(&self.path);
        if let Some(query) = &self.query {
            output.push('?');
            output.push_str(query);
        }
        if let Some(fragment) = &self.fragment {
            output.push('#');
            output.push_str(fragment);
        }
        output
    }
}

impl fmt::Display for Url {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.as_str())
    }
}

/// Parses an already trimmed and validated absolute URL.
pub(super) fn parse_absolute(input: &str) -> Result<Url, UrlError> {
    let (before_fragment, fragment) = split_once_optional(input, '#');
    let (before_query, query) = split_once_optional(before_fragment, '?');
    let (scheme, rest) = before_query
        .split_once(':')
        .ok_or(UrlError::MissingScheme)?;
    if !is_valid_scheme(scheme) {
        return Err(UrlError::InvalidScheme);
    }
    let scheme = scheme.to_ascii_lowercase();
    let special = is_special_scheme(&scheme);
    let rest: Cow<'_, str> = if special && rest.contains('\\') {
        Cow::Owned(rest.replace('\\', "/"))
    } else {
        Cow::Borrowed(rest)
    };

    let mut url = Url {
        scheme,
        username: None,
        password: None,
        host: None,
        port: None,
        path: String::new(),
        query: query.map(|value| percent::normalize_query(value, special)),
        fragment: fragment.map(percent::normalize_fragment),
    };

    if let Some(authority_and_path) = rest.strip_prefix("//") {
        let split = authority_and_path
            .find('/')
            .unwrap_or(authority_and_path.len());
        let authority = &authority_and_path[..split];
        let raw_path = &authority_and_path[split..];
        let parsed = parse_authority(authority)?;
        url.username = parsed.username;
        url.password = parsed.password;
        url.port = remove_default_port(&url.scheme, parsed.port);
        url.host = Some(parsed.host);
        url.path = if raw_path.is_empty() {
            "/".to_owned()
        } else {
            path::normalize(raw_path, special)
        };
    } else {
        if is_special_scheme(&url.scheme) {
            return Err(UrlError::MissingAuthority);
        }
        url.path = percent::normalize_path(&rest, special);
    }

    Ok(url)
}

/// Removes the characters that the URL Standard drops before parsing.
///
/// Leading and trailing C0 controls and spaces are removed, and every ASCII tab
/// or newline is removed, even inside a component.
pub(super) fn preprocess(input: &str) -> String {
    let trimmed = input.trim_matches(|character: char| character <= ' ');
    if trimmed.contains(['\t', '\n', '\r']) {
        trimmed
            .chars()
            .filter(|character| !matches!(character, '\t' | '\n' | '\r'))
            .collect()
    } else {
        trimmed.to_owned()
    }
}

/// Trims surrounding whitespace and rejects empty or illegal input.
pub(super) fn validate_reference(input: &str) -> Result<&str, UrlError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(UrlError::Empty);
    }
    if trimmed
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(UrlError::InvalidCharacter);
    }
    Ok(trimmed)
}

/// Splits at the first delimiter and reports whether the delimiter was found.
pub(super) fn split_once_optional(input: &str, delimiter: char) -> (&str, Option<&str>) {
    match input.split_once(delimiter) {
        Some((before, after)) => (before, Some(after)),
        None => (input, None),
    }
}

/// Returns `true` for a syntactically valid URL scheme.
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
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for UrlError {}
