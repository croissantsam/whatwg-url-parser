//! Minimal JSON reader for the copied WPT url data.
//!
//! The crate has no dependencies, so the test reader is part of the tests. It
//! reads strings, arrays, objects, booleans and null; a number is kept as its
//! source text, because no url case reads one.

/// One JSON value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, kept as its source text.
    Number(String),
    /// A string with its escapes decoded.
    String(String),
    /// An array, in order.
    Array(Vec<Json>),
    /// An object, in order, with one entry per key.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Returns the value of `key` when this is an object.
    pub fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Object(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// Returns the text when this is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// Returns the value when this is a boolean.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Returns the items when this is an array, or an empty slice.
    pub fn as_array(&self) -> &[Self] {
        match self {
            Self::Array(items) => items,
            _ => &[],
        }
    }
}

/// Parses one JSON document.
///
/// # Errors
///
/// Returns a short message when the text is not one well-formed JSON value.
pub fn parse(text: &str) -> Result<Json, String> {
    let mut reader = Reader {
        bytes: text.as_bytes(),
        offset: 0,
    };
    reader.skip_whitespace();
    let value = reader.value()?;
    reader.skip_whitespace();
    if reader.offset != reader.bytes.len() {
        return Err(reader.error("unexpected text after the value"));
    }
    Ok(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl Reader<'_> {
    fn error(&self, message: &str) -> String {
        format!("JSON error at byte {}: {message}", self.offset)
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.bytes.get(self.offset) {
            if matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
                self.offset += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.skip_whitespace();
        match self.bytes.get(self.offset) {
            Some(b'n') => self.literal(b"null", Json::Null),
            Some(b't') => self.literal(b"true", Json::Bool(true)),
            Some(b'f') => self.literal(b"false", Json::Bool(false)),
            Some(b'"') => self.string().map(Json::String),
            Some(b'[') => self.array(),
            Some(b'{') => self.object(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error("expected a value")),
            None => Err(self.error("unexpected end of input")),
        }
    }

    fn literal(&mut self, text: &[u8], value: Json) -> Result<Json, String> {
        if self.bytes[self.offset..].starts_with(text) {
            self.offset += text.len();
            Ok(value)
        } else {
            Err(self.error("expected a literal"))
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.offset += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.offset) == Some(&b']') {
            self.offset += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_whitespace();
            match self.bytes.get(self.offset) {
                Some(b',') => self.offset += 1,
                Some(b']') => {
                    self.offset += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.offset += 1;
        let mut entries = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.offset) == Some(&b'}') {
            self.offset += 1;
            return Ok(Json::Object(entries));
        }
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            self.skip_whitespace();
            if self.bytes.get(self.offset) != Some(&b':') {
                return Err(self.error("expected ':'"));
            }
            self.offset += 1;
            let value = self.value()?;
            entries.push((key, value));
            self.skip_whitespace();
            match self.bytes.get(self.offset) {
                Some(b',') => self.offset += 1,
                Some(b'}') => {
                    self.offset += 1;
                    return Ok(Json::Object(entries));
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.offset;
        while let Some(byte) = self.bytes.get(self.offset) {
            if matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                self.offset += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.offset])
            .map_err(|_| self.error("invalid number"))?;
        Ok(Json::Number(text.to_owned()))
    }

    fn string(&mut self) -> Result<String, String> {
        if self.bytes.get(self.offset) != Some(&b'"') {
            return Err(self.error("expected a string"));
        }
        self.offset += 1;
        let mut output = String::new();
        loop {
            let byte = *self
                .bytes
                .get(self.offset)
                .ok_or_else(|| self.error("unterminated string"))?;
            self.offset += 1;
            match byte {
                b'"' => return Ok(output),
                b'\\' => self.escape(&mut output)?,
                0x00..=0x1F => return Err(self.error("control character in a string")),
                _ => self.push_utf8(byte, &mut output)?,
            }
        }
    }

    /// Copies one UTF-8 character that starts with `first` into `output`.
    fn push_utf8(&mut self, first: u8, output: &mut String) -> Result<(), String> {
        let width = match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return Err(self.error("invalid UTF-8 in a string")),
        };
        let start = self.offset - 1;
        self.offset = start + width;
        if self.offset > self.bytes.len() {
            return Err(self.error("truncated UTF-8 in a string"));
        }
        let text = std::str::from_utf8(&self.bytes[start..self.offset])
            .map_err(|_| self.error("invalid UTF-8 in a string"))?;
        output.push_str(text);
        Ok(())
    }

    fn escape(&mut self, output: &mut String) -> Result<(), String> {
        let byte = *self
            .bytes
            .get(self.offset)
            .ok_or_else(|| self.error("unterminated escape"))?;
        self.offset += 1;
        match byte {
            b'"' => output.push('"'),
            b'\\' => output.push('\\'),
            b'/' => output.push('/'),
            b'b' => output.push('\u{0008}'),
            b'f' => output.push('\u{000C}'),
            b'n' => output.push('\n'),
            b'r' => output.push('\r'),
            b't' => output.push('\t'),
            b'u' => {
                let first = self.hex4()?;
                let code = match first {
                    0xD800..=0xDBFF => {
                        if self.bytes.get(self.offset) != Some(&b'\\')
                            || self.bytes.get(self.offset + 1) != Some(&b'u')
                        {
                            // A lone high surrogate cannot be stored in a String.
                            0xFFFD
                        } else {
                            self.offset += 2;
                            let second = self.hex4()?;
                            if (0xDC00..=0xDFFF).contains(&second) {
                                0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                            } else {
                                0xFFFD
                            }
                        }
                    }
                    0xDC00..=0xDFFF => 0xFFFD,
                    code => code,
                };
                match char::from_u32(code) {
                    Some(character) => output.push(character),
                    None => output.push('\u{FFFD}'),
                }
            }
            _ => return Err(self.error("unknown escape")),
        }
        Ok(())
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let end = self.offset + 4;
        if end > self.bytes.len() {
            return Err(self.error("truncated \\u escape"));
        }
        let text = std::str::from_utf8(&self.bytes[self.offset..end])
            .map_err(|_| self.error("invalid \\u escape"))?;
        let value = u32::from_str_radix(text, 16).map_err(|_| self.error("invalid \\u escape"))?;
        self.offset = end;
        Ok(value)
    }
}
