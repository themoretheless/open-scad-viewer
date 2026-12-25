//! ISO 10303-21 (Part 21) clear-text lexer, parser, value rendering, and graph traversal
//! helpers for STEP interchange `/3` through `/10`.

use nurbs_core::{Error, Result};
use std::collections::BTreeMap;
mod walk;
pub(crate) use walk::reachable;

pub(crate) const MAX_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const MAX_INSTANCES: usize = 262_144;
pub(crate) const MAX_PARSE_DEPTH: usize = 32;
pub(crate) const MAX_GRAPH_DEPTH: usize = 64;

fn refuse(message: impl Into<String>) -> Error {
    Error::new("BREP_STEP_V3_REFUSED", message)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    String(String),
    Number(f64),
    Integer(i64),
    Ref(usize),
    Enum(String),
    Omitted,
    Derived,
    List(Vec<Value>),
    Call(String, Vec<Value>),
}

/// Writes the Part 21 rendering of `v` into `out`. Export renders every row,
/// so the writers append into the document buffer instead of building one
/// intermediate `String` per value (and one more per entity).
pub(crate) fn write_value(v: &Value, out: &mut String) {
    use std::fmt::Write as _;
    match v {
        Value::String(s) => {
            out.push('\'');
            for ch in s.chars() {
                if ch == '\'' {
                    out.push('\'');
                }
                out.push(ch);
            }
            out.push('\'');
        }
        // `{:.17E}` is `{:.17e}` with the exponent marker already upper-cased.
        Value::Number(n) => {
            let _ = write!(out, "{n:.17E}");
        }
        Value::Integer(n) => {
            let _ = write!(out, "{n}");
        }
        Value::Ref(id) => {
            out.push('#');
            let _ = write!(out, "{id}");
        }
        Value::Enum(e) => {
            out.push('.');
            out.push_str(e);
            out.push('.');
        }
        Value::Omitted => out.push('$'),
        Value::Derived => out.push('*'),
        Value::List(items) => {
            out.push('(');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(')');
        }
        Value::Call(name, args) => {
            out.push_str(name);
            out.push('(');
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(arg, out);
            }
            out.push(')');
        }
    }
}

pub(crate) fn write_entity_value(v: &Value, out: &mut String) {
    if let Value::List(parts) = v
        && parts.iter().all(|part| matches!(part, Value::Call(_, _)))
    {
        out.push('(');
        for part in parts {
            write_value(part, out);
        }
        out.push(')');
        return;
    }
    write_value(v, out);
}

#[cfg(test)]
pub(crate) fn render_entity_value(v: &Value) -> String {
    let mut out = String::new();
    write_entity_value(v, &mut out);
    out
}

#[derive(Clone, Debug)]
pub(crate) struct Entity {
    pub(crate) value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Hash(usize),
    Ident(String),
    String(String),
    Number(f64),
    Integer(i64),
    /// A numeric-looking literal that does not parse; the parser reports the
    /// same typed refusal as before only if the instance actually consumes it
    /// (header tokens such as `ISO-10303-21` are scanned but never consumed).
    BadNumber(String),
    LParen,
    RParen,
    Comma,
    Eq,
    Semi,
    Dollar,
    Star,
    Enum(String),
}

