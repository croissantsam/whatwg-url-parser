//! Resolution of a relative reference against a base URL.

use super::authority::is_special_scheme;
use super::percent::{self, Set};
use super::{
    Span, Url, UrlError, is_valid_scheme, parse_absolute, path, preprocess, split_once_optional,
    validate_reference,
};
use encoding_rs::{Encoding, UTF_8};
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
        self.join_with_encoding(reference, UTF_8)
    }

    /// Resolves a reference, and encodes its query with `encoding`.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Url::join`].
    pub fn join_with_encoding(
        &self,
        reference: &str,
        encoding: &'static Encoding,
    ) -> Result<Self, UrlError> {
        let preprocessed = preprocess(reference);
        let trimmed = preprocessed.as_ref();
        let special = is_special_scheme(self.scheme());
        let is_file = self.scheme() == "file";
        let path_special = special || is_file;
        if trimmed.is_empty() {
            // An opaque base such as `about:blank` has no path to keep, so an
            // empty reference is a failure.
            if !self.host.is_some() && !self.path().starts_with('/') {
                return Err(UrlError::MissingAuthority);
            }
            return Ok(self.without_fragment());
        }

        // A reference that carries its own scheme is an absolute URL. Its
        // scheme decides whether a backslash is a path separator, so a
        // non-special reference such as `data:;\,b` keeps its backslash even
        // on a special base.
        if let Some(scheme) = scheme_prefix(trimmed) {
            let relative_with_base_scheme = special
                && scheme.eq_ignore_ascii_case(self.scheme())
                && !trimmed[scheme.len() + 1..].starts_with("//");
            let file_on_file = is_file
                && trimmed
                    .get(..5)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"))
                && !trimmed[5..].starts_with("//");
            if !relative_with_base_scheme && !file_on_file {
                return parse_absolute(validate_reference(trimmed)?, encoding);
            }
        }

        // A backslash is a separator in the path, not in a query or a
        // fragment, which keep it as data.
        let input = if path_special && trimmed.contains('\\') {
            let end = trimmed.find(['?', '#']).unwrap_or(trimmed.len());
            let (head, tail) = trimmed.split_at(end);
            Cow::Owned(format!("{}{}", head.replace('\\', "/"), tail))
        } else {
            Cow::Borrowed(trimmed)
        };
        let input = validate_reference(&input)?;
        // A `file:` reference on a `file:` base is relative to it.
        let after_file = is_file
            && input
                .get(..5)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"))
            && !input[5..].starts_with("//");
        let input = if after_file { &input[5..] } else { input };
        // A special reference with the base scheme is relative, as in
        // `http:foo.com` on an `http:` base. The prefix is removed here, not
        // with a second call, so the work happens once.
        let input = if after_file {
            input
        } else if let Some(scheme) = scheme_prefix(input) {
            if special
                && scheme.eq_ignore_ascii_case(self.scheme())
                && !input[scheme.len() + 1..].starts_with("//")
            {
                &input[scheme.len() + 1..]
            } else {
                return parse_absolute(input, encoding);
            }
        } else {
            input
        };

        let (before_fragment, fragment) = split_once_optional(input, '#');
        // A relative reference needs a path hierarchy. An opaque base, as in
        // `sc:sd`, accepts only an empty reference or a fragment.
        if before_fragment.is_empty() && fragment.is_none() {
            return Ok(self.without_fragment());
        }
        if !self.host.is_some() && !self.path().starts_with('/') && fragment.is_none() {
            return Err(UrlError::MissingAuthority);
        }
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
                scheme_end: self.scheme_end,
                username: self.username,
                password: self.password,
                host: self.host,
                port: self.port,
                path: self.path,
                query: self.query,
                fragment: fragment.unwrap_or(Span::NONE),
            });
        }

        let (path_part, query) = split_once_optional(before_fragment, '?');
        if path_part.starts_with("//") {
            let absolute = format!("{}:{}", self.scheme(), input);
            return parse_absolute(&absolute, encoding);
        }

        let mut text = String::with_capacity(self.text.len() + input.len() + 16);
        text.push_str(self.scheme());
        let scheme_end = text.len() as u32;
        text.push(':');

        let mut username = Span::NONE;
        let mut password = Span::NONE;
        let mut host = Span::NONE;
        if self.host.is_some() {
            text.push_str("//");
            if !self.slice(self.username).is_empty() || !self.slice(self.password).is_empty() {
                let start = text.len();
                text.push_str(self.slice(self.username));
                username = Span::new(start, text.len());
                if !self.slice(self.password).is_empty() {
                    text.push(':');
                    let start = text.len();
                    text.push_str(self.slice(self.password));
                    password = Span::new(start, text.len());
                }
                text.push('@');
            }
            let start = text.len();
            text.push_str(self.slice(self.host));
            host = Span::new(start, text.len());
            if let Some(value) = self.port {
                // Writing to a `String` cannot fail.
                let _ = write!(text, ":{value}");
            }
        }

        let mut path_start = text.len();
        if path_part.is_empty() {
            text.push_str(self.path());
        } else if is_file && path::is_drive_path(path_part) {
            // A drive letter replaces the path from the root.
            path::write(
                &mut text,
                &path::normalize_drive(&format!("/{path_part}")),
                true,
            );
        } else if path_part.starts_with('/') {
            if is_file && path_part == "/" {
                if let Some(drive) = path::drive_prefix(self.path()) {
                    text.push_str(drive);
                    text.push('/');
                } else {
                    text.push('/');
                }
            } else {
                path::write(&mut text, &path::normalize_drive(path_part), path_special);
            }
        } else if self.host.is_some() {
            // A host with an empty path joins from the root.
            let base = if self.path().is_empty() {
                "/"
            } else {
                self.path()
            };
            let floor = text.len() + path::drive_prefix(base).map_or(0, str::len);
            path::write_joined(&mut text, base, path_part, path_special, floor);
        } else {
            let merged = path::merge(self.path(), path_part);
            if path_special || self.path().starts_with('/') {
                path::write(&mut text, &merged, path_special);
            } else {
                path::write_opaque(&mut text, &merged);
            }
        }
        if !path_special && !self.host.is_some() {
            path_start = path::protect_double_slash(&mut text, path_start);
        }
        let path = Span::new(path_start, text.len());

        let query = match query {
            Some(value) => {
                text.push('?');
                let start = text.len();
                percent::encode_query_into(&mut text, value, special, encoding);
                Span::new(start, text.len())
            }
            None if path_part.is_empty() => {
                if self.query.is_some() {
                    text.push('?');
                    let start = text.len();
                    text.push_str(self.slice(self.query));
                    Span::new(start, text.len())
                } else {
                    Span::NONE
                }
            }
            None => Span::NONE,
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
            scheme_end,
            username,
            password,
            host,
            port: self.port,
            path,
            query,
            fragment: fragment.unwrap_or(Span::NONE),
        })
    }

    /// Returns a copy of this URL without its fragment.
    fn without_fragment(&self) -> Self {
        Self {
            text: self.text[..self.end_without_fragment()].to_owned(),
            scheme_end: self.scheme_end,
            username: self.username,
            password: self.password,
            host: self.host,
            port: self.port,
            path: self.path,
            query: self.query,
            fragment: Span::NONE,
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
