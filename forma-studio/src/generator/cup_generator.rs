//! Native generator for the round storage cup / Spiral Vase blank.
//!
//! The canonical model is `examples/cup-vase-mode.scad`; this generator
//! substitutes its parameter assignment block so the Web and native variants
//! share one source and cannot drift.

use serde_json::{json, Map, Value};

const TEMPLATE: &str = include_str!("../../../examples/cup-vase-mode.scad");

/// Numeric cup parameters: (key, default, minimum, maximum).
const NUMERIC_FIELDS: [(&str, f64, f64, f64); 11] = [
    ("bottom_diameter", 72.0, 40.0, 160.0),
    ("top_diameter", 80.0, 40.0, 180.0),
    ("height", 65.0, 25.0, 180.0),
    ("bottom_thickness", 2.8, 0.8, 8.0),
    ("wall_thickness", 1.0, 0.8, 5.0),
    ("base_chamfer", 2.5, 0.0, 12.0),
    ("floor_fillet", 4.0, 0.0, 15.0),
    ("rim_round", 1.0, 0.0, 6.0),
    ("barrel", 0.0, -10.0, 10.0),
    ("profile_steps", 12.0, 8.0, 48.0),
    ("segments", 96.0, 24.0, 192.0),
];

pub fn default_params() -> Value {
    let mut map = Map::new();
    map.insert("vase_mode".to_owned(), Value::Bool(true));
    map.insert("pattern".to_owned(), json!("smooth"));
    map.insert("pattern_depth".to_owned(), json!(0.5));
    map.insert("pattern_count".to_owned(), json!(18.0));
    for (key, default, _, _) in NUMERIC_FIELDS {
        map.insert(key.to_owned(), json!(default));
    }
    Value::Object(map)
}

fn pattern_name(params: &Value) -> &str {
    params
        .get("pattern")
        .and_then(Value::as_str)
        .unwrap_or("smooth")
}

fn pattern_twist(pattern: &str) -> f64 {
    match pattern {
        "knit" => 30.0,
        "spiral" => 240.0,
        _ => 0.0,
    }
}

fn hash01(a: usize, b: usize, salt: u32) -> f64 {
    let mut x = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ salt;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    f64::from(x) / f64::from(u32::MAX)
}