pub(crate) fn lex(text: &str) -> Result<Vec<Tok>> {
    if text.len() > MAX_BYTES {
        return Err(refuse("STEP /3 payload exceeds 16 MiB"));
    }
    let bytes = text.as_bytes();
    // STEP rows average a handful of bytes per token; sizing up front avoids
    // repeated reallocations of the (multi-megabyte) token vector.
    let mut out = Vec::with_capacity(text.len() / 6);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(refuse("Unterminated Part 21 comment"));
            }
            continue;
        }
        match bytes[i] {
            b'#' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if start == i {
                    return Err(refuse("Malformed Part 21 reference"));
                }
                out.push(Tok::Hash(
                    text[start..i]
                        .parse::<u32>()
                        .map_err(|_| refuse("Invalid instance number"))?
                        as usize,
                ));
            }
            b'\'' => {
                i += 1;
                let mut value = String::new();
                loop {
                    if i >= bytes.len() {
                        return Err(refuse("Unterminated Part 21 string"));
                    }
                    if bytes[i] == b'\'' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                            value.push('\'');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    let ch = text[i..]
                        .chars()
                        .next()
                        .ok_or_else(|| refuse("Invalid UTF-8 string"))?;
                    value.push(ch);
                    i += ch.len_utf8();
                }
                out.push(Tok::String(value));
            }
            b'.' if i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphabetic() => {
                i += 1;
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if i >= bytes.len() || bytes[i] != b'.' {
                    return Err(refuse(format!(
                        "Malformed STEP enumeration .{} at offset {start}",
                        &text[start..i]
                    )));
                }
                out.push(Tok::Enum(text[start..i].to_ascii_uppercase()));
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b'=' => {
                out.push(Tok::Eq);
                i += 1;
            }
            b';' => {
                out.push(Tok::Semi);
                i += 1;
            }
            b'$' => {
                out.push(Tok::Dollar);
                i += 1;
            }
            b'*' => {
                out.push(Tok::Star);
                i += 1;
            }
            b'+' | b'-' | b'0'..=b'9' | b'.' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(
                        bytes[i],
                        b'0'..=b'9' | b'.' | b'+' | b'-' | b'E' | b'e' | b'D' | b'd'
                    )
                {
                    i += 1;
                }
                // Parse the literal once here: the parser would otherwise
                // allocate a String per number and normalize it again.
                let slice = &text[start..i];
                let normalized = if slice.contains(['D', 'd']) {
                    std::borrow::Cow::Owned(slice.replace(['D', 'd'], "E"))
                } else {
                    std::borrow::Cow::Borrowed(slice)
                };
                let token = if !normalized.contains(['.', 'E', 'e']) {
                    normalized.parse().map(Tok::Integer).ok()
                } else {
                    normalized
                        .parse::<f64>()
                        .ok()
                        .filter(|number| number.is_finite())
                        .map(Tok::Number)
                };
                out.push(token.unwrap_or_else(|| Tok::BadNumber(slice.to_string())));
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                out.push(Tok::Ident(text[start..i].to_ascii_uppercase()));
            }
            _ => return Err(refuse(format!("Unexpected Part 21 byte at offset {i}"))),
        }
    }
    Ok(out)
}

pub(crate) struct Parser {
    pub(crate) tokens: Vec<Tok>,
    pub(crate) at: usize,
}

impl Parser {
    pub(crate) fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_PARSE_DEPTH {
            return Err(refuse("Part 21 aggregate depth exceeds 32"));
        }
        // Move the token out instead of cloning: a document carries hundreds
        // of thousands of tokens and every number/ident clone allocates.
        let token = std::mem::replace(
            self.tokens
                .get_mut(self.at)
                .ok_or_else(|| refuse("Unexpected end of Part 21 value"))?,
            Tok::Dollar,
        );
        self.at += 1;
        Ok(match token {
            Tok::String(v) => Value::String(v),
            Tok::Hash(v) => Value::Ref(v),
            Tok::Dollar => Value::Omitted,
            Tok::Star => Value::Derived,
            Tok::Enum(v) => Value::Enum(v),
            Tok::Number(n) => Value::Number(n),
            Tok::Integer(v) => Value::Integer(v),
            // Consumer-side refusal keeps the historical error split and does
            // not reject header tokens that are never parsed as values.
            Tok::BadNumber(raw) => {
                let normalized = if raw.contains(['D', 'd']) {
                    std::borrow::Cow::Owned(raw.replace(['D', 'd'], "E"))
                } else {
                    std::borrow::Cow::Borrowed(raw.as_str())
                };
                if !normalized.contains(['.', 'E', 'e']) {
                    return Err(refuse("Invalid STEP integer"));
                }
                let number: f64 = normalized
                    .parse()
                    .map_err(|_| refuse("Invalid STEP real"))?;
                if !number.is_finite() {
                    return Err(refuse("Non-finite STEP real"));
                }
                Value::Number(number)
            }
            Tok::LParen => Value::List(self.list(depth + 1)?),
            Tok::Ident(name) => {
                if self.tokens.get(self.at) != Some(&Tok::LParen) {
                    return Err(refuse("Bare STEP identifier is not admitted"));
                }
                self.at += 1;
                Value::Call(name, self.list(depth + 1)?)
            }
            _ => return Err(refuse("Unexpected token in Part 21 value")),
        })
    }

    pub(crate) fn list(&mut self, depth: usize) -> Result<Vec<Value>> {
        let mut values = Vec::new();
        if self.tokens.get(self.at) == Some(&Tok::RParen) {
            self.at += 1;
            return Ok(values);
        }
        loop {
            values.push(self.value(depth)?);
            match self.tokens.get(self.at) {
                Some(Tok::Comma) => self.at += 1,
                Some(Tok::RParen) => {
                    self.at += 1;
                    break;
                }
                // Part 21 complex entity components are adjacent calls rather
                // than comma-separated aggregate members.
                Some(Tok::Ident(_)) => {}
                other => {
                    return Err(refuse(format!(
                        "Malformed Part 21 argument list near token {}: {other:?}",
                        self.at
                    )));
                }
            }
        }
        Ok(values)
    }
}

