//! Authority parsing: userinfo, host and port.

use super::percent::{self, Set};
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
pub(super) fn parse_authority(
    authority: &str,
    special: bool,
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
        if special || username.is_some() || password.is_some() {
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
        validate_ipv6(host)?;
        (Cow::Borrowed(host), port)
    } else {
        let (host, port) = match host_and_port.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_and_port, None),
        };
        (parse_host(host, special)?, port)
    };

    let port = match port {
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
        validate_ipv6(host)?;
        return Ok(Cow::Borrowed(host));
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
        reject_non_ipv4_number(text)?;
        if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Ok(Cow::Owned(text.to_ascii_lowercase()));
        }
        return Ok(decoded);
    }

    let ascii = super::domain_to_ascii(text)?;
    reject_non_ipv4_number(&ascii)?;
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
    if host.is_ascii() {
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
        validate_ipv6(host)?;
        (Cow::Borrowed(host), port)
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

/// Rejects a host whose last label is a number but which is not an IPv4
/// address. The URL Standard parses such a host as IPv4, and this crate does
/// not parse the shorthand forms.
fn reject_non_ipv4_number(host: &str) -> Result<(), super::UrlError> {
    let last = host.rsplit('.').next().unwrap_or("");
    let numeric = !last.is_empty()
        && (last.bytes().all(|byte| byte.is_ascii_digit())
            || (last.len() > 2
                && last[..2].eq_ignore_ascii_case("0x")
                && last[2..].bytes().all(|byte| byte.is_ascii_hexdigit())));
    if !numeric || is_ipv4(host) {
        return Ok(());
    }
    Err(super::UrlError::InvalidHost)
}

/// Returns `true` for a dotted quad of four decimal parts, each 0 to 255.
fn is_ipv4(host: &str) -> bool {
    let mut parts = 0;
    for part in host.split('.') {
        parts += 1;
        if part.is_empty() || (part.len() > 1 && part.starts_with('0')) {
            return false;
        }
        match part.parse::<u16>() {
            Ok(value) if value <= 255 => {}
            _ => return false,
        }
    }
    parts == 4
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
                '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|'
            )
            || (domain && character == '%')
    }) {
        return Err(super::UrlError::InvalidHost);
    }
    Ok(())
}

/// Accepts a bracketed IPv6 address with hex digits, colons and dots.
fn validate_ipv6(host: &str) -> Result<(), super::UrlError> {
    let Some(inner) = host.strip_prefix('[') else {
        return Err(super::UrlError::InvalidHost);
    };
    let Some(inner) = inner.strip_suffix(']') else {
        return Err(super::UrlError::InvalidHost);
    };
    if inner.is_empty()
        || !inner
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == ':' || character == '.')
    {
        return Err(super::UrlError::InvalidHost);
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::{parse_authority, remove_default_port};

    #[test]
    fn parses_userinfo_and_port() {
        let parsed = parse_authority("User:Pass@Example.COM:8080", true).unwrap();
        assert_eq!(parsed.username, Some("User"));
        assert_eq!(parsed.password, Some("Pass"));
        assert_eq!(parsed.host.as_ref(), "example.com");
        assert_eq!(parsed.port, Some(8080));
    }

    #[test]
    fn keeps_userinfo_unescaped() {
        let parsed = parse_authority("user name:pa@ss@example.test", true).unwrap();
        assert_eq!(parsed.username, Some("user name"));
        assert_eq!(parsed.password, Some("pa@ss"));
    }

    #[test]
    fn converts_a_non_ascii_host_for_a_special_scheme() {
        let parsed = parse_authority("\u{4f60}\u{597d}\u{4f60}\u{597d}", true).unwrap();
        assert_eq!(parsed.host.as_ref(), "xn--6qqa088eba");
    }

    #[test]
    fn encodes_a_non_ascii_host_for_another_scheme() {
        let parsed = parse_authority("\u{4f60}\u{597d}", false).unwrap();
        assert_eq!(parsed.host.as_ref(), "%E4%BD%A0%E5%A5%BD");
    }

    #[test]
    fn drops_default_ports() {
        assert_eq!(remove_default_port("http", Some(80)), None);
        assert_eq!(remove_default_port("https", Some(443)), None);
        assert_eq!(remove_default_port("ftp", Some(21)), None);
        assert_eq!(remove_default_port("http", Some(8080)), Some(8080));
        assert_eq!(remove_default_port("about", Some(80)), Some(80));
    }
}
