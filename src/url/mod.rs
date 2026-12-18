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
mod parse;
mod path;
mod percent;
mod relative;
mod setters;
use encoding_rs::{Encoding, UTF_8};
use parse::{parse_absolute, preprocess, split_once_optional, validate_reference};
use std::fmt;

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
