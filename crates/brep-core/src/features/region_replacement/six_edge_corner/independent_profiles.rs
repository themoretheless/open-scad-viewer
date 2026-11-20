use super::*;

/// Exact graph in the canonical stock chart. XY is scaled by SCALE; Bernstein
/// heights are already in millimeters. The polygon trims the bounding rectangle.
pub struct IndependentCornerPanel {
    pub polygon: Vec<[i64; 2]>,
    pub chart_bounds: [[i64; 2]; 2],
    pub heights_mm: Vec<Vec<Q>>,
}

fn blend(axis_index: usize, state: i8) -> Poly {
    if state != 0 {
        return constant(q(i64::from(state > 0)));
    }
    let mut t = axis(axis_index);
    add(&mut t, &constant(q(A)), &Q::one());
    for v in t.values_mut() {
        *v /= q(2 * A);
    }
    let mut factor = constant(q(10));
    add(&mut factor, &t, &q(-15));
    add(&mut factor, &power(&t, 2), &q(6));
    product(&power(&t, 3), &factor)
}

fn independent_cells(handles: [[f64; 2]; 3]) -> Result<Vec<Cell>> {
    if handles.iter().flatten().any(|h| !(0.0..=1.0).contains(h)) {
        return Err(fail("Independent arm handles must lie in [0,1]"));
    }
    let mut cells = cells(true, handles.map(|pair| pair[0]))?;
    for cell in &mut cells {
        for (i, pair) in handles.iter().enumerate() {
            if cell.states[i] != 0 || pair[0] == pair[1] {
                continue;
            }
            let mut sensitivity = field(i, 0, 1.);
            add(&mut sensitivity, &field(i, 0, 0.), &q(-1));
            let j = (i + 1) % 3;
            let delta = Q::from_f64(pair[0]).unwrap() - Q::from_f64(pair[1]).unwrap();
            add(
                &mut cell.height,
                &product(&sensitivity, &blend(j, cell.states[j])),
                &delta,
            );
        }
    }
    Ok(cells)
}

/// Assemble the canonical six-arm shell. Binary pole conversion bounds each
/// coordinate error; surface derivatives require separate qualification.
pub fn six_edge_independent_body_candidate(handles: [[f64; 2]; 3]) -> Result<Model> {
    fn pole(x: &Q) -> Result<f64> {
        let f = x
            .to_f64()
            .ok_or_else(|| fail("Pole outside binary range"))?;
        let y = Q::from_f64(f).ok_or_else(|| fail("Nonfinite pole"))?;
        let limit = q(1) / q(1_000_000_000_000);
        if y > x + &limit || y < x - &limit {
            return Err(fail("Binary pole displacement exceeds 1e-12 mm"));
        }
        Ok(f)
    }
    Ok(construct_cells(independent_cells(handles)?, pole, 1)?.0)
}

pub(super) fn strip_chart(axis: usize, p: Point) -> Point {
    match axis {
        0 => p,
        1 => [p[0] + p[1], p[1]],
        _ => [p[0], p[0] + p[1]],
    }
}
pub(super) fn strip_surface(i: usize, height: &Poly) -> Result<Surface> {
    let u = axis(0);
    let v = axis(1);
    let mut difference = u.clone();
    add(&mut difference, &v, &q(-1));
    let (x, y, b, degrees) = match i {
        0 => (u, v, [[-3, 3], [6, 8]], [6, 5]),
        1 => (difference, v, [[6, 8], [-3, 3]], [5, 6]),
        _ => {
            let mut y = v;
            add(&mut y, &u, &q(-1));
            (u, y, [[6, 8], [-3, 3]], [5, 6])
        }
    };
    let mut local_height = Poly::new();
    for (&(j, k), c) in height {
        add(&mut local_height, &product(&power(&x, j), &power(&y, k)), c);
    }
    let mut surface = graph(&local_height, b, degrees, exact)?;
    for p in surface.control_points.iter_mut().flatten() {
        if i == 1 {
            p[0] = exact(&(Q::from_f64(p[0]).unwrap() - Q::from_f64(p[1]).unwrap()))?;
        }
        if i == 2 {
            p[1] = exact(&(Q::from_f64(p[1]).unwrap() - Q::from_f64(p[0]).unwrap()))?;
        }
    }
    Ok(surface)
}

