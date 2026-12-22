//! A Part 21 record ends at a semicolon outside quoted strings and block
//! comments. Preserve byte offsets for graph replay and PMI insertion. Only
//! FILE_SCHEMA needs to be tokenized before handing DATA to the entity reader.
use super::{Result, refuse};
use crate::step_part21::{Parser, Value, lex};
use std::ops::Range;

struct Record<'a> {
    word: &'a str,
    content: Range<usize>,
    standalone: bool,
}
struct Records<'a> {
    text: &'a str,
    pos: usize,
}
impl<'a> Records<'a> {
    fn next(&mut self) -> Result<Option<Record<'a>>> {
        let b = self.text.as_bytes();
        let mut head = None;
        let mut standalone = true;
        while self.pos < b.len() {
            let i = self.pos;
            self.pos += 1;
            match b[i] {
                x if x.is_ascii_whitespace() => continue,
                b'/' if b.get(self.pos) == Some(&b'*') => {
                    self.pos += 1;
                    let tail = self.text[self.pos..]
                        .find("*/")
                        .ok_or_else(|| refuse("Unterminated Part 21 comment"))?;
                    self.pos += tail + 2;
                }
                b';' => {
                    let (from, to) = head.ok_or_else(|| refuse("Empty Part 21 record"))?;
                    return Ok(Some(Record {
                        word: &self.text[from..to],
                        content: from..i,
                        standalone,
                    }));
                }
                b'\'' => {
                    if head.is_none() {
                        return Err(refuse("Expected a Part 21 record name"));
                    }
                    standalone = false;
                    // Adjacent quote pairs delimit consecutive fragments
                    // and therefore also mask a doubled apostrophe.
                    let n = self.text[self.pos..]
                        .find('\'')
                        .ok_or_else(|| refuse("Unterminated Part 21 string"))?;
                    self.pos += n + 1;
                }
                _ if head.is_none() => {
                    if !b[i].is_ascii() {
                        return Err(refuse("Invalid Part 21 record name"));
                    }
                    while self.pos < b.len()
                        && (b[self.pos].is_ascii_alphanumeric()
                            || matches!(b[self.pos], b'-' | b'_'))
                    {
                        self.pos += 1;
                    }
                    head = Some((i, self.pos));
                }
                _ => standalone = false,
            }
        }
        if head.is_some() {
            return Err(refuse("Unterminated Part 21 record"));
        }
        Ok(None)
    }
    fn require(&mut self, key: &str) -> Result<()> {
        if !self
            .next()?
            .is_some_and(|r| r.standalone && r.word.eq_ignore_ascii_case(key))
        {
            return Err(refuse(format!(
                "Part 21 requires exactly one {key}; marker in order"
            )));
        }
        Ok(())
    }
}

fn sections(text: &str) -> Result<(&str, Range<usize>)> {
    let mut scan = Records {
        text,
        pos: if text.starts_with('\u{feff}') { 3 } else { 0 },
    };
    scan.require("ISO-10303-21")?;
    scan.require("HEADER")?;
    let mut schema = None;
    let mut description = false;
    let mut name = false;
    loop {
        let r = scan
            .next()?
            .ok_or_else(|| refuse("Unterminated HEADER section"))?;
        if r.standalone {
            if r.word.eq_ignore_ascii_case("ENDSEC") {
                break;
            }
            return Err(refuse("Unexpected marker in STEP HEADER"));
        }
        if r.word.eq_ignore_ascii_case("FILE_SCHEMA") {
            if schema.replace(&text[r.content]).is_some() {
                return Err(refuse("More than one STEP FILE_SCHEMA declaration"));
            }
        } else if r.word.eq_ignore_ascii_case("FILE_DESCRIPTION") {
            description = true;
        } else if r.word.eq_ignore_ascii_case("FILE_NAME") {
            name = true;
        }
    }
    let Some(schema) = schema.filter(|_| description && name) else {
        return Err(refuse(
            "HEADER requires FILE_DESCRIPTION, FILE_NAME, and FILE_SCHEMA",
        ));
    };
    scan.require("DATA")?;
    let from = scan.pos;
    let end = loop {
        let r = scan
            .next()?
            .ok_or_else(|| refuse("Unterminated DATA section"))?;
        if r.standalone {
            if r.word.eq_ignore_ascii_case("ENDSEC") {
                break r.content.start;
            }
            return Err(refuse("Part 21 requires exactly one DATA; marker"));
        }
    };
    scan.require("END-ISO-10303-21")?;
    if scan.next()?.is_some() {
        return Err(refuse("Unexpected record after STEP exchange terminator"));
    }
    Ok((schema, from..end))
}

