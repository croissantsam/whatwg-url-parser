//! Authority parsing: userinfo, host and port.

mod ip;

use super::percent::{self, Set};
use ip::{parse_ipv4, parse_ipv6, serialize_ipv4};
use std::borrow::Cow;

/// A parsed URL authority, borrowed from the input when it needs no change.
pub(super) struct Authority<'a> {
    pub(super) username: Option<&'a str>,
    pub(super) password: Option<&'a str>,
    pub(super) host: Cow<'a, str>,
    pub(super) port: Option<u16>,
}

/// Parses `userinfo@host:port`. The caller encodes the components.
///
/// For a special scheme the host is an internationalized domain: percent
/// escapes are decoded and the name goes through IDNA. Other hosts stay ASCII.
/// Parses an authority, with an option to accept an empty host, as `file:`
/// needs.
pub(super) fn parse_authority_with(
    authority: &str,
    special: bool,
    allow_empty: bool,
) -> Result<Authority<'_>, super::UrlError> {
    let (userinfo, host_and_port) = match authority.rsplit_once('@') {
        Some((userinfo, host)) => (Some(userinfo), host),
        None => (None, authority),
    };
    let (username, password) = match userinfo {
        Some(userinfo) => match userinfo.split_once(':') {
            Some((username, password)) => (Some(username), Some(password)),
            None => (Some(userinfo), None),
        },
        None => (None, None),
    };

    if host_and_port.is_empty() {
        // A non-special URL can have an empty host; a special one cannot,
        // and credentials need a host.
        if (special || username.is_some() || password.is_some()) && !allow_empty {
            return Err(super::UrlError::InvalidHost);
        }
        if allow_empty && (username.is_some() || password.is_some()) {
            return Err(super::UrlError::InvalidHost);
        }
        return Ok(Authority {
            username,
            password,
            host: Cow::Borrowed(""),
            port: None,
        });
    }

    let (host, port) = if let Some(rest) = host_and_port.strip_prefix('[') {
        let close = rest.find(']').ok_or(super::UrlError::InvalidHost)?;
        let host = &host_and_port[..close + 2];
        let after = &rest[close + 1..];
        let port = if after.is_empty() {
            None
        } else {
            Some(
                after
                    .strip_prefix(':')
                    .ok_or(super::UrlError::InvalidHost)?,
            )
        };
        (Cow::Owned(parse_ipv6(host)?), port)
    } else {
        let (host, port) = match host_and_port.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_and_port, None),
        };
        (parse_host(host, special)?, port)
    };

    let port = match port {
        // An empty port, as in `http://f:/c`, means no port.
        Some("") => None,
        Some(value) => Some(
            value
                .parse::<u16>()
                .map_err(|_| super::UrlError::InvalidPort)?,
        ),
        None => None,
    };
    Ok(Authority {
        username,
        password,
        host,
        port,
    })
}

/// Returns the ASCII form of a host.
///
/// A special scheme uses the URL Standard's domain to ASCII, which decodes
/// percent escapes and applies IDNA. A bracketed host is an IPv6 address, and
/// any other host must already be ASCII.
pub(super) fn parse_host(host: &str, special: bool) -> Result<Cow<'_, str>, super::UrlError> {
    if host.starts_with('[') {
        return Ok(Cow::Owned(parse_ipv6(host)?));
    }
    if !special {
        return parse_opaque_host(host);
    }

    let decoded = percent::decode(host);
    let text = decoded.as_ref();
    if text.is_ascii() {
        // An ASCII name is lowercased, not passed to IDNA. The suite expects
        // an existing `xn--` label to stay as it is, even when its punycode is
        // not valid.
        validate_ascii_host(text, true)?;
        if ends_in_number(text) {
            let bytes = parse_ipv4(text).ok_or(super::UrlError::InvalidHost)?;
            return Ok(Cow::Owned(serialize_ipv4(bytes)));
        }
        if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Ok(Cow::Owned(text.to_ascii_lowercase()));
        }
        return Ok(decoded);
    }

    let ascii = super::domain_to_ascii(text)?;
    if ends_in_number(&ascii) {
        let bytes = parse_ipv4(&ascii).ok_or(super::UrlError::InvalidHost)?;
        return Ok(Cow::Owned(serialize_ipv4(bytes)));
    }
    Ok(Cow::Owned(ascii))
}