/// Move the independent handle change outside the common junction. All
/// surface poles must be exactly representable before publishing a candidate.
pub fn six_edge_longitudinal_body_candidate(handles: [[f64; 2]; 3]) -> Result<Model> {
    if handles.iter().flatten().any(|v| !(0.0..=1.0).contains(v)) {
        return Err(fail("Invalid arm handle"));
    }
    let mut panels = Vec::new();
    for cell in cells(true, handles.map(|h| h[0]))? {
        let Some(i) = (0..3).find(|&i| {
            cell.states[i] == 0
                && handles[i][0] != handles[i][1]
                && cell.polygon.iter().any(|&p| linear(p, (i + 1) % 3) > 6)
        }) else {
            panels.push(cell);
            continue;
        };
        let axis_index = (i + 1) % 3;
        let mut delta = field(i, 0, handles[i][0]);
        add(&mut delta, &field(i, 0, handles[i][1]), &q(-1));
        let mut t = axis(axis_index);
        add(&mut t, &constant(q(6)), &q(-1));
        for c in t.values_mut() {
            *c /= q(2);
        }
        let mut blend = constant(q(10));
        add(&mut blend, &t, &q(-15));
        add(&mut blend, &power(&t, 2), &q(6));
        let ramp = product(&delta, &product(&power(&t, 3), &blend));
        for part in 0..3 {
            let mut face = cell.clone();
            face.support_bounds = Some(bounds(&cell.polygon));
            if part > 0 {
                face.polygon = clip(
                    &face.polygon,
                    axis_index,
                    if part == 1 { 6 } else { 8 },
                    false,
                )?;
            }
            if part < 2 {
                face.polygon = clip(
                    &face.polygon,
                    axis_index,
                    if part == 0 { 6 } else { 8 },
                    true,
                )?;
            }
            if face.polygon.len() < 3 || area(&face.polygon) == 0 {
                continue;
            }
            if part == 1 {
                face.strip = Some(i);
                add(&mut face.height, &ramp, &Q::one());
            }
            if part == 2 {
                add(&mut face.height, &delta, &Q::one());
            }
            panels.push(face);
        }
    }
    // Split each neighboring trim at every newly introduced edge endpoint.
    let vertices: std::collections::BTreeSet<_> = panels
        .iter()
        .flat_map(|c| c.polygon.iter().copied())
        .collect();
    for panel in &mut panels {
        let mut polygon = Vec::new();
        for (a, b) in panel
            .polygon
            .iter()
            .zip(panel.polygon.iter().cycle().skip(1))
        {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let length = dx * dx + dy * dy;
            let along = |p: Point| (p[0] - a[0]) * dx + (p[1] - a[1]) * dy;
            let mut points: Vec<_> = vertices
                .iter()
                .copied()
                .filter(|p| {
                    (p[0] - a[0]) * dy == (p[1] - a[1]) * dx && (0..length).contains(&along(*p))
                })
                .collect();
            points.sort_by_key(|p| along(*p));
            polygon.extend(points);
        }
        panel.polygon = polygon;
    }
    Ok(construct_cells(panels, exact, 1)?.0)
}

/// Each axis has two arm handles, ordered by increasing value of the next
/// cyclic axis. The quintic blend has zero first and second end derivatives.
pub fn six_edge_profile_panels(handles: [[f64; 2]; 3]) -> Result<Vec<IndependentCornerPanel>> {
    let mut out = Vec::new();
    for cell in independent_cells(handles)? {
        let chart_bounds = bounds(&cell.polygon);
        let poly = local(&cell.height, chart_bounds);
        let (du, dv) = poly
            .keys()
            .fold((1, 1), |(u, v), &(i, j)| (u.max(i), v.max(j)));
        let mut heights_mm = vec![vec![Q::zero(); dv + 1]; du + 1];
        for (i, row) in heights_mm.iter_mut().enumerate() {
            for (j, z) in row.iter_mut().enumerate() {
                for (&(u, v), c) in &poly {
                    if u <= i && v <= j {
                        *z += c * q(choose(i, u)) * q(choose(j, v))
                            / (q(choose(du, u)) * q(choose(dv, v)));
                    }
                }
                *z *= scale();
            }
        }
        out.push(IndependentCornerPanel {
            polygon: cell.polygon,
            chart_bounds,
            heights_mm,
        });
    }
    Ok(out)
}

