//! Resolution of a relative reference against a base URL.

use super::authority::is_special_scheme;
use super::percent::{self, Set};
use super::{
    Span, Url, UrlError, is_valid_scheme, parse_absolute, path, preprocess, split_once_optional,
    validate_reference,
};
use std::borrow::Cow;
use std::fmt::Write as _;

impl Url {
    /// Resolves a relative reference against this base URL.
    ///
    /// Handles empty references, fragments, queries, absolute paths,
    /// scheme-relative references such as `//host/path`, relative paths and
    /// absolute URLs. Relative paths merge with the base directory and drop
    /// dot segments.
    ///
    /// # Errors
    ///
    /// Returns [`UrlError::InvalidCharacter`] when the reference contains
    /// whitespace or control characters, and any absolute-URL error when the
    /// reference carries its own scheme.
    pub fn join(&self, reference: &str) -> Result<Self, UrlError> {
        let preprocessed = preprocess(reference);
        let trimmed = preprocessed.trim();
        let special = is_special_scheme(self.scheme());
        if trimmed.is_empty() {
            return Ok(self.without_fragment());
        }

        let input = if special && trimmed.contains('\\') {
            Cow::Owned(trimmed.replace('\\', "/"))
        } else {
            Cow::Borrowed(trimmed)
        };
        let input = validate_reference(&input)?;

        if scheme_prefix(input).is_some() {
            return parse_absolute(input);
        }

        let (before_fragment, fragment) = split_once_optional(input, '#');
        if before_fragment.is_empty() {
            let mut text = self.text[..self.end_without_fragment()].to_owned();
            let fragment = fragment.map(|value| {
                text.push('#');
                let start = text.len();
                percent::encode_into(&mut text, value, Set::Fragment);
                Span::new(start, text.len())
            });
            return Ok(Self {
                text,
                scheme: self.scheme,
                username: self.username,
                password: self.password,
                host: self.host,
                port: self.port,
                path: self.path,
                query: self.query,
                fragment,
            });
        }

        let (path_part, query) = split_once_optional(before_fragment, '?');
        if path_part.starts_with("//") {
            let absolute = format!("{}:{}", self.scheme(), input);
            return parse_absolute(&absolute);
        }

        let mut text = String::with_capacity(self.text.len() + input.len() + 16);
        let scheme_start = text.len();
        text.push_str(self.scheme());
        let scheme = Span::new(scheme_start, text.len());
        text.push(':');

        let mut username = None;
        let mut password = None;
        let mut host = None;
        if let Some(base_host) = self.host {
            text.push_str("//");
            if let Some(user) = self.username {
                let start = text.len();
                text.push_str(self.slice(user));
                username = Some(Span::new(start, text.len()));
                if let Some(secret) = self.password {
                    text.push(':');
                    let start = text.len();
                    text.push_str(self.slice(secret));
                    password = Some(Span::new(start, text.len()));
                }
                text.push('@');
            }
            let start = text.len();
            text.push_str(self.slice(base_host));
            host = Some(Span::new(start, text.len()));
            if let Some(value) = self.port {
                // Writing to a `String` cannot fail.
                let _ = write!(text, ":{value}");
            }
        }

        let path_start = text.len();
        if path_part.is_empty() {
            text.push_str(self.path());
        } else if path_part.starts_with('/') {
            path::write(&mut text, path_part, special);
        } else {
            let merged = path::merge(self.path(), path_part);
            path::write(&mut text, &merged, special);
        }
        let path = Span::new(path_start, text.len());

        let query = match query {
            Some(value) => {
                text.push('?');
                let start = text.len();
                percent::encode_into(&mut text, value, Set::Query { special });
                Some(Span::new(start, text.len()))
            }
            None if path_part.is_empty() => self.query.map(|span| {
                text.push('?');
                let start = text.len();
                text.push_str(self.slice(span));
                Span::new(start, text.len())
            }),
            None => None,
        };

        let fragment = fragment.map(|value| {
            text.push('#');
            let start = text.len();
            percent::encode_into(&mut text, value, Set::Fragment);
            Span::new(start, text.len())
        });
        if text.len() > u32::MAX as usize {
            return Err(UrlError::TooLong);
        }

        Ok(Self {
            text,
            scheme,
            username,
            password,
            host,
            port: self.port,
            path,
            query,
            fragment,
        })
    }

    /// Returns a copy of this URL without its fragment.
    fn without_fragment(&self) -> Self {
        Self {
            text: self.text[..self.end_without_fragment()].to_owned(),
            scheme: self.scheme,
            username: self.username,
            password: self.password,
            host: self.host,
            port: self.port,
            path: self.path,
            query: self.query,
            fragment: None,
        }
    }
}

/// Returns the scheme when the reference starts with one.
fn scheme_prefix(input: &str) -> Option<&str> {
    let (scheme, _) = input.split_once(':')?;
    if is_valid_scheme(scheme) {
        Some(scheme)
    } else {
        None
    }
}
