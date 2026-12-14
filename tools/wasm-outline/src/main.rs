//! Reduce an oversized, already optimized CAD module by extracting repeated
//! straight-line scalar code into typed leaves. No JS glue or runtime import.
//! The kernel contains no imported functions. Appending types and functions
//! preserves every existing index (including element tables and exports).
#![forbid(unsafe_code)]
use std::io::{self, Read, Write};
use wasmparser::Validator;

mod parse;
mod select;
mod write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn leb(mut value: usize, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 127) as u8;
        value >>= 7;
        out.push(if value == 0 { byte } else { byte | 128 });
        if value == 0 {
            return;
        }
    }
}

fn compact(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    Validator::new().validate_all(input)?;
    let mut module = parse::parse(input)?;
    if input.len() <= limit {
        return Ok(input.to_owned());
    }
    let edits = select::choose(&mut module, input.len() - limit);
    if edits.sites.is_empty() {
        return Ok(input.to_owned());
    }
    let result = write::encode(module, edits)?;
    Validator::new().validate_all(&result)?;
    if result.len() >= input.len() {
        return Ok(input.to_owned());
    }
    Ok(result)
}

fn main() -> Result<()> {
    let limit = std::env::args()
        .nth(1)
        .ok_or("Expected a size limit in bytes")?
        .parse()?;
    let mut data = Vec::new();
    io::stdin().lock().read_to_end(&mut data)?;
    let output = compact(&data, limit)?;
    io::stdout().lock().write_all(&output)?;
    Ok(())
}

#[cfg(test)]
mod tests;