pub(super) fn data_range(text: &str) -> Result<Range<usize>> {
    Ok(sections(text)?.1)
}
pub(super) fn data_payload(text: &str) -> Result<&str> {
    Ok(&text[data_range(text)?])
}

fn protocol(schema: &str) -> Result<&'static str> {
    let mut parser = Parser {
        tokens: lex(schema)?,
        at: 0,
    };
    let Value::Call(name, args) = parser.value(0)? else {
        return Err(refuse("Invalid STEP schema declaration"));
    };
    let [Value::List(items)] = args.as_slice() else {
        return Err(refuse("Expected a STEP schema list"));
    };
    if parser.at != parser.tokens.len()
        || name != "FILE_SCHEMA"
        || items.is_empty()
        || items.len() > 16
    {
        return Err(refuse("Invalid STEP schema declaration"));
    }
    let mut protocols = std::collections::BTreeSet::new();
    for entry in items {
        let Value::String(s) = entry else {
            return Err(refuse("Expected a STEP schema name"));
        };
        if s.len() > 512 {
            return Err(refuse("STEP schema name exceeds limit"));
        }
        let s = s.to_ascii_uppercase();
        let name = s.split('{').next().unwrap_or_default().trim();
        // The AP203 long-form MIM_LF identifier carries 403 in its object
        // identifier, not 203: NIST's AP203 corpus declares
        // `AP203_..._MIM_LF { 1 0 10303 403 2 1 2 }`.  The short schema name
        // still carries 203, so both are accepted for the long form only.
        let (key, number, alternate) = match name {
            "CONFIG_CONTROL_DESIGN" | "CONFIG_CONTROL_DESIGN_MIM_LF" => ("AP203", "203", None),
            "AP203_CONFIGURATION_CONTROLLED_3D_DESIGN_OF_MECHANICAL_PARTS_AND_ASSEMBLIES_MIM_LF" => {
                ("AP203", "403", Some("203"))
            }
            "AUTOMOTIVE_DESIGN" | "AUTOMOTIVE_DESIGN_CC2" => ("AP214", "214", None),
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING"
            | "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF" => ("AP242", "442", Some("242")),
            _ => return Err(refuse("Unknown STEP retained geometry protocol")),
        };
        if let Some((_, suffix)) = s.split_once('{') {
            let parts = suffix
                .trim_end()
                .strip_suffix('}')
                .ok_or_else(|| refuse("Invalid STEP schema identifier"))?
                .split_whitespace()
                .collect::<Vec<_>>();
            if parts.len() < 4
                || parts
                    .iter()
                    .any(|v| !v.bytes().all(|b| b.is_ascii_digit()) || v.parse::<u64>().is_err())
                || parts[2] != "10303"
                || (parts[3] != number && Some(parts[3]) != alternate)
            {
                return Err(refuse(
                    "STEP schema and application protocol number disagree",
                ));
            }
        }
        protocols.insert(key);
    }
    if protocols.contains("AP242") {
        return Ok("AP242");
    }
    if protocols.len() == 1
        && let Some(&p) = protocols.first()
    {
        return Ok(p);
    }
    Err(refuse(
        "Expected one STEP geometry schema or a declared AP242 model",
    ))
}

/// Versioned AP242 document APIs must never silently opt in to a different
/// application protocol. The geometry-only API returns the detected protocol.
pub(super) fn retained_payload(text: &str, strict: bool) -> Result<(&'static str, &str)> {
    let (schema, range) = sections(text)?;
    let key = protocol(schema);
    if strict && !matches!(key, Ok("AP242")) {
        return Err(refuse(
            "Direct retained B-rep requires declared AP242 schema",
        ));
    }
    Ok((key?, &text[range]))
}
pub(super) fn validate_exchange_structure(text: &str) -> Result<&str> {
    Ok(retained_payload(text, true)?.1)
}
