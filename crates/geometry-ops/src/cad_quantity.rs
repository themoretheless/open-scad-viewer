//! Parse a numeric CAD dimension and its optional unit into millimetres or degrees.
pub fn parse(text: &str, kind: &str) -> Result<f64, &'static str> {
    if text.len() > 128 {
        return Err("number");
    }
    let normalized = text.trim().to_lowercase().replace(',', ".");
    let end = normalized
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '+' | '-' | 'e'))
        .unwrap_or(normalized.len());
    let Ok(number) = normalized[..end].parse::<f64>() else {
        return Err("number");
    };
    let unit = normalized[end..].trim();
    let factor = match (kind, unit) {
        (_, "") | ("length", "mm") | ("angle", "deg" | "°") => 1.0,
        ("length", "cm") => 10.0,
        ("length", "m") => 1000.0,
        ("length", "in" | "\"") => 25.4,
        ("angle", "rad") => 180.0 / std::f64::consts::PI,
        _ => return Err("unit"),
    };
    let value = number * factor;
    if !value.is_finite() {
        return Err("number");
    }
    Ok(value)
}