pub(crate) fn parse(text: &str) -> Result<BTreeMap<usize, Entity>> {
    parse_instances(text, false)
}

/// Only call on a validated DATA section, without its markers or header.
pub(crate) fn parse_data(text: &str) -> Result<BTreeMap<usize, Entity>> {
    parse_instances(text, true)
}

fn parse_instances(text: &str, strict: bool) -> Result<BTreeMap<usize, Entity>> {
    let tokens = lex(text)?;
    let mut parser = Parser { tokens, at: 0 };
    let mut entities = BTreeMap::new();
    while parser.at < parser.tokens.len() {
        let Some(Tok::Hash(id)) = parser.tokens.get(parser.at) else {
            if strict {
                return Err(refuse("Expected an instance definition in DATA"));
            }
            parser.at += 1;
            continue;
        };
        let id = *id;
        if parser.tokens.get(parser.at + 1) != Some(&Tok::Eq) {
            if strict {
                return Err(refuse("Missing assignment in STEP instance"));
            }
            parser.at += 1;
            continue;
        }
        parser.at += 2;
        let value = parser.value(0)?;
        if strict
            && !matches!(&value, Value::Call(..))
            && !matches!(&value,Value::List(parts) if !parts.is_empty() && parts.iter().all(|p|matches!(p,Value::Call(..))))
        {
            return Err(refuse("Expected a STEP entity or complex instance"));
        }
        if parser.tokens.get(parser.at) != Some(&Tok::Semi) {
            return Err(refuse("STEP instance is missing semicolon"));
        }
        parser.at += 1;
        if entities.insert(id, Entity { value }).is_some() {
            return Err(refuse("Duplicate Part 21 instance number"));
        }
        if entities.len() > MAX_INSTANCES {
            return Err(refuse(format!("STEP /3 instance count exceeds {MAX_INSTANCES}")));
        }
    }
    if entities.is_empty() {
        return Err(refuse("STEP /3 contains no instances"));
    }
    Ok(entities)
}

pub(crate) fn call(entities: &BTreeMap<usize, Entity>, id: usize) -> Result<(&str, &[Value])> {
    let entity = entities
        .get(&id)
        .ok_or_else(|| refuse(format!("Missing reference #{id}")))?;
    match &entity.value {
        Value::Call(name, args) => Ok((name, args)),
        Value::List(parts) => {
            // Complex instances are parsed and bounded, but geometry complexes
            // are resolved only when an explicitly supported component exists.
            for part in parts {
                if let Value::Call(name, args) = part
                    && matches!(
                        name.as_str(),
                        "B_SPLINE_CURVE_WITH_KNOTS"
                            | "PCURVE"
                            | "SURFACE_CURVE"
                            | "B_SPLINE_SURFACE_WITH_KNOTS"
                            | "SI_UNIT"
                            | "CONVERSION_BASED_UNIT"
                            | "GLOBAL_UNIT_ASSIGNED_CONTEXT"
                            | "GEOMETRIC_REPRESENTATION_CONTEXT"
                            | "GEOMETRIC_TOLERANCE"
                            | "MEASURE_WITH_UNIT"
                            | "TESSELLATED_GEOMETRIC_SET"
                            | "REPRESENTATION"
                    )
                {
                    return Ok((name, args));
                }
            }
            Err(refuse(format!(
                "Reachable complex instance #{id} has no admitted component"
            )))
        }
        _ => Err(refuse(format!("Reference #{id} is not an entity call"))),
    }
}

