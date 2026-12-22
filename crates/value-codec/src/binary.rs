//! Compact binary form of a `Value` tree.
use super::*;

/// Versioned little-endian value wire format; JSON is only for authored files.
/// Packs an all-Float (finite) or all-Unsigned-u32 array as raw little-endian
/// numbers; returns false when the array keeps the general element encoding.
fn compact_numbers(a: &[Value], o: &mut Vec<u8>) -> bool {
    if a.len() < 8 {
        return false;
    }
    if a
        .iter()
        .all(|v| matches!(v, Value::Number(Number::Unsigned(n)) if *n <= u32::MAX as u64))
    {
        o.push(10);
        o.extend((a.len() as u32).to_le_bytes());
        for v in a {
            if let Value::Number(Number::Unsigned(n)) = v {
                o.extend((*n as u32).to_le_bytes())
            }
        }
        return true;
    }
    if a
        .iter()
        .all(|v| matches!(v, Value::Number(Number::Float(f)) if f.is_finite()))
    {
        o.push(9);
        o.extend((a.len() as u32).to_le_bytes());
        for v in a {
            if let Value::Number(Number::Float(f)) = v {
                o.extend(f.to_le_bytes())
            }
        }
        return true;
    }
    false
}

pub fn encode_binary(value: &Value) -> Result<Vec<u8>> {
    let mut out = b"MGV1".to_vec();
    fn put(v: &Value, o: &mut Vec<u8>, d: usize) -> Result<()> {
        if d > 128 {
            return Err(error("Binary nesting limit"));
        }
        match v {
            Value::Null => o.push(0),
            Value::Bool(false) => o.push(1),
            Value::Bool(true) => o.push(2),
            Value::Number(n) => match n {
                Number::Float(v) => {
                    o.push(3);
                    o.extend(v.to_le_bytes())
                }
                Number::Unsigned(v) => {
                    o.push(7);
                    o.extend(v.to_le_bytes())
                }
                Number::Signed(v) => {
                    o.push(8);
                    o.extend(v.to_le_bytes())
                }
            },
            Value::String(s) => {
                o.push(4);
                o.extend((s.len() as u32).to_le_bytes());
                o.extend(s.as_bytes())
            }
            Value::Array(a) => {
                // Compact numeric arrays: geometry payloads carry hundreds of
                // thousands of finite floats and u32-size ids, where one tag
                // and one length per element dominate both the encode and the
                // host decode. Tags 9/10 keep the exact Value shape (Float
                // stays Float, Unsigned stays Unsigned), only the transport
                // gets denser.
                if !compact_numbers(a, o) {
                    o.push(5);
                    o.extend((a.len() as u32).to_le_bytes());
                    for v in a {
                        put(v, o, d + 1)?
                    }
                }
            }
            Value::Object(a) => {
                o.push(6);
                o.extend((a.len() as u32).to_le_bytes());
                for (k, v) in a {
                    put(&Value::String(k.clone()), o, d + 1)?;
                    put(v, o, d + 1)?
                }
            }
        }
        if o.len() > 32 * 1024 * 1024 {
            return Err(error("Binary size limit"));
        }
        Ok(())
    }
    put(value, &mut out, 0)?;
    Ok(out)
}
pub fn decode_binary(bytes: &[u8]) -> Result<Value> {
    if bytes.len() > 32 * 1024 * 1024 || bytes.get(..4) != Some(b"MGV1") {
        return Err(error("Invalid binary header or size"));
    }
    struct Reader<'a> {
        b: &'a [u8],
        i: usize,
        n: usize,
    }
    impl Reader<'_> {
        fn read(&mut self, n: usize) -> Result<&[u8]> {
            let end = self
                .i
                .checked_add(n)
                .ok_or_else(|| error("Binary length overflow"))?;
            let b = self
                .b
                .get(self.i..end)
                .ok_or_else(|| error("Truncated binary value"))?;
            self.i = end;
            Ok(b)
        }
        fn count(&mut self) -> Result<usize> {
            Ok(u32::from_le_bytes(self.read(4)?.try_into().unwrap()) as usize)
        }
        fn value(&mut self, d: usize) -> Result<Value> {
            self.n += 1;
            if d > 128 || self.n > 4_000_000 {
                return Err(error("Binary nesting or item limit"));
            }
            let tag = self.read(1)?[0];
            Ok(match tag {
                0 => Value::Null,
                1 => Value::Bool(false),
                2 => Value::Bool(true),
                3 => {
                    let n = f64::from_le_bytes(self.read(8)?.try_into().unwrap());
                    Value::Number(
                        Number::from_f64(n).ok_or_else(|| error("Nonfinite binary number"))?,
                    )
                }
                7 => Value::Number(Number::Unsigned(u64::from_le_bytes(
                    self.read(8)?.try_into().unwrap(),
                ))),
                8 => Value::Number(Number::Signed(i64::from_le_bytes(
                    self.read(8)?.try_into().unwrap(),
                ))),
                4 => {
                    let n = self.count()?;
                    Value::String(
                        std::str::from_utf8(self.read(n)?)
                            .map_err(|_| error("Invalid binary UTF-8"))?
                            .into(),
                    )
                }
                9 => {
                    let n = self.count()?;
                    let mut a = Vec::with_capacity(n.min(4096));
                    for _ in 0..n {
                        let f = f64::from_le_bytes(self.read(8)?.try_into().unwrap());
                        a.push(Value::Number(
                            Number::from_f64(f).ok_or_else(|| error("Nonfinite binary number"))?,
                        ))
                    }
                    Value::Array(a)
                }
                10 => {
                    let n = self.count()?;
                    let mut a = Vec::with_capacity(n.min(4096));
                    for _ in 0..n {
                        let v = u32::from_le_bytes(self.read(4)?.try_into().unwrap());
                        a.push(Value::Number(Number::Unsigned(u64::from(v))))
                    }
                    Value::Array(a)
                }
                5 | 6 => {
                    let n = self.count()?;
                    if n > self.b.len() - self.i || n > 4_000_000 - self.n {
                        return Err(error("Binary item limit"));
                    }
                    if tag == 5 {
                        // `n` is bounded by remaining bytes, but one-byte items would
                        // still reserve ~n * size_of::<Value>() up front; grow instead.
                        let mut a = Vec::with_capacity(n.min(4096));
                        for _ in 0..n {
                            a.push(self.value(d + 1)?)
                        }
                        Value::Array(a)
                    } else {
                        let mut a = Map::new();
                        for _ in 0..n {
                            let k = if let Value::String(k) = self.value(d + 1)? {
                                k
                            } else {
                                return Err(error("Binary object key must be string"));
                            };
                            if a.insert(k, self.value(d + 1)?).is_some() {
                                return Err(error("Duplicate binary key"));
                            }
                        }
                        Value::Object(a)
                    }
                }
                _ => return Err(error("Invalid binary tag")),
            })
        }
    }
    let mut r = Reader {
        b: bytes,
        i: 4,
        n: 0,
    };
    let value = r.value(0)?;
    if r.i != bytes.len() {
        return Err(error("Trailing binary data"));
    }
    Ok(value)
}
