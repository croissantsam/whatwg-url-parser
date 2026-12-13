//! Authority parsing: userinfo, host and port.

use super::percent;

/// A parsed URL authority.
pub(super) struct Authority {
    pub(super) username: Option<String>,
    pub(super) password: Option<String>,
    pub(super) host: String,
    pub(super) port: Option<u16>,
}

/// Parses `userinfo@host:port`.
pub(super) fn parse_authority(authority: &str) -> Result<Authority, super::UrlError> {
    let (userinfo, host_and_port) = match authority.rsplit_once('@') {
        Some((userinfo, host)) => (Some(userinfo), host),
        None => (None, authority),
    };
    let (username, password) = match userinfo {
        Some(userinfo) => {
            let (username, password) = match userinfo.split_once(':') {
                Some((username, password)) => (username, Some(password)),
                None => (userinfo, None),
            };
            (
                Some(percent::normalize_userinfo(username)),
                password.map(percent::normalize_userinfo),
            )
        }
        None => (None, None),
    };

    if host_and_port.is_empty() {
        return Err(super::UrlError::InvalidHost);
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
        (host, port)
    } else {
        match host_and_port.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_and_port, None),
        }
    };

    validate_host(host)?;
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
        host: host.to_ascii_lowercase(),
        port,
    })
}

/// Rejects hosts that are empty, bracketed but malformed, or not ASCII.
fn validate_host(host: &str) -> Result<(), super::UrlError> {
    if host.is_empty() {
        return Err(super::UrlError::InvalidHost);
    }
    if let Some(inner) = host.strip_prefix('[') {
        let Some(inner) = inner.strip_suffix(']') else {
            return Err(super::UrlError::InvalidHost);
        };
        if inner.is_empty()
            || !inner.chars().all(|character| {
                character.is_ascii_hexdigit() || character == ':' || character == '.'
            })
        {
            return Err(super::UrlError::InvalidHost);
        }
        return Ok(());
    }
    if !host.is_ascii()
        || host.chars().any(|character| {
            character.is_control()
                || matches!(character, '/' | '?' | '#' | '\\' | '@' | '[' | ']' | ':')
        })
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
        let parsed = parse_authority("User:Pass@Example.COM:8080").unwrap();
        assert_eq!(parsed.username.as_deref(), Some("User"));
        assert_eq!(parsed.password.as_deref(), Some("Pass"));
        assert_eq!(parsed.host, "example.com");
        assert_eq!(parsed.port, Some(8080));
    }

    #[test]
    fn encodes_userinfo() {
        let parsed = parse_authority("user name:pa@ss@example.test").unwrap();
        assert_eq!(parsed.username.as_deref(), Some("user%20name"));
        assert_eq!(parsed.password.as_deref(), Some("pa%40ss"));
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
