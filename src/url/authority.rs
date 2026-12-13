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
#[cfg(test)]
pub(super) fn parse_authority(
    authority: &str,
    special: bool,
) -> Result<Authority<'_>, super::UrlError> {
    parse_authority_with(authority, special, false)
}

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

/// Parses an IPv4 address, including the octal, hex and short forms.
fn parse_ipv4(host: &str) -> Option<[u8; 4]> {
    let host = host.strip_suffix('.').unwrap_or(host);
    let mut numbers = [0u64; 4];
    let mut parts = 0;
    for part in host.split('.') {
        if parts == 4 {
            return None;
        }
        numbers[parts] = parse_ipv4_number(part)?;
        parts += 1;
    }
    if parts == 0 || parts > 4 {
        return None;
    }
    for (index, number) in numbers.iter().take(parts - 1).enumerate() {
        if *number > 255 {
            return None;
        }
        let _ = index;
    }
    let last = parts - 1;
    if numbers[last] >= 256u64.pow((5 - parts) as u32) {
        return None;
    }
    let mut value = numbers[last];
    for (index, number) in numbers.iter().take(last).enumerate() {
        value += number * 256u64.pow((3 - index) as u32);
    }
    if value > u64::from(u32::MAX) {
        return None;
    }
    let value = value as u32;
    Some([
        (value >> 24) as u8,
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ])
}

/// Parses one part of an IPv4 address in its own radix.
fn parse_ipv4_number(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let (radix, digits, prefixed) =
        if let Some(rest) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            (16, rest, true)
        } else if part.len() > 1 && part.starts_with('0') {
            (8, &part[1..], true)
        } else {
            (10, part, false)
        };
    if digits.is_empty() {
        // `0x` alone is a zero, as the standard allows.
        return prefixed.then_some(0);
    }
    u64::from_str_radix(digits, radix).ok()
}

/// Parses a dotted decimal quad, the only form that an IPv6 address takes.
fn parse_ipv4_decimal(piece: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = piece.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut bytes = [0u8; 4];
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty()
            || part.len() > 3
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        bytes[index] = part.parse::<u8>().ok()?;
    }
    Some(bytes)
}

/// Writes four bytes as a dotted quad.
fn serialize_ipv4(bytes: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", bytes[0], bytes[1], bytes[2], bytes[3])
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

/// Parses a bracketed IPv6 address and returns its normalized form.
fn parse_ipv6(host: &str) -> Result<String, super::UrlError> {
    let Some(inner) = host.strip_prefix('[') else {
        return Err(super::UrlError::InvalidHost);
    };
    let Some(mut rest) = inner.strip_suffix(']') else {
        return Err(super::UrlError::InvalidHost);
    };
    let mut groups = [0u16; 8];
    let mut count = 0;
    let mut compress = None;
    if let Some(after) = rest.strip_prefix("::") {
        compress = Some(0);
        rest = after;
    } else if rest.starts_with(':') {
        return Err(super::UrlError::InvalidHost);
    }
    while !rest.is_empty() {
        if count == 8 {
            return Err(super::UrlError::InvalidHost);
        }
        let end = rest.find(':').unwrap_or(rest.len());
        let piece = &rest[..end];
        if piece.contains('.') {
            if end != rest.len() || count > 6 || piece.ends_with('.') {
                return Err(super::UrlError::InvalidHost);
            }
            let bytes = parse_ipv4_decimal(piece).ok_or(super::UrlError::InvalidHost)?;
            groups[count] = u16::from(bytes[0]) << 8 | u16::from(bytes[1]);
            groups[count + 1] = u16::from(bytes[2]) << 8 | u16::from(bytes[3]);
            count += 2;
            rest = "";
            continue;
        }
        if piece.is_empty() || piece.len() > 4 {
            return Err(super::UrlError::InvalidHost);
        }
        groups[count] = u16::from_str_radix(piece, 16).map_err(|_| super::UrlError::InvalidHost)?;
        count += 1;
        rest = &rest[end..];
        if let Some(after) = rest.strip_prefix("::") {
            if compress.is_some() {
                return Err(super::UrlError::InvalidHost);
            }
            compress = Some(count);
            rest = after;
        } else if let Some(after) = rest.strip_prefix(':') {
            if after.is_empty() {
                return Err(super::UrlError::InvalidHost);
            }
            rest = after;
        } else {
            rest = "";
        }
    }
    let full = match compress {
        Some(at) => {
            let missing = 8usize
                .checked_sub(count)
                .ok_or(super::UrlError::InvalidHost)?;
            if missing == 0 {
                return Err(super::UrlError::InvalidHost);
            }
            let mut full = [0u16; 8];
            full[..at].copy_from_slice(&groups[..at]);
            full[at + missing..].copy_from_slice(&groups[at..count]);
            full
        }
        None => {
            if count != 8 {
                return Err(super::UrlError::InvalidHost);
            }
            groups
        }
    };
    Ok(serialize_ipv6(&full))
}

/// Writes eight groups in the compressed lowercase form.
fn serialize_ipv6(groups: &[u16; 8]) -> String {
    let mut best_start = 0;
    let mut best_len = 0;
    let mut index = 0;
    while index < 8 {
        if groups[index] == 0 {
            let start = index;
            while index < 8 && groups[index] == 0 {
                index += 1;
            }
            if index - start > best_len {
                best_start = start;
                best_len = index - start;
            }
        } else {
            index += 1;
        }
    }
    if best_len < 2 {
        best_len = 0;
    }
    let mut text = String::from("[");
    let mut index = 0;
    while index < 8 {
        if best_len > 0 && index == best_start {
            text.push_str("::");
            index += best_len;
            continue;
        }
        if index > 0 && !text.ends_with(':') {
            text.push(':');
        }
        // Writing to a `String` cannot fail.
        let _ = std::fmt::Write::write_fmt(&mut text, format_args!("{:x}", groups[index]));
        index += 1;
    }
    text.push(']');
    text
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
    fn parses_every_ipv4_form() {
        let host = |value| parse_authority(value, true).unwrap().host.into_owned();
        assert_eq!(host("0x7F000001"), "127.0.0.1");
        assert_eq!(host("0300.168.0xF0"), "192.168.0.240");
        assert_eq!(host("127.1"), "127.0.0.1");
        assert_eq!(host("192.168.257"), "192.168.1.1");
        assert!(parse_authority("1.2.3.4.5", true).is_err());
        assert!(parse_authority("example.123", true).is_err());
        assert!(parse_authority("1.2.3.08", true).is_err());
    }

    #[test]
    fn normalizes_ipv6_hosts() {
        let host = |value| parse_authority(value, true).unwrap().host.into_owned();
        assert_eq!(host("[::0:01]"), "[::1]");
        assert_eq!(
            host("[2001:0db8:0000:0000:0000:ff00:0042:8329]"),
            "[2001:db8::ff00:42:8329]"
        );
        assert_eq!(host("[::ffff:192.168.0.1]"), "[::ffff:c0a8:1]");
        assert_eq!(host("[0:0:0:0:0:0:0:0]"), "[::]");
        assert!(parse_authority("[1:2:3:4:5:6:7:8:9]", true).is_err());
        assert!(parse_authority("[::1.2.3.]", true).is_err());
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
