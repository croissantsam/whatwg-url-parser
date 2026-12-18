//! Serialization of normalized URL components.

use super::super::{Span, Url, path};
use std::fmt::Write as _;

/// The normalized components of a URL, before it is serialized.
///
/// The caller encodes the values.
pub(super) struct Components<'a> {
    /// The scheme, without `:`.
    pub(super) scheme: &'a str,
    /// The username, when the URL has one.
    pub(super) username: Option<&'a str>,
    /// The password, when the URL has one.
    pub(super) password: Option<&'a str>,
    /// The host, when the URL has one.
    pub(super) host: Option<&'a str>,
    /// The port, when the URL has one.
    pub(super) port: Option<u16>,
    /// The path, already serialized.
    pub(super) path: &'a str,
    /// The query, without `?`.
    pub(super) query: Option<&'a str>,
    /// The fragment, without `#`.
    pub(super) fragment: Option<&'a str>,
}

/// Builds a URL from normalized components. The caller encodes the values.
pub(super) fn assemble(components: Components<'_>) -> Url {
    let Components {
        scheme,
        username,
        password,
        host,
        port,
        path,
        query,
        fragment,
    } = components;
    let capacity = scheme.len()
        + path.len()
        + 32
        + username.map_or(0, str::len)
        + password.map_or(0, str::len)
        + host.map_or(0, str::len)
        + query.map_or(0, str::len)
        + fragment.map_or(0, str::len);
    let mut text = String::with_capacity(capacity);
    text.push_str(scheme);
    let scheme_end = text.len() as u32;
    text.push(':');

    let mut username_span = Span::NONE;
    let mut password_span = Span::NONE;
    let mut host_span = Span::NONE;
    if let Some(host) = host {
        text.push_str("//");
        if username.unwrap_or("").is_empty() && password.unwrap_or("").is_empty() {
            // The serializer leaves both markers out when both values are empty.
        } else {
            let start = text.len();
            if let Some(user) = username {
                text.push_str(user);
            }
            username_span = Span::new(start, text.len());
            if let Some(secret) = password {
                text.push(':');
                let start = text.len();
                text.push_str(secret);
                password_span = Span::new(start, text.len());
            }
            text.push('@');
        }
        let start = text.len();
        text.push_str(host);
        host_span = Span::new(start, text.len());
        if let Some(value) = port {
            // Writing to a `String` cannot fail.
            let _ = write!(text, ":{value}");
        }
    }

    let start = text.len();
    text.push_str(path);
    let start = if host.is_none() {
        path::protect_double_slash(&mut text, start)
    } else {
        start
    };
    let path_span = Span::new(start, text.len());
    let query_span = query.map(|value| {
        text.push('?');
        let start = text.len();
        text.push_str(value);
        Span::new(start, text.len())
    });
    let fragment_span = fragment.map(|value| {
        text.push('#');
        let start = text.len();
        text.push_str(value);
        Span::new(start, text.len())
    });

    Url {
        text,
        scheme_end,
        username: username_span,
        password: password_span,
        host: host_span,
        port,
        path: path_span,
        query: query_span.unwrap_or(Span::NONE),
        fragment: fragment_span.unwrap_or(Span::NONE),
    }
}