fn pattern_offset(
    pattern: &str,
    angle: f64,
    z: f64,
    height: f64,
    count: f64,
    depth: f64,
    ring: usize,
    vertex: usize,
) -> f64 {
    let twist = pattern_twist(pattern).to_radians();
    let phase = angle + twist * (z / height);
    match pattern {
        "flutes" => depth * (count * angle).cos(),
        "spiral" => depth * (count * phase).cos(),
        "knit" => depth * (0.65 * (count * phase).sin() + 0.35 * (2.0 * count * angle + 0.7).sin()),
        "fuzzy" => depth * (2.0 * hash01(ring, vertex, 0x9E37_79B9) - 1.0),
        "loops" => {
            let rows = 6.0;
            let columns = count.min(14.0).max(8.0);
            let row = (z / height * rows).floor();
            let u = (angle / std::f64::consts::TAU * columns + 0.5 * (row % 2.0)).fract();
            let v = (z / height * rows).fract();
            let dx = 2.0 * (u - 0.5);
            let dy = 2.0 * (v - 0.5);
            let r2 = dx * dx + dy * dy;
            if r2 < 1.0 {
                depth * (1.0 - r2)
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

/// Hollow 1 mm patterned cup as one watertight polyhedron. Rings carry the
/// pattern on the outside and a smooth 1 mm offset on the inside, so no boolean
/// union is required (the native solid kernel budget stays well below its limit).
fn generate_pattern(params: &Value, pattern: &str) -> Result<String, String> {
    let bottom_diameter = as_number(params, "bottom_diameter", 72.0, 40.0, 160.0);
    let top_diameter = as_number(params, "top_diameter", 80.0, 40.0, 180.0);
    let height = as_number(params, "height", 65.0, 25.0, 180.0);
    let wall = as_number(params, "wall_thickness", 1.0, 0.8, 5.0);
    let bottom_thickness = as_number(params, "bottom_thickness", 2.8, 0.8, 8.0);
    let segments = as_number(params, "segments", 96.0, 24.0, 192.0).round() as usize;
    let bottom_r = bottom_diameter / 2.0;
    let top_r = top_diameter / 2.0;
    let inner_base = bottom_r - wall;
    if inner_base <= 0.5 {
        return Err("patterned cup needs a larger base than the wall".into());
    }
    let count = as_number(params, "pattern_count", 18.0, 6.0, 48.0).round();
    let depth = as_number(params, "pattern_depth", 0.5, 0.0, 1.5).min(wall * 0.5);
    let n = segments.min(56).max(24);
    let z_floor = bottom_thickness.min(height - 2.0).max(0.8);
    let nz_out = (height / 4.5).round().clamp(12.0, 16.0) as usize;
    let nz_in = ((nz_out as f64 * 0.72).round() as usize).max(8);
    let taper = top_r - bottom_r;
    let outer_radius = |z: f64, angle: f64, ring: usize, vertex: usize| {
        let base = bottom_r + taper * (z / height);
        base + pattern_offset(pattern, angle, z, height, count, depth, ring, vertex)
    };
    let inner_radius = |z: f64| inner_base + taper * (z / height);

    let mut points: Vec<(f64, f64, f64)> = Vec::new();
    let mut faces: Vec<[usize; 3]> = Vec::new();
    let mut outer_rings: Vec<Vec<usize>> = Vec::with_capacity(nz_out + 1);
    for ring in 0..=nz_out {
        let z = height * ring as f64 / nz_out as f64;
        let mut vertices = Vec::with_capacity(n);
        for vertex in 0..n {
            let angle = std::f64::consts::TAU * vertex as f64 / n as f64;
            let radius = outer_radius(z, angle, ring, vertex);
            vertices.push(points.len());
            points.push((radius * angle.cos(), radius * angle.sin(), z));
        }
        outer_rings.push(vertices);
    }
    let mut inner_rings: Vec<Vec<usize>> = Vec::with_capacity(nz_in + 1);
    for ring in 0..=nz_in {
        let z = z_floor + (height - z_floor) * ring as f64 / nz_in as f64;
        let radius = inner_radius(z);
        let mut vertices = Vec::with_capacity(n);
        for vertex in 0..n {
            let angle = std::f64::consts::TAU * vertex as f64 / n as f64;
            vertices.push(points.len());
            points.push((radius * angle.cos(), radius * angle.sin(), z));
        }
        inner_rings.push(vertices);
    }
    let bottom_center = points.len();
    points.push((0.0, 0.0, 0.0));
    let floor_center = points.len();
    points.push((0.0, 0.0, z_floor));

    for vertex in 0..n {
        let next = (vertex + 1) % n;
        faces.push([bottom_center, outer_rings[0][next], outer_rings[0][vertex]]);
    }
    for ring in 0..nz_out {
        for vertex in 0..n {
            let next = (vertex + 1) % n;
            let a = outer_rings[ring][vertex];
            let b = outer_rings[ring][next];
            let c = outer_rings[ring + 1][next];
            let d = outer_rings[ring + 1][vertex];
            faces.push([a, b, c]);
            faces.push([a, c, d]);
        }
    }
    for vertex in 0..n {
        let next = (vertex + 1) % n;
        let a = outer_rings[nz_out][vertex];
        let b = outer_rings[nz_out][next];
        let c = inner_rings[nz_in][next];
        let d = inner_rings[nz_in][vertex];
        faces.push([a, b, c]);
        faces.push([a, c, d]);
    }
    for ring in 0..nz_in {
        for vertex in 0..n {
            let next = (vertex + 1) % n;
            let a = inner_rings[ring + 1][vertex];
            let b = inner_rings[ring + 1][next];
            let c = inner_rings[ring][next];
            let d = inner_rings[ring][vertex];
            faces.push([a, b, c]);
            faces.push([a, c, d]);
        }
    }
    for vertex in 0..n {
        let next = (vertex + 1) % n;
        faces.push([inner_rings[0][vertex], inner_rings[0][next], floor_center]);
    }

    let points_text = points
        .iter()
        .map(|(x, y, z)| format!("[{x:.3},{y:.3},{z:.3}]"))
        .collect::<Vec<_>>()
        .join(",");
    let faces_text = faces
        .iter()
        .map(|[a, b, c]| format!("[{a},{b},{c}]"))
        .collect::<Vec<_>>()
        .join(",");
    let header = format!(
        "// cup-vase-mode.scad | pattern={pattern} | hollow 1 mm wall | wall={} mm | depth={} mm | count={} | rings={}x{} | facets={}\n",
        format_number(wall),
        format_number(depth),
        format_number(count),
        nz_out,
        nz_in,
        n
    );
    Ok(format!(
        "{header}polyhedron(points=[{points_text}], faces=[{faces_text}], convexity=8);\n"
    ))
}

fn as_bool(params: &Value, key: &str, fallback: bool) -> bool {
    match params.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(value)) => matches!(value.as_str(), "true" | "on" | "1"),
        _ => fallback,
    }
}

fn as_number(params: &Value, key: &str, fallback: f64, minimum: f64, maximum: f64) -> f64 {
    let raw = params
        .get(key)
        .and_then(|value| match value {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        })
        .filter(|value| value.is_finite())
        .unwrap_or(fallback);
    raw.clamp(minimum, maximum)
}

fn format_number(value: f64) -> String {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if rounded == 0.0 {
        "0".to_owned()
    } else {
        format!("{rounded}")
    }
}

fn replace_param(source: &str, key: &str, value: &str) -> Result<String, String> {
    let marker = format!("{key} = ");
    let mut output = String::with_capacity(source.len() + 32);
    let mut replaced = false;
    for line in source.lines() {
        if line.starts_with(&marker) && !replaced {
            let semicolon = line
                .find(';')
                .ok_or_else(|| format!("cup template line `{key}` is missing `;`"))?;
            output.push_str(&marker);
            output.push_str(value);
            output.push_str(&line[semicolon..]);
            replaced = true;
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
    if !replaced {
        return Err(format!("cup template is missing parameter `{key}`"));
    }
    Ok(output)
}

pub fn generate(params: &Value) -> Result<String, String> {
    let pattern = pattern_name(params);
    if pattern != "smooth" {
        return generate_pattern(params, pattern);
    }
    let mut source = TEMPLATE.to_owned();
    let vase_mode = as_bool(params, "vase_mode", true);
    source = replace_param(
        &source,
        "vase_mode",
        if vase_mode { "true" } else { "false" },
    )?;
    for (key, default, minimum, maximum) in NUMERIC_FIELDS {
        let value = as_number(params, key, default, minimum, maximum);
        source = replace_param(&source, key, &format_number(value))?;
    }
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_produce_a_viewer_compatible_cup_source() {
        let source = generate(&default_params()).unwrap();
        assert!(source.contains("vase_mode = true;"));
        assert!(source.contains("bottom_diameter = 72;"));
        assert!(source.contains("rotate_extrude"));
        assert!(source.contains("profile_start();"));
    }

    #[test]
    fn knit_pattern_emits_a_hollow_polyhedron() {
        let mut params = default_params();
        params["pattern"] = json!("knit");
        let source = generate(&params).unwrap();
        assert!(source.contains("pattern=knit"));
        assert!(source.contains("hollow 1 mm wall"));
        assert!(source.contains("polyhedron(points=["));
        assert!(
            source.len() < 250_000,
            "generated source is {} chars",
            source.len()
        );
        assert!(source.contains("faces=["));
        assert!(source.contains("convexity=8"));
        assert!(
            source.len() < 250_000,
            "generated source is {} chars",
            source.len()
        );
    }

    #[test]
    fn loops_pattern_emits_a_hollow_polyhedron() {
        let mut params = default_params();
        params["pattern"] = json!("loops");
        let source = generate(&params).unwrap();
        assert!(source.contains("pattern=loops"));
        assert!(source.contains("hollow 1 mm wall"));
        assert!(source.contains("polyhedron(points=["));
        assert!(source.len() < 250_000);
    }

    #[test]
    fn fuzzy_pattern_emits_a_hollow_polyhedron() {
        let mut params = default_params();
        params["pattern"] = json!("fuzzy");
        let source = generate(&params).unwrap();
        assert!(source.contains("pattern=fuzzy"));
        assert!(source.contains("hollow 1 mm wall"));
        assert!(source.contains("polyhedron(points=["));
    }

    #[test]
    fn parameters_are_clamped_and_hollow_mode_is_applied() {
        let params = json!({
            "vase_mode": false,
            "bottom_diameter": 1.0,
            "top_diameter": 500.0,
            "height": 999.0,
            "wall_thickness": 99.0,
            "base_chamfer": -3.0,
            "segments": 1.0,
        });
        let source = generate(&params).unwrap();
        assert!(source.contains("vase_mode = false;"));
        assert!(source.contains("bottom_diameter = 40;"));
        assert!(source.contains("top_diameter = 180;"));
        assert!(source.contains("height = 180;"));
        assert!(source.contains("wall_thickness = 5;"));
        assert!(source.contains("base_chamfer = 0;"));
        assert!(source.contains("segments = 24;"));
    }
}
