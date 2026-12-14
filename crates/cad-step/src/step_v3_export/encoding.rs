//! STEP entity allocation and spline encoding.
use super::*;
use std::fmt::Write as _;

pub(crate) struct Writer {
    next: usize,
    pub(super) geometric_set: bool,
    pub(super) unit: StepLengthUnit,
    pub(super) max_roundoff_mm: f64,
    shared_points: Option<BTreeMap<Vec<u64>, usize>>,
    pub(crate) rows: Vec<String>,
}
impl Writer {
    pub(crate) fn new() -> Self {
        Self {
            next: 1,
            geometric_set: false,
            unit: StepLengthUnit::Millimetre,
            max_roundoff_mm: 0.,
            shared_points: None,
            rows: Vec::new(),
        }
    }
    pub(super) fn enable_point_sharing(&mut self) {
        self.shared_points = Some(BTreeMap::new());
    }

    fn reserve(&mut self) -> usize {
        let id = self.next;
        self.next += 1;
        id
    }
    fn set(&mut self, id: usize, body: String) {
        // Ids are allocated sequentially, so the row buffer is indexed by
        // id - 1; ordered-map inserts were pure overhead.
        debug_assert_eq!(id, self.rows.len() + 1);
        self.rows.push(body);
    }
    pub(crate) fn emit(&mut self, body: String) -> usize {
        let id = self.reserve();
        self.set(id, body);
        id
    }

    /// Emits a body written straight into its buffer, so hot coordinate rows
    /// avoid an intermediate `String`.
    pub(crate) fn emit_with(&mut self, write: impl FnOnce(&mut String)) -> usize {
        let id = self.reserve();
        let mut body = String::with_capacity(64);
        write(&mut body);
        self.set(id, body);
        id
    }
    pub(crate) fn point(&mut self, p: &[f64]) -> usize {
        // Parameter-space control points are dimensionless, even on
        // spatially large faces. Only 3D geometry uses the file unit.
        let converted;
        let p = if self.unit != StepLengthUnit::Millimetre && p.len() == 3 {
            let factor = self.unit.millimetres();
            // 25.4 mm = 127/5 mm. Keep the residual of its binary encoding
            // in the error budget even when multiplication rounds to x.
            let scale_error = if self.unit == StepLengthUnit::Inch {
                (-5_f64).mul_add(factor, 127.) / 5.
            } else {
                0.
            };
            converted = [0, 1, 2].map(|i| {
                let x = p[i];
                let mut q = x / factor;
                let decoded = q * factor;
                // Division can choose the wrong side of a rounding boundary
                // (e.g. 2 mm in inches). Only choose a neighbour if it
                // restores the original coordinate on a binary64 reader.
                if decoded != x && q != 0. {
                    let adjacent = if decoded < x { q.next_up() } else { q.next_down() };
                    if adjacent * factor == x {
                        q = adjacent;
                    }
                }
                let error = if q == 0. && x != 0. {
                    f64::INFINITY
                } else {
                    let residual = q.mul_add(factor, -x);
                    (q * factor - x).abs().max(q.mul_add(scale_error, residual).abs())
                };
                self.max_roundoff_mm = self.max_roundoff_mm.max(error);
                q
            });
            converted.as_slice()
        } else { p };
        let Some(points) = &self.shared_points else {
            return self.emit_with(|row| {
                row.push_str("CARTESIAN_POINT('',(");
                write_floats(p, row);
                row.push_str("))");
            });
        };
        let key: Vec<_> = p.iter().map(|value| value.to_bits()).collect();
        if let Some(&id) = points.get(&key) {
            return id;
        }
        let id = self.emit_with(|row| {
            row.push_str("CARTESIAN_POINT('',(");
            write_floats(p, row);
            row.push_str("))");
        });
        if let Some(points) = &mut self.shared_points {
            points.insert(key, id);
        }
        id
    }
}
pub(super) fn floats(v: &[f64]) -> String {
    let mut out = String::with_capacity(v.len() * 22);
    write_floats(v, &mut out);
    out
}