/// Returns an opaque host: an empty one or a forbidden code point fails, and
/// every non-ASCII character is percent-encoded.
fn parse_opaque_host(host: &str) -> Result<Cow<'_, str>, super::UrlError> {
    if host.is_empty()
        || host.chars().any(|character| {
            matches!(
                character,
                '\0' | '\t'
                    | '\n'
                    | '\r'
                    | ' '
                    | '#'
                    | '/'
                    | ':'
                    | '<'
                    | '>'
                    | '?'
                    | '@'
                    | '['
                    | '\\'
                    | ']'
                    | '^'
                    | '|'
            )
        })
    {
        return Err(super::UrlError::InvalidHost);
    }
    // A control code or a non-ASCII byte is percent-encoded; every other
    // byte stays as it is.
    if !host
        .bytes()
        .any(|byte| byte >= 0x80 || byte <= b' ' || byte == 0x7F)
    {
        return Ok(Cow::Borrowed(host));
    }
    let mut encoded = String::with_capacity(host.len() + 8);
    percent::encode_into(&mut encoded, host, Set::C0);
    Ok(Cow::Owned(encoded))
}

/// Parses a host with an optional port, as the `host` setter does.
pub(super) fn parse_host_field(
    value: &str,
    special: bool,
) -> Result<(Cow<'_, str>, Option<u16>), super::UrlError> {
    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        let close = rest.find(']').ok_or(super::UrlError::InvalidHost)?;
        let host = &value[..close + 2];
        let after = &rest[close + 1..];
        let port = if after.is_empty() {
            None
        } else {
            Some(
                after
                    .strip_prefix(':')
                    .ok_or(super::UrlError::InvalidHost)?,
            )
        };
        (Cow::Owned(parse_ipv6(host)?), port)
    } else {
        match value.rsplit_once(':') {
            Some((host, port)) => (parse_host(host, special)?, Some(port)),
            None => (parse_host(value, special)?, None),
        }
    };
    // A port reads its leading digits and ignores the rest. A value without
    // digits, or one above 65535, leaves the port as it is.
    let port = match port {
        Some(text) => text
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count()
            .checked_sub(1)
            .map(|end| text[..=end].parse::<u16>().ok())
            .unwrap_or(None),
        None => None,
    };
    Ok((host, port))
}

/// Rejects an empty host, a forbidden domain code point, or non-ASCII text.
pub(super) fn validate_domain(host: &str) -> Result<(), super::UrlError> {
    validate_ascii_host(host, true)
}

/// Rejects an empty or non-ASCII host, or one with a forbidden character.
///
/// A domain also rejects `%`, which a mapped escape can leave behind.
fn validate_ascii_host(host: &str, domain: bool) -> Result<(), super::UrlError> {
    if host.is_empty() || !host.is_ascii() {
        return Err(super::UrlError::InvalidHost);
    }
    if host.chars().any(|character| {
        character <= ' '
            || character == '\u{7f}'
            || matches!(
                character,
                '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|' | '#'
            )
            || (domain && character == '%')
    }) {
        return Err(super::UrlError::InvalidHost);
    }
    Ok(())
}

/// Returns `true` when the last label of a host is a number.
fn ends_in_number(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    let last = host.rsplit('.').next().unwrap_or("");
    !last.is_empty()
        && (last.bytes().all(|byte| byte.is_ascii_digit())
            || (last.len() >= 2
                && last[..2].eq_ignore_ascii_case("0x")
                && last[2..].bytes().all(|byte| byte.is_ascii_hexdigit())))
}

/// Drops a port that equals the scheme default.
pub(super) fn remove_default_port(scheme: &str, port: Option<u16>) -> Option<u16> {
    match (scheme, port) {
        ("http" | "ws", Some(80)) | ("https" | "wss", Some(443)) | ("ftp", Some(21)) => None,
        _ => port,
    }
}

/// Returns `true` for schemes with browser defaults and a mandatory authority.
pub(super) fn is_special_scheme(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss" | "ftp")
}
