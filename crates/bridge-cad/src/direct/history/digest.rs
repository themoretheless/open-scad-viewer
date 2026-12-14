//! The digest detects a stale source, changed parameters, missing events
//! and kernel drift. Anyone editing the file can recompute it. Always
//! reconstruct the geometry and check it before returning a body.
use super::*;
use sha2::{Digest, Sha256};

fn count(h: &mut Sha256, n: usize) {
    h.update((n as u64).to_le_bytes())
}
fn text(h: &mut Sha256, s: &str) {
    count(h, s.len());
    h.update(s.as_bytes())
}

fn feed(h: &mut Sha256, v: &Value, depth: u8) -> Result<()> {
    if depth > 64 {
        return Err(input("The direct journal is too deeply nested"));
    }
    match v {
        Value::Null => h.update([0]),
        Value::Bool(b) => h.update([1, u8::from(*b)]),
        Value::Number(n) => {
            // JSON, OpenCLI and WASM can use different encodings for the
            // same finite number. In particular JSON.stringify(-0) is 0.
            let x = n
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| input("Invalid journal number"))?;
            h.update([2]);
            h.update(if x == 0. { 0u64 } else { x.to_bits() }.to_le_bytes());
        }
        Value::String(s) => {
            h.update([3]);
            text(h, s)
        }
        Value::Array(list) => {
            h.update([4]);
            count(h, list.len());
            for item in list {
                feed(h, item, depth + 1)?
            }
        }
        Value::Object(obj) => {
            h.update([5]);
            count(h, obj.len());
            for (key, item) in obj {
                text(h, key);
                feed(h, item, depth + 1)?
            }
        }
    }
    Ok(())
}

pub(super) fn hash(parent: &str, operation: &Value, result: &str) -> Result<String> {
    let mut h = Sha256::new();
    text(&mut h, FORMAT);
    text(&mut h, parent);
    feed(&mut h, operation, 0)?;
    text(&mut h, result);
    let mut result = String::with_capacity(64);
    for byte in h.finalize() {
        result.push_str(&format!("{byte:02x}"));
    }
    Ok(result)
}
pub(super) fn body(m: &Model) -> Result<String> {
    hash("body", &encode(m)?, "")
}
