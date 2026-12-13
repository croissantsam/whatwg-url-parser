//! Resolution of a relative reference against a base URL.

use super::authority::is_special_scheme;
use super::percent;
use super::{
    Url, UrlError, is_valid_scheme, parse_absolute, path, preprocess, split_once_optional,
    validate_reference,
};
use std::borrow::Cow;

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
        if trimmed.is_empty() {
            let mut result = self.clone();
            result.fragment = None;
            return Ok(result);
        }

        let special = is_special_scheme(&self.scheme);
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
        let fragment = fragment.map(percent::normalize_fragment);
        if before_fragment.is_empty() {
            let mut result = self.clone();
            result.fragment = fragment;
            return Ok(result);
        }

        let (path_part, query) = split_once_optional(before_fragment, '?');
        let query = query.map(|value| percent::normalize_query(value, special));

        if path_part.starts_with("//") {
            let reference = format!("{}:{}", self.scheme, input);
            return parse_absolute(&reference);
        }

        let resolved_path = if path_part.starts_with('/') {
            path::normalize(path_part, special)
        } else if path_part.is_empty() {
            self.path.clone()
        } else {
            path::normalize(&path::merge(&self.path, path_part), special)
        };

        let resolved_query = if path_part.is_empty() {
            query.or_else(|| self.query.clone())
        } else {
            query
        };

        Ok(Url {
            scheme: self.scheme.clone(),
            username: self.username.clone(),
            password: self.password.clone(),
            host: self.host.clone(),
            port: self.port,
            path: resolved_path,
            query: resolved_query,
            fragment,
        })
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
