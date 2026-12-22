//! Strict JSON text parser behind `from_str`.
use super::*;

pub(crate) fn parse_json<T: for<'a> Deserialize<'a>>(s: &str, reject_duplicates: bool) -> Result<T> {
    if s.len() > 32 * 1024 * 1024 {
        return Err(error("Document exceeds 32 MiB"));
    }
    let mut p = Parser {
        b: s.as_bytes(),
        i: 0,
        n: 0,
        reject_duplicates,
    };
    let v = p.value(0)?;
    p.ws();
    if p.i != p.b.len() {
        return Err(error("Trailing input"));
    }
    T::from_value(v)
}

struct Parser<'a> {
    reject_duplicates: bool,
    b: &'a [u8],
    i: usize,
    n: usize,
}
impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1
        }
    }
    fn byte(&mut self) -> Result<u8> {
        let b = *self.b.get(self.i).ok_or_else(|| error("Unexpected end"))?;
        self.i += 1;
        Ok(b)
    }
    fn string(&mut self) -> Result<String> {
        if self.byte()? != b'"' {
            return Err(error("Expected string"));
        }
        let mut out = String::new();
        let mut start = self.i;
        loop {
            let b = self.byte()?;
            if b == b'"' || b == b'\\' {
                out.push_str(
                    std::str::from_utf8(&self.b[start..self.i - 1])
                        .map_err(|_| error("Invalid UTF-8"))?,
                );
                if b == b'"' {
                    return Ok(out);
                }
                let c = match self.byte()? {
                    b'"' => '"',
                    b'\\' => '\\',
                    b'/' => '/',
                    b'b' => '\u{8}',
                    b'f' => '\u{c}',
                    b'n' => '\n',
                    b'r' => '\r',
                    b't' => '\t',
                    b'u' => {
                        let mut n = self.hex()?;
                        if (0xd800..=0xdbff).contains(&n) {
                            if self.byte()? != b'\\' || self.byte()? != b'u' {
                                return Err(error("Expected low surrogate"));
                            }
                            let low = self.hex()?;
                            if !(0xdc00..=0xdfff).contains(&low) {
                                return Err(error("Invalid surrogate"));
                            }
                            n = 0x10000 + ((n - 0xd800) << 10) + (low - 0xdc00)
                        }
                        char::from_u32(n).ok_or_else(|| error("Invalid Unicode"))?
                    }
                    _ => return Err(error("Invalid escape")),
                };
                out.push(c);
                start = self.i
            } else if b < 32 {
                return Err(error("Control character in string"));
            }
        }
    }
    fn hex(&mut self) -> Result<u32> {
        let mut n = 0;
        for _ in 0..4 {
            n = n * 16
                + (self.byte()? as char)
                    .to_digit(16)
                    .ok_or_else(|| error("Invalid Unicode escape"))?
        }
        Ok(n)
    }
    fn value(&mut self, d: usize) -> Result<Value> {
        self.n += 1;
        if d > 128 || self.n > 4_000_000 {
            return Err(error("Document nesting or size limit exceeded"));
        }
        self.ws();
        match self.b.get(self.i).copied() {
            Some(b'"') => self.string().map(Value::String),
            Some(b'n') => {
                self.literal(b"null")?;
                Ok(Value::Null)
            }
            Some(b't') => {
                self.literal(b"true")?;
                Ok(Value::Bool(true))
            }
            Some(b'f') => {
                self.literal(b"false")?;
                Ok(Value::Bool(false))
            }
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Value::Array(v));
                }
                loop {
                    v.push(self.value(d + 1)?);
                    self.ws();
                    match self.byte()? {
                        b']' => break,
                        b',' => {}
                        _ => return Err(error("Expected comma or ]")),
                    }
                }
                Ok(Value::Array(v))
            }
            Some(b'{') => {
                self.i += 1;
                let mut v = Map::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Value::Object(v));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.ws();
                    if self.byte()? != b':' {
                        return Err(error("Expected colon"));
                    }
                    if v.insert(k, self.value(d + 1)?).is_some() && self.reject_duplicates {
                        return Err(error("Duplicate JSON key"));
                    }
                    self.ws();
                    match self.byte()? {
                        b'}' => break,
                        b',' => {}
                        _ => return Err(error("Expected comma or }")),
                    }
                }
                Ok(Value::Object(v))
            }
            Some(b'-' | b'0'..=b'9') => {
                let start = self.i;
                if self.b[self.i] == b'-' {
                    self.i += 1
                }
                match self.byte()? {
                    b'0' => {}
                    b'1'..=b'9' => {
                        while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                            self.i += 1
                        }
                    }
                    _ => return Err(error("Invalid number")),
                }
                let mut float = false;
                if self.b.get(self.i) == Some(&b'.') {
                    float = true;
                    self.i += 1;
                    let a = self.i;
                    while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                        self.i += 1
                    }
                    if a == self.i {
                        return Err(error("Invalid fraction"));
                    }
                }
                if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
                    float = true;
                    self.i += 1;
                    if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                        self.i += 1
                    }
                    let a = self.i;
                    while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                        self.i += 1
                    }
                    if a == self.i {
                        return Err(error("Invalid exponent"));
                    }
                }
                let s = std::str::from_utf8(&self.b[start..self.i]).unwrap();
                if !float {
                    if let Ok(n) = s.parse::<u64>() {
                        return Ok(Value::Number(Number::Unsigned(n)));
                    }
                    if let Ok(n) = s.parse::<i64>() {
                        return Ok(Value::Number(Number::Signed(n)));
                    }
                }
                let n = s.parse::<f64>().map_err(|_| error("Invalid number"))?;
                Number::from_f64(n)
                    .map(Value::Number)
                    .ok_or_else(|| error("Nonfinite number"))
            }
            _ => Err(error("Unexpected token")),
        }
    }
    fn literal(&mut self, s: &[u8]) -> Result<()> {
        if self.b.get(self.i..self.i + s.len()) != Some(s) {
            return Err(error("Invalid literal"));
        }
        self.i += s.len();
        Ok(())
    }
}