/// Appends unsigned counts joined by commas.
fn write_counts(values: &[usize], out: &mut String) {
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let _ = write!(out, "{value}");
    }
}

/// Appends a bracketed float row list joined by commas.
fn write_weight_rows(rows: &[Vec<f64>], out: &mut String) {
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('(');
        write_floats(row, out);
        out.push(')');
    }
}

/// Appends `{:.17E}` values joined by commas without a `String` per value;
/// export bodies format tens of thousands of coordinates.
pub(super) fn write_floats(v: &[f64], out: &mut String) {
    use std::fmt::Write as _;
    for (index, value) in v.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let _ = write!(out, "{value:.17E}");
    }
}
pub(crate) fn enforce_output_limit(text: &str) -> Result<()> {
    if text.len() > MAX_OUTPUT_BYTES {
        return Err(refuse("STEP output exceeds 16 MiB"));
    }
    Ok(())
}
pub(super) fn quadratic_patch_knots(segments: usize) -> Vec<f64> {
    let mut knots = vec![0.; 3];
    for knot in 1..segments {
        knots.extend([knot as f64, knot as f64])
    }
    knots.extend([segments as f64; 3]);
    knots
}


// Face counts and degrees do not establish a periodic carrier: partial
// revolutions can have the same shape of patch records as a complete band.



pub(crate) fn canonical_face_senses(model: &Model) -> Result<Model> {
    let mut result = model.clone();
    let reversed = result
        .shells
        .iter()
        .flat_map(|shell| &shell.faces)
        .filter(|usage| usage.reversed)
        .map(|usage| usage.face)
        .collect::<BTreeSet<_>>();
    for face_index in reversed {
        let face = &mut result.0.faces[face_index];
        let sum = face.surface.knots_u[face.surface.degree_u]
            + face.surface.knots_u[face.surface.knots_u.len() - face.surface.degree_u - 1];
        face.surface.control_points.reverse();
        face.surface.weights.reverse();
        face.surface.knots_u.reverse();
        for knot in &mut face.surface.knots_u {
            *knot = sum - *knot
        }
        let mut loops = vec![face.outer];
        loops.extend(face.holes.iter().copied());
        for loop_index in loops {
            for coedge in &mut result.0.loops[loop_index].coedges {
                for point in &mut coedge.pcurve.control_points {
                    point[0] = sum - point[0]
                }
                coedge.pcurve = coedge.pcurve.reverse()?;
                coedge.reversed = !coedge.reversed;
            }
            result.0.loops[loop_index].coedges.reverse();
        }
    }
    for shell in &mut result.0.shells {
        for usage in &mut shell.faces {
            usage.reversed = false
        }
    }
    result.validate()?;
    Ok(result)
}
pub(crate) fn refs_text(v: &[usize]) -> String {
    let mut out = String::with_capacity(v.len() * 6);
    write_refs_text(v, &mut out);
    out
}

