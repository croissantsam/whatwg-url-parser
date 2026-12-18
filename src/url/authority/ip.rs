//! IPv4 and IPv6 address parsing and serialization.

use super::super::UrlError;

/// Parses an IPv4 address, including the octal, hex and short forms.
pub(super) fn parse_ipv4(host: &str) -> Option<[u8; 4]> {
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
pub(super) fn serialize_ipv4(bytes: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", bytes[0], bytes[1], bytes[2], bytes[3])
}

/// Parses a bracketed IPv6 address and returns its normalized form.
pub(super) fn parse_ipv6(host: &str) -> Result<String, UrlError> {
    let Some(inner) = host.strip_prefix('[') else {
        return Err(UrlError::InvalidHost);
    };
    let Some(mut rest) = inner.strip_suffix(']') else {
        return Err(UrlError::InvalidHost);
    };
    let mut groups = [0u16; 8];
    let mut count = 0;
    let mut compress = None;
    if let Some(after) = rest.strip_prefix("::") {
        compress = Some(0);
        rest = after;
    } else if rest.starts_with(':') {
        return Err(UrlError::InvalidHost);
    }
    while !rest.is_empty() {
        if count == 8 {
            return Err(UrlError::InvalidHost);
        }
        let end = rest.find(':').unwrap_or(rest.len());
        let piece = &rest[..end];
        if piece.contains('.') {
            if end != rest.len() || count > 6 || piece.ends_with('.') {
                return Err(UrlError::InvalidHost);
            }
            let bytes = parse_ipv4_decimal(piece).ok_or(UrlError::InvalidHost)?;
            groups[count] = u16::from(bytes[0]) << 8 | u16::from(bytes[1]);
            groups[count + 1] = u16::from(bytes[2]) << 8 | u16::from(bytes[3]);
            count += 2;
            rest = "";
            continue;
        }
        if piece.is_empty() || piece.len() > 4 {
            return Err(UrlError::InvalidHost);
        }
        groups[count] = u16::from_str_radix(piece, 16).map_err(|_| UrlError::InvalidHost)?;
        count += 1;
        rest = &rest[end..];
        if let Some(after) = rest.strip_prefix("::") {
            if compress.is_some() {
                return Err(UrlError::InvalidHost);
            }
            compress = Some(count);
            rest = after;
        } else if let Some(after) = rest.strip_prefix(':') {
            if after.is_empty() {
                return Err(UrlError::InvalidHost);
            }
            rest = after;
        } else {
            rest = "";
        }
    }
    let full = match compress {
        Some(at) => {
            let missing = 8usize.checked_sub(count).ok_or(UrlError::InvalidHost)?;
            if missing == 0 {
                return Err(UrlError::InvalidHost);
            }
            let mut full = [0u16; 8];
            full[..at].copy_from_slice(&groups[..at]);
            full[at + missing..].copy_from_slice(&groups[at..count]);
            full
        }
        None => {
            if count != 8 {
                return Err(UrlError::InvalidHost);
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
