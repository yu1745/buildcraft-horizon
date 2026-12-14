//! A small JSON reader for the raw assembly recipe files; host independent.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(entries) => entries.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn string(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let mut out = String::new();
        loop {
            let byte = *self.text.get(self.at).ok_or("unterminated string")?;
            self.at += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let escape = *self.text.get(self.at).ok_or("unterminated escape")?;
                    self.at += 1;
                    match escape {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        other => return Err(format!("unknown escape {other}")),
                    }
                }
                other if other < 0x80 => out.push(other as char),
                other => {
                    let width = match other {
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    let bytes = self.text.get(self.at - 1..self.at - 1 + width).ok_or("short UTF-8")?;
                    out.push_str(std::str::from_utf8(bytes).map_err(|_| "bad UTF-8")?);
                    self.at += width - 1;
                }
            }
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.skip();
        let first = *self.text.get(self.at).ok_or("unexpected end of JSON")?;
        match first {
            b'{' => {
                self.at += 1;
                let mut entries = Vec::new();
                loop {
                    self.skip();
                    if self.text.get(self.at) == Some(&b'}') {
                        self.at += 1;
                        return Ok(Json::Object(entries));
                    }
                    if self.text.get(self.at) != Some(&b'"') {
                        return Err("object key is not a string".into());
                    }
                    self.at += 1;
                    let name = self.string()?;
                    self.skip();
                    if self.text.get(self.at) != Some(&b':') {
                        return Err("expected ':'".into());
                    }
                    self.at += 1;
                    entries.push((name, self.value()?));
                    self.skip();
                    match self.text.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b'}') => {}
                        _ => return Err("expected ',' or '}'".into()),
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.skip();
                    if self.text.get(self.at) == Some(&b']') {
                        self.at += 1;
                        return Ok(Json::Array(items));
                    }
                    items.push(self.value()?);
                    self.skip();
                    match self.text.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b']') => {}
                        _ => return Err("expected ',' or ']'".into()),
                    }
                }
            }
            b'"' => {
                self.at += 1;
                self.string().map(Json::String)
            }
            b't' if self.text[self.at..].starts_with(b"true") => {
                self.at += 4;
                Ok(Json::Bool(true))
            }
            b'f' if self.text[self.at..].starts_with(b"false") => {
                self.at += 5;
                Ok(Json::Bool(false))
            }
            b'n' if self.text[self.at..].starts_with(b"null") => {
                self.at += 4;
                Ok(Json::Null)
            }
            _ => {
                let start = self.at;
                while self.text.get(self.at).is_some_and(|byte| byte.is_ascii_digit() || b"+-.eE".contains(byte)) {
                    self.at += 1;
                }
                let text = std::str::from_utf8(&self.text[start..self.at]).map_err(|_| "bad number")?;
                text.parse().map(Json::Number).map_err(|_| format!("bad number {text:?}"))
            }
        }
    }
}

pub fn parse(text: &str) -> Result<Json, String> {
    let mut reader = Reader { text: text.as_bytes(), at: 0 };
    let value = reader.value()?;
    reader.skip();
    (reader.at == reader.text.len()).then_some(value).ok_or_else(|| "trailing text after JSON".into())
}