pub struct IndependentRadiusPanels {
    pub panels: Vec<IndependentCornerPanel>,
    pub handles: [[f64; 2]; 3],
    pub midline_radius_intervals_mm: [[[f64; 2]; 2]; 3],
}

/// Specify both arms of each axis independently, in the same order as
/// six_edge_profile_panels. Beyond the central blend, the handle is constant,
/// so each midline uses the same principal-radius law as the paired profile.
pub fn six_edge_radius_panels(radii_mm: [[f64; 2]; 3]) -> Result<IndependentRadiusPanels> {
    let mut handles = [[0.; 2]; 3];
    let mut intervals = [[[0.; 2]; 2]; 3];
    for side in 0..2 {
        let (h, b) = fit_midline_radii(radii_mm.map(|pair| pair[side]))?;
        for axis in 0..3 {
            handles[axis][side] = h[axis];
            intervals[axis][side] = b[axis];
        }
    }
    Ok(IndependentRadiusPanels {
        panels: six_edge_profile_panels(handles)?,
        handles,
        midline_radius_intervals_mm: intervals,
    })
}

/// Sew the selected corner after matching the complete stock in its placed frame.
pub fn six_edge_selected_body(
    source: &Model,
    selections: &[(crate::TopoId, f64)],
) -> Result<Model> {
    source.validate()?;
    let mut stock = six_edge_corner_stock()?;
    if source.vertices.len() != stock.vertices.len() || !source.persistent_naming_complete() {
        return Err(fail("Expected a fully named six-arm stock"));
    }
    stock.1 = source.1.clone();
    if source.0 == stock.0 {
        let panels = six_edge_selected_radius_panels(source, selections)?;
        return six_edge_longitudinal_body_candidate(panels.handles);
    }
    for (axes, parity) in [
        ([0, 1, 2], 1.),
        ([1, 2, 0], 1.),
        ([2, 0, 1], 1.),
        ([1, 0, 2], -1.),
        ([2, 1, 0], -1.),
        ([0, 2, 1], -1.),
    ] {
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                let signs = [x, y, x * y * parity];
                let mut matrix = [[0.; 4]; 4];
                matrix[3][3] = 1.;
                for i in 0..3 {
                    matrix[i][axes[i]] = signs[i];
                    matrix[i][3] =
                        source.vertices[0].point[i] - signs[i] * stock.vertices[0].point[axes[i]];
                }
                if matrix[..3]
                    .iter()
                    .any(|row| (row[3].abs() + 100.) * f64::EPSILON > source.tolerance_mm)
                    || !stock.vertices.iter().zip(&source.vertices).all(|(a, b)| {
                        (0..3).all(|i| signs[i] * a.point[axes[i]] + matrix[i][3] == b.point[i])
                    })
                {
                    continue;
                }
                if crate::transform::affine(&stock, matrix)?.0 == source.0 {
                    let panels = six_edge_selected_radius_panels(&stock, selections)?;
                    return crate::transform::affine(
                        &six_edge_longitudinal_body_candidate(panels.handles)?,
                        matrix,
                    );
                }
            }
        }
    }
    if let Some(matrix) = stock_rigid_frame(&stock, source) {
        let candidate = crate::transform::affine(&stock, matrix)?;
        if same_placed_stock(candidate, source, matrix) {
            let panels = six_edge_selected_radius_panels(&stock, selections)?;
            return crate::transform::affine(
                &six_edge_longitudinal_body_candidate(panels.handles)?,
                matrix,
            );
        }
    }
    Err(fail(
        "Selected body does not match a supported rigid placement of the six-arm stock",
    ))
}