pub(crate) fn components(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
) -> Result<Vec<(&str, &[Value])>> {
    let entity = entities
        .get(&id)
        .ok_or_else(|| refuse(format!("Missing reference #{id}")))?;
    match &entity.value {
        Value::Call(name, args) => Ok(vec![(name.as_str(), args.as_slice())]),
        Value::List(parts) => parts
            .iter()
            .map(|part| match part {
                Value::Call(name, args) => Ok((name.as_str(), args.as_slice())),
                _ => Err(refuse(format!(
                    "Malformed complex entity component in #{id}"
                ))),
            })
            .collect(),
        _ => Err(refuse(format!("Reference #{id} is not an entity call"))),
    }
}

pub(crate) fn component<'a>(parts: &[(&'a str, &'a [Value])], ty: &str) -> Option<&'a [Value]> {
    parts
        .iter()
        .find_map(|(name, args)| (*name == ty).then_some(*args))
}

pub(crate) fn refs(value: &Value, out: &mut Vec<usize>) {
    match value {
        Value::Ref(id) => out.push(*id),
        Value::List(v) | Value::Call(_, v) => {
            for x in v {
                refs(x, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn one_ref(v: &Value, what: &str) -> Result<usize> {
    if let Value::Ref(id) = v {
        Ok(*id)
    } else {
        Err(refuse(format!("{what} must be a reference")))
    }
}

pub(crate) fn list<'a>(v: &'a Value, what: &str) -> Result<&'a [Value]> {
    if let Value::List(items) = v {
        Ok(items)
    } else {
        Err(refuse(format!("{what} must be an aggregate")))
    }
}

pub(crate) fn number(v: &Value, what: &str) -> Result<f64> {
    match v {
        Value::Number(n) => Ok(*n),
        Value::Integer(n) => Ok(*n as f64),
        _ => Err(refuse(format!("{what} must be numeric"))),
    }
}

pub(crate) fn string_value<'a>(v: &'a Value, what: &str) -> Result<&'a str> {
    if let Value::String(value) = v {
        Ok(value)
    } else {
        Err(refuse(format!("{what} must be a string")))
    }
}

pub(crate) fn usize_value(v: &Value, what: &str) -> Result<usize> {
    match v {
        Value::Integer(n) if *n >= 0 => {
            // Reject the same integers before geometry validation in native
            // and wasm32. Never truncate an oversized degree or multiplicity.
            u32::try_from(*n)
                .map(|v| v as usize)
                .map_err(|_| refuse(format!("{what} is out of range")))
        }
        _ => Err(refuse(format!("{what} must be a nonnegative integer"))),
    }
}

pub(crate) fn boolean(v: &Value, what: &str) -> Result<bool> {
    match v {
        Value::Enum(v) if v == "T" => Ok(true),
        Value::Enum(v) if v == "F" => Ok(false),
        _ => Err(refuse(format!("{what} must be .T. or .F."))),
    }
}

pub(crate) fn name(args: &[Value]) -> Option<&str> {
    match args.first() {
        Some(Value::String(v)) => Some(v),
        _ => None,
    }
}

pub(crate) fn values(v: &Value, what: &str) -> Result<Vec<f64>> {
    list(v, what)?.iter().map(|v| number(v, what)).collect()
}

pub(crate) fn ints(v: &Value, what: &str) -> Result<Vec<usize>> {
    list(v, what)?
        .iter()
        .map(|v| usize_value(v, what))
        .collect()
}

pub(crate) fn expand(mults: &[usize], knots: &[f64]) -> Result<Vec<f64>> {
    const MAX_EXPANDED_KNOTS: usize = 4096;
    if mults.len() != knots.len() {
        return Err(refuse("Knot multiplicity count mismatch"));
    }
    let expanded = mults.iter().try_fold(0usize, |total, &multiplicity| {
        total.checked_add(multiplicity)
    });
    let Some(expanded) = expanded.filter(|&count| count <= MAX_EXPANDED_KNOTS) else {
        return Err(refuse("Expanded knot vector exceeds the 4096-entry budget"));
    };
    let mut out = Vec::with_capacity(expanded);
    for (&m, &k) in mults.iter().zip(knots) {
        out.extend(std::iter::repeat_n(k, m));
    }
    Ok(out)
}