/// Appends `#id` references joined by commas without a `String` per id.
pub(crate) fn write_refs_text(v: &[usize], out: &mut String) {
    for (index, id) in v.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let _ = write!(out, "#{id}");
    }
}
fn knot_form(knots: &[f64]) -> (Vec<usize>, Vec<f64>) {
    let mut m = Vec::new();
    let mut k = Vec::new();
    for &x in knots {
        if k.last()
            .is_some_and(|v: &f64| (*v - x).abs() <= f64::EPSILON)
        {
            *m.last_mut().expect("m grows in lockstep with k, which is non-empty here") += 1;
        } else {
            k.push(x);
            m.push(1);
        }
    }
    (m, k)
}
pub(super) fn emit_curve(w: &mut Writer, c: &Curve) -> usize {
    let cps: Vec<_> = c.control_points.iter().map(|p| w.point(p)).collect();
    let (m, k) = knot_form(&c.knots);
    w.emit_with(|row| {
        let _ = write!(
            row,
            "B_SPLINE_CURVE_WITH_KNOTS('',{},(",
            c.degree
        );
        write_refs_text(&cps, row);
        let _ = write!(
            row,
            "),.UNSPECIFIED.,.F.,.{}.,.F.,(",
            if c.periodic { "T" } else { "F" }
        );
        write_floats(&c.weights, row);
        row.push_str("),(");
        for (index, value) in m.iter().enumerate() {
            if index > 0 {
                row.push(',');
            }
            let _ = write!(row, "{value}");
        }
        row.push_str("),(");
        write_floats(&k, row);
        row.push_str("),.UNSPECIFIED.)");
    })
}
pub(super) fn emit_surface(w: &mut Writer, s: &Surface) -> usize {
    let mut grid = String::new();
    for (index, control_row) in s.control_points.iter().enumerate() {
        if index > 0 {
            grid.push(',');
        }
        grid.push('(');
        for (point_index, point) in control_row.iter().enumerate() {
            if point_index > 0 {
                grid.push(',');
            }
            let id = w.point(point);
            let _ = write!(grid, "#{id}");
        }
        grid.push(')');
    }
    let (mu, ku) = knot_form(&s.knots_u);
    let (mv, kv) = knot_form(&s.knots_v);
    let weights: Vec<f64> = s.weights.iter().flatten().copied().collect();
    w.emit_with(|row| {
        let _ = write!(
            row,
            "B_SPLINE_SURFACE_WITH_KNOTS('',{},{},({grid}),.UNSPECIFIED.,.F.,.{}.,.{}.,.F.,.F.,(",
            s.degree_u,
            s.degree_v,
            if s.periodic_u { "T" } else { "F" },
            if s.periodic_v { "T" } else { "F" },
        );
        write_floats(&weights, row);
        row.push_str("),(");
        for (index, value) in mu.iter().enumerate() {
            if index > 0 {
                row.push(',');
            }
            let _ = write!(row, "{value}");
        }
        row.push_str("),(");
        for (index, value) in mv.iter().enumerate() {
            if index > 0 {
                row.push(',');
            }
            let _ = write!(row, "{value}");
        }
        row.push_str("),(");
        write_floats(&ku, row);
        row.push_str("),(");
        write_floats(&kv, row);
        row.push_str("),.UNSPECIFIED.)");
    })
}
fn all_unit_weights(mut weights: impl Iterator<Item = f64>) -> bool {
    weights.all(|weight| (weight - 1.).abs() <= f64::EPSILON)
}
fn knot_form_exchange(knots: &[f64], exact: bool) -> (Vec<usize>, Vec<f64>) {
    if !exact {
        return knot_form(knots);
    }
    let mut counts = Vec::new();
    let mut values = Vec::new();
    for &knot in knots {
        if values.last() == Some(&knot) {
            *counts.last_mut().expect("counts grows in lockstep with values, which is non-empty here") += 1;
        } else {
            values.push(knot);
            counts.push(1);
        }
    }
    (counts, values)
}
pub(crate) fn emit_curve_v5(w: &mut Writer, c: &Curve) -> usize {
    emit_curve_exchange(w, c, false)
}
pub(crate) fn emit_curve_source(w: &mut Writer, c: &Curve) -> usize {
    emit_curve_exchange(w, c, true)
}
fn emit_curve_exchange(w: &mut Writer, c: &Curve, exact: bool) -> usize {
    let cps: Vec<_> = c.control_points.iter().map(|p| w.point(p)).collect();
    let (m, k) = knot_form_exchange(&c.knots, exact);
    let closed = if c.periodic { "T" } else if w.geometric_set { "U" } else { "F" };
    let cross = if w.geometric_set { "U" } else { "F" };
    let unit = if exact {
        c.weights.iter().all(|&v| v == 1.)
    } else {
        all_unit_weights(c.weights.iter().copied())
    };
    w.emit_with(|row| {
        if unit {
            let _ = write!(row, "B_SPLINE_CURVE_WITH_KNOTS('',{},(", c.degree);
            write_refs_text(&cps, row);
            let _ = write!(row, "),.UNSPECIFIED.,.{closed}.,.{cross}.,(");
        } else {
            let _ = write!(
                row,
                "(BOUNDED_CURVE()B_SPLINE_CURVE({},(",
                c.degree
            );
            write_refs_text(&cps, row);
            let _ = write!(row, "),.UNSPECIFIED.,.{closed}.,.{cross}.)B_SPLINE_CURVE_WITH_KNOTS((");
        }
        write_counts(&m, row);
        row.push_str("),(");
        write_floats(&k, row);
        if unit {
            row.push_str("),.UNSPECIFIED.)");
        } else {
            row.push_str("),.UNSPECIFIED.)CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE((");
            write_floats(&c.weights, row);
            row.push_str("))REPRESENTATION_ITEM(''))");
        }
    })
}
pub(super) fn emit_surface_v5(w: &mut Writer, s: &Surface) -> usize {
    emit_surface_exchange(w, s, false)
}
pub(crate) fn emit_surface_source(w: &mut Writer, s: &Surface) -> usize {
    emit_surface_exchange(w, s, true)
}
fn emit_surface_exchange(w: &mut Writer, s: &Surface, exact: bool) -> usize {
    let mut grid = String::new();
    for (index, control_row) in s.control_points.iter().enumerate() {
        if index > 0 {
            grid.push(',');
        }
        grid.push('(');
        for (point_index, point) in control_row.iter().enumerate() {
            if point_index > 0 {
                grid.push(',');
            }
            let id = w.point(point);
            let _ = write!(grid, "#{id}");
        }
        grid.push(')');
    }
    let (mu, ku) = knot_form_exchange(&s.knots_u, exact);
    let (mv, kv) = knot_form_exchange(&s.knots_v, exact);
    let cross = if w.geometric_set { "U" } else { "F" };
    let pu = if s.periodic_u { "T" } else { cross };
    let pv = if s.periodic_v { "T" } else { cross };
    let unit = if exact {
        s.weights.iter().flatten().all(|&v| v == 1.)
    } else {
        all_unit_weights(s.weights.iter().flatten().copied())
    };
    if unit {
        w.emit_with(|row| {
            let _ = write!(
                row,
                "B_SPLINE_SURFACE_WITH_KNOTS('',{},{},({grid}),.UNSPECIFIED.,.{pu}.,.{pv}.,.{cross}.,(",
                s.degree_u, s.degree_v
            );
            write_counts(&mu, row);
            row.push_str("),(");
            write_counts(&mv, row);
            row.push_str("),(");
            write_floats(&ku, row);
            row.push_str("),(");
            write_floats(&kv, row);
            row.push_str("),.UNSPECIFIED.)");
        })
    } else {
        w.emit_with(|row| {
            let _ = write!(
                row,
                "(BOUNDED_SURFACE()B_SPLINE_SURFACE({},{},({grid}),.UNSPECIFIED.,.{pu}.,.{pv}.,.{cross}.)B_SPLINE_SURFACE_WITH_KNOTS((",
                s.degree_u, s.degree_v
            );
            write_counts(&mu, row);
            row.push_str("),(");
            write_counts(&mv, row);
            row.push_str("),(");
            write_floats(&ku, row);
            row.push_str("),(");
            write_floats(&kv, row);
            row.push_str("),.UNSPECIFIED.)GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE((");
            write_weight_rows(&s.weights, row);
            row.push_str("))REPRESENTATION_ITEM('')SURFACE())");
        })
    }
}