/// Recover three world directions from independent spans of the canonical stock.
fn stock_rigid_frame(stock: &Model, source: &Model) -> Option<[[f64; 4]; 4]> {
    let mut matrix = [[0.; 4]; 4];
    for (axis, (a, b)) in [(10, 7), (11, 8), (10, 0)].into_iter().enumerate() {
        let span = stock.vertices[b].point[axis] - stock.vertices[a].point[axis];
        for (i, row) in matrix[..3].iter_mut().enumerate() {
            row[axis] = (source.vertices[b].point[i] - source.vertices[a].point[i]) / span;
        }
    }
    let scale = source
        .vertices
        .iter()
        .flat_map(|v| v.point)
        .map(f64::abs)
        .fold(32., f64::max);
    let tol = 32. * f64::EPSILON * scale;
    if tol > source.tolerance_mm {
        return None;
    }
    for i in 0..3 {
        for j in 0..3 {
            let dot = (0..3).map(|k| matrix[k][i] * matrix[k][j]).sum::<f64>();
            if (dot - f64::from(i == j)).abs() > 64. * f64::EPSILON {
                return None;
            }
        }
    }
    let [a, b, c, _] = matrix;
    if a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
        <= 0.
    {
        return None;
    }
    for (i, row) in matrix[..3].iter_mut().enumerate() {
        row[3] = source.vertices[0].point[i]
            - (0..3)
                .map(|k| row[k] * stock.vertices[0].point[k])
                .sum::<f64>();
    }
    matrix[3][3] = 1.;
    Some(matrix)
}

/// Only 3D coordinates may differ by frame-recovery roundoff. Compare every
/// other field (including all trim charts, weights, knots and incidence) exactly.
fn same_placed_stock(mut placed: Model, source: &Model, matrix: [[f64; 4]; 4]) -> bool {
    let tol = 32.
        * f64::EPSILON
        * (32.
            + matrix[..3]
                .iter()
                .map(|row| row[3].abs())
                .fold(0., f64::max));
    if tol > source.tolerance_mm {
        return false;
    }
    let align = |a: &mut [f64], b: &[f64]| {
        if a.len() != b.len() || !a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol) {
            return false;
        }
        a.copy_from_slice(b);
        true
    };
    for (x, y) in placed.vertices.iter_mut().zip(&source.vertices) {
        if !align(&mut x.point, &y.point) {
            return false;
        }
    }
    for (x, y) in placed.edges.iter_mut().zip(&source.edges) {
        for (a, b) in x
            .curve
            .control_points
            .iter_mut()
            .zip(&y.curve.control_points)
        {
            if !align(a, b) {
                return false;
            }
        }
    }
    for (x, y) in placed.faces.iter_mut().zip(&source.faces) {
        for (a, b) in x
            .surface
            .control_points
            .iter_mut()
            .flatten()
            .zip(y.surface.control_points.iter().flatten())
        {
            if !align(a, b) {
                return false;
            }
        }
    }
    placed.0 == source.0
}

