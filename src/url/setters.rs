//! The setters of the `URL` interface.
//!
//! A setter that cannot apply the value leaves the URL unchanged, as the URL
//! Standard says.

use super::authority::{is_special_scheme, parse_host, parse_host_field, remove_default_port};
use super::percent::{self, Set};
use super::{Span, Url, is_valid_scheme, path};

use std::borrow::Cow;
use std::fmt::Write as _;

impl Url {
    /// Sets the scheme, as the `protocol` setter does.
    pub fn set_protocol(&mut self, value: &str) {
        if too_long(value) {
            return;
        }
        let value = remove_tabs(value);
        let value = value.split(':').next().unwrap_or("");
        let scheme = value.to_ascii_lowercase();
        if !is_valid_scheme(&scheme) || scheme == self.scheme() {
            return;
        }
        let current = is_special_scheme(self.scheme());
        let next = is_special_scheme(&scheme);
        if current != next || scheme == "file" || self.scheme() == "file" {
            return;
        }
        let port = remove_default_port(&scheme, self.port());
        *self = assemble(Components {
            scheme: &scheme,
            username: self.username(),
            password: self.password(),
            host: self.host(),
            port,
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets the username. A URL without a host, or a `file:` URL, keeps it.
    pub fn set_username(&mut self, value: &str) {
        if too_long(value)
            || !self.host.is_some()
            || self.slice(self.host).is_empty()
            || self.scheme() == "file"
        {
            return;
        }
        let mut encoded = String::new();
        percent::encode_into(&mut encoded, value, Set::Userinfo);
        let username = if encoded.is_empty() && !self.password.is_some() {
            None
        } else {
            Some(encoded)
        };
        *self = assemble(Components {
            scheme: self.scheme(),
            username: username.as_deref(),
            password: self.password(),
            host: self.host(),
            port: self.port(),
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets the password. A URL without a host, or a `file:` URL, keeps it.
    pub fn set_password(&mut self, value: &str) {
        if too_long(value)
            || !self.host.is_some()
            || self.slice(self.host).is_empty()
            || self.scheme() == "file"
        {
            return;
        }
        let mut encoded = String::new();
        percent::encode_into(&mut encoded, value, Set::Userinfo);
        let password = if encoded.is_empty() {
            None
        } else {
            Some(encoded)
        };
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: password.as_deref(),
            host: self.host(),
            port: self.port(),
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets the host and, when the value has one, the port.
    pub fn set_host(&mut self, value: &str) {
        if too_long(value) || (!self.host.is_some() && !self.path().starts_with('/')) {
            return;
        }
        let special = is_special_scheme(self.scheme());
        let is_file = self.scheme() == "file";
        // A `file:` host is a domain, like a special one.
        let domain = special || is_file;
        let value = host_value(value, domain);
        if self.set_empty_host(&value, special) {
            return;
        }
        let Ok((host, port)) = parse_host_field(&value, domain) else {
            return;
        };
        // A `file:` URL has no port.
        if is_file && port.is_some() {
            return;
        }
        let host = if is_file && host.eq_ignore_ascii_case("localhost") {
            Cow::Borrowed("")
        } else {
            host
        };
        let port = match port {
            Some(port) => remove_default_port(self.scheme(), Some(port)),
            None => self.port,
        };
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: Some(&host),
            port,
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets the host and keeps the port.
    pub fn set_hostname(&mut self, value: &str) {
        if too_long(value) || (!self.host.is_some() && !self.path().starts_with('/')) {
            return;
        }
        let special = is_special_scheme(self.scheme());
        let is_file = self.scheme() == "file";
        let domain = special || is_file;
        let value = host_value(value, domain);
        if self.set_empty_host(&value, special) {
            return;
        }
        let Ok(host) = parse_host(&value, domain) else {
            return;
        };
        let host = if is_file && host.eq_ignore_ascii_case("localhost") {
            Cow::Borrowed("")
        } else {
            host
        };
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: Some(&host),
            port: self.port,
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets or clears the port. A non-number, or a number above 65535, keeps it.
    pub fn set_port(&mut self, value: &str) {
        if !self.host.is_some() || self.slice(self.host).is_empty() || self.scheme() == "file" {
            return;
        }
        // Tabs and newlines go first, as the standard removes them.
        let had_input = !value.is_empty();
        let value = remove_tabs(value);
        if value.is_empty() {
            if had_input {
                // A value of tabs or newlines alone leaves the port.
                return;
            }
            if self.port.is_none() {
                return;
            }
            *self = assemble(Components {
                scheme: self.scheme(),
                username: self.username(),
                password: self.password(),
                host: self.host(),
                port: None,
                path: self.path(),
                query: self.query(),
                fragment: self.fragment(),
            });
            return;
        }
        // A port reads its leading digits and ignores the rest.
        let digits = value.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return;
        }
        let Ok(port) = value[..digits].parse::<u16>() else {
            return;
        };
        let port = remove_default_port(self.scheme(), Some(port));
        if port == self.port {
            return;
        }
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: self.host(),
            port,
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets the path. An opaque path, which has no host and no leading `/`,
    /// keeps it.
    pub fn set_pathname(&mut self, value: &str) {
        if too_long(value) {
            return;
        }
        let mut value = remove_tabs(value);
        let special = is_special_scheme(self.scheme());
        let path_special = special || self.scheme() == "file";
        if !self.host.is_some() && !self.path().starts_with('/') {
            return;
        }
        if !value.is_empty()
            && !value.starts_with('/')
            && !(path_special && value.starts_with('\\'))
        {
            let mut prefixed = String::with_capacity(value.len() + 1);
            prefixed.push('/');
            prefixed.push_str(&value);
            value = Cow::Owned(prefixed);
        }
        let mut encoded = String::new();
        path::write(&mut encoded, &value, path_special);
        if encoded.is_empty() && (path_special || !self.host.is_some()) {
            encoded.push('/');
        }
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: self.host(),
            port: self.port(),
            path: &encoded,
            query: self.query(),
            fragment: self.fragment(),
        });
    }

    /// Sets or clears the query. A leading `?` is not part of the value.
    pub fn set_search(&mut self, value: &str) {
        if too_long(value) {
            return;
        }
        if value.is_empty() {
            if !self.query.is_some() {
                return;
            }
            *self = assemble(Components {
                scheme: self.scheme(),
                username: self.username(),
                password: self.password(),
                host: self.host(),
                port: self.port(),
                path: self.path(),
                query: None,
                fragment: self.fragment(),
            });
            return;
        }
        let value = remove_tabs(value);
        let value = value.strip_prefix('?').unwrap_or(&value);
        let mut encoded = String::new();
        percent::encode_into(
            &mut encoded,
            value,
            Set::Query {
                special: is_special_scheme(self.scheme()),
            },
        );
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: self.host(),
            port: self.port(),
            path: self.path(),
            query: Some(&encoded),
            fragment: self.fragment(),
        });
    }

    /// Sets or clears the fragment. A leading `#` is not part of the value.
    pub fn set_hash(&mut self, value: &str) {
        if too_long(value) {
            return;
        }
        if value.is_empty() {
            if !self.fragment.is_some() {
                return;
            }
            *self = assemble(Components {
                scheme: self.scheme(),
                username: self.username(),
                password: self.password(),
                host: self.host(),
                port: self.port(),
                path: self.path(),
                query: self.query(),
                fragment: None,
            });
            return;
        }
        let value = remove_tabs(value);
        let value = value.strip_prefix('#').unwrap_or(&value);
        let mut encoded = String::new();
        percent::encode_into(&mut encoded, value, Set::Fragment);
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: self.host(),
            port: self.port(),
            path: self.path(),
            query: self.query(),
            fragment: Some(&encoded),
        });
    }

    /// Parses a new absolute URL and replaces this one. An invalid value keeps
    /// the URL unchanged.
    pub fn set_href(&mut self, value: &str) {
        if let Ok(url) = Self::parse(value) {
            *self = url;
        }
    }

    /// Applies an empty host value, and reports whether it was handled.
    fn set_empty_host(&mut self, value: &str, special: bool) -> bool {
        if !value.is_empty() {
            return false;
        }
        if special || self.username.is_some() || self.password.is_some() || self.port.is_some() {
            return true;
        }
        *self = assemble(Components {
            scheme: self.scheme(),
            username: self.username(),
            password: self.password(),
            host: Some(""),
            port: self.port,
            path: self.path(),
            query: self.query(),
            fragment: self.fragment(),
        });
        true
    }
}

/// Returns `true` when a setter value cannot fit in a 32-bit span.
fn too_long(value: &str) -> bool {
    value.len() > u32::MAX as usize
}

/// Removes the ASCII tab and newline characters, which a setter value never
/// keeps.
fn remove_tabs(value: &str) -> Cow<'_, str> {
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
fn host_value(value: &str, special: bool) -> Cow<'_, str> {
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

/// The normalized components of a URL, before it is serialized.
///
/// The caller encodes the values.
struct Components<'a> {
    /// The scheme, without `:`.
    scheme: &'a str,
    /// The username, when the URL has one.
    username: Option<&'a str>,
    /// The password, when the URL has one.
    password: Option<&'a str>,
    /// The host, when the URL has one.
    host: Option<&'a str>,
    /// The port, when the URL has one.
    port: Option<u16>,
    /// The path, already serialized.
    path: &'a str,
    /// The query, without `?`.
    query: Option<&'a str>,
    /// The fragment, without `#`.
    fragment: Option<&'a str>,
}

/// Builds a URL from normalized components. The caller encodes the values.
fn assemble(components: Components<'_>) -> Url {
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