/// Resolve six persistent selections on the admitted canonical stock. Each
/// ray is classified from its endpoint opposite the common apex.
pub fn six_edge_selected_radius_panels(
    source: &Model,
    selections: &[(crate::TopoId, f64)],
) -> Result<IndependentRadiusPanels> {
    if selections.len() != 6 || source.0 != six_edge_corner_stock()?.0 {
        return Err(fail("Expected six selected arms of the canonical corner"));
    }
    source.validate()?;
    if source.1.edges.len() != source.edges.len() || !source.persistent_naming_complete() {
        return Err(fail("Incomplete source edge identities"));
    }
    let apex = source
        .vertices
        .iter()
        .position(|v| v.point == [0., 0., H as f64 * SCALE])
        .ok_or_else(|| fail("Missing canonical apex"))?;
    let mut radii = [[None; 2]; 3];
    for &(id, radius) in selections {
        let mut matches = source
            .1
            .edges
            .iter()
            .enumerate()
            .filter(|(_, key)| **key == id);
        let (i, _) = matches
            .next()
            .ok_or_else(|| fail("Unknown selected edge identity"))?;
        if matches.next().is_some() {
            return Err(fail("Ambiguous selected edge identity"));
        }
        let [a, b] = source.edges[i].vertices;
        let end = if a == apex {
            b
        } else if b == apex {
            a
        } else {
            return Err(fail("Selected edge misses the corner apex"));
        };
        let point = &source.vertices[end].point;
        let (x, y) = (point[0], point[1]);
        let (axis, positive) = if x == 0. && y != 0. {
            (0, y > 0.)
        } else if y == 0. && x != 0. {
            (1, x > 0.)
        } else if x == -y && x != 0. {
            (2, x > 0.)
        } else {
            return Err(fail("Selected edge has no canonical arm"));
        };
        if radii[axis][usize::from(positive)].replace(radius).is_some() {
            return Err(fail("Repeated selected corner arm"));
        }
    }
    // Six distinct assignments to six slots exhaust all arms.
    six_edge_radius_panels(radii.map(|pair| pair.map(Option::unwrap)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn six_distinct_handles_form_one_closed_shell() {
        let model = six_edge_independent_body_candidate([[0., 0.125], [0.25, 0.375], [0.5, 0.625]])
            .unwrap();
        assert_eq!(model.faces.len(), 26);
        assert_eq!(model.shells.len(), 1);
        assert_eq!(model.bodies.len(), 1);
        assert!(model.shells[0].closed);
        let closure = crate::watertight::inspect_with_exact(&model, 1000000, 1000000).unwrap();
        assert_eq!(
            closure.closure.status,
            crate::watertight::Closure::WithinTolerance
        );
    }
    #[test]
    fn independent_handles_reach_the_literal_bernstein_conversion() {
        let panels = six_edge_profile_panels([[0., 0.125], [0.25, 0.375], [0.5, 0.625]]).unwrap();
        assert_eq!(panels.len(), 19);
        let handles = [[0., 0.125], [0.25, 0.375], [0.5, 0.625]];
        for pt in [[0, -8], [0, 8], [-8, 0], [8, 0], [-8, 8], [8, -8]] {
            let contains = |panel: &&IndependentCornerPanel| {
                let p = &panel.polygon;
                (0..p.len()).all(|i| {
                    let a = p[i];
                    let b = p[(i + 1) % p.len()];
                    (b[0] - a[0]) * (pt[1] - a[1]) > (b[1] - a[1]) * (pt[0] - a[0])
                })
            };
            let panel = panels.iter().find(contains).unwrap();
            let basis = |dim: usize, degree: usize| {
                let [lo, hi] = panel.chart_bounds[dim];
                let t = q(pt[dim] - lo) / q(hi - lo);
                (0..=degree)
                    .map(|i| {
                        q(choose(degree, i))
                            * t.pow(i as i32)
                            * (Q::one() - &t).pow((degree - i) as i32)
                    })
                    .collect::<Vec<_>>()
            };
            let u = basis(0, panel.heights_mm.len() - 1);
            let v = basis(1, panel.heights_mm[0].len() - 1);
            let actual: Q = panel
                .heights_mm
                .iter()
                .zip(u)
                .map(|(row, w)| w * row.iter().zip(&v).map(|(a, b)| a * b).sum::<Q>())
                .sum();
            let states = std::array::from_fn(|i| linear(pt, i).signum() as i8);
            let local_handles =
                std::array::from_fn(|i| handles[i][usize::from(linear(pt, (i + 1) % 3) > 0)]);
            assert_eq!(actual, scale() * value(&roof(states, local_handles), pt));
        }
        let heights: Vec<_> = panels
            .iter()
            .flat_map(|p| p.heights_mm.iter().flatten())
            .collect();
        let losses = heights.iter().filter(|z| exact(z).is_err()).count();
        eprintln!(
            "{} height coefficients; {} exceed exact binary representation",
            heights.len(),
            losses
        );
        assert!(losses > 0);
        assert!(
            panels
                .iter()
                .any(|p| p.heights_mm.len() > 7 || p.heights_mm[0].len() > 7)
        );
    }
}
