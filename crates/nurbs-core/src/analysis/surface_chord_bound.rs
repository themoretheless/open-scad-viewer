//! Certified flatness bounds for parameter cells of a NURBS surface.
//!
//! For a parameter triangle with vertices `p_i` inside the rectangle `D` and a
//! point `x` with barycentric weights `λ_i`, Taylor's formula with integral
//! remainder gives `S(x) - Σ λ_i S(p_i) = -Σ λ_i ∫₀¹ (1-t) D²S(..)[d_i, d_i] dt`
//! with `d_i = p_i - x`. In the unit coordinates of `D` every `|d_i|` is at
//! most one per axis, so `|S(x) - Σ λ_i S(p_i)| <= (|S_uu| + 2|S_uv| + |S_vv|)/2`
//! with suprema over `D`. The formula needs `S ∈ C¹` with piecewise bounded
//! second derivatives, so `D` may cross interior knots only where the
//! multiplicity leaves at least `C¹` continuity; the suprema are taken per
//! knot piece from interval jets of the original rational surface and
//! rescaled to the unit coordinates of `D`.
use super::surface_measure::jets;
use crate::{
    Error, Result, check,
    distance_bounds::{Interval as I, box_distance},
    numerics::interval_vec3::norm,
    surface::Surface,
};

type KnotPiece = (usize, [f64; 2]);

/// Knot pieces of `[a, b]`, refusing interior knots below `C¹`.
fn pieces(knots: &[f64], degree: usize, count: usize, [a, b]: [f64; 2]) -> Result<Vec<KnotPiece>> {
    let pieces = any_pieces(knots, degree, count, [a, b])?;
    if creases(knots, degree, count, [a, b]).next().is_some() {
        return Err(Error::new(
            "NURBS_CHORD_CELL_CROSSES_KINK",
            "Chord cell crosses an interior knot without C1 continuity",
        ));
    }
    Ok(pieces)
}

/// Distinct knots strictly inside `[a, b]` that do not ensure `C¹`, with their multiplicity.
fn creases(
    knots: &[f64],
    degree: usize,
    count: usize,
    [a, b]: [f64; 2],
) -> impl Iterator<Item = (f64, usize)> {
    (degree + 1..count)
        .map(|i| knots[i])
        .filter(move |&k| a < k && k < b)
        .scan(f64::NAN, |last, k| Some((std::mem::replace(last, k) != k).then_some(k)))
        .flatten()
        .map(|k| (k, knots.iter().filter(|&&x| x == k).count()))
        .filter(move |&(_, multiplicity)| multiplicity + 1 > degree)
}

fn any_pieces(knots: &[f64], degree: usize, count: usize, [a, b]: [f64; 2]) -> Result<Vec<KnotPiece>> {
    check(a < b && a >= knots[degree] && b <= knots[count], "Chord cell must lie inside the surface domain")?;
    Ok((degree..count)
        .filter(|&k| knots[k] < knots[k + 1])
        .filter_map(|k| {
            let lo = a.max(knots[k]);
            let hi = b.min(knots[k + 1]);
            (lo < hi).then_some((k, [lo, hi]))
        })
        .collect())
}

/// Upper bound on `|S(x) - Σ λ_i S(p_i)|` for every parameter triangle whose
/// vertices lie in `domain`, including triangles degenerate in 3D.
pub fn cell_flatness(s: &Surface, domain: [[f64; 2]; 2]) -> Result<f64> {
    let pu = pieces(&s.knots_u, s.degree_u, s.control_points.len(), domain[0])?;
    let pv = pieces(&s.knots_v, s.degree_v, s.control_points[0].len(), domain[1])?;
    let width = [domain[0][1] - domain[0][0], domain[1][1] - domain[1][0]];
    let (mut uu, mut uv, mut vv) = (0f64, 0f64, 0f64);
    for &(ku, du) in &pu {
        for &(kv, dv) in &pv {
            let j = jets::calculate(s, [ku, kv], [du, dv], None)?;
            // Jets are derivatives in the unit coordinates of the piece.
            let su = I::point(width[0]).div(I::point(du[1] - du[0]))?;
            let sv = I::point(width[1]).div(I::point(dv[1] - dv[0]))?;
            let m = |v: [I; 3], f: I| -> Result<f64> { Ok(norm(v)?.mul(f)?.hi) };
            uu = uu.max(m(j[2][0], su.mul(su)?)?);
            uv = uv.max(m(j[1][1], su.mul(sv)?)?);
            vv = vv.max(m(j[0][2], sv.mul(sv)?)?);
        }
    }
    let bound = ((uu + 2. * uv + vv) / 2.).next_up().next_up();
    check(bound.is_finite(), "Chord cell bound is not finite")?;
    Ok(bound)
}

/// Enclose the interpolation error of every parameter triangle in `domain`.
///
/// In unit rectangle coordinates the weighted variance of each coordinate
/// of the triangle vertices is at most 1/4. Cauchy–Schwarz bounds the
/// weighted absolute mixed product by 1/4 as well. Applying these bounds
/// to the integral Taylor remainder gives (M_uu + 2 M_uv + M_vv)/8,
/// where each M is an upper bound on the corresponding second jet norm.
/// The reference vertices are exact surface points in the same chart.
/// A cell crossing a knot must have at least C¹ continuity in that axis.
pub fn cell_interpolation_error(
    s: &Surface,
    domain: [[f64; 2]; 2],
    max_cells: usize,
) -> Result<f64> {
    s.validate()?;
    check_chord_budget(max_cells)?;
    let u = pieces(&s.knots_u, s.degree_u, s.control_points.len(), domain[0])?;
    let v = pieces(&s.knots_v, s.degree_v, s.control_points[0].len(), domain[1])?;
    if u.len() * v.len() > max_cells {
        return Err(crate::resource("Chord knot rectangles exceed the work budget"));
    }
    interpolation_bound(s, domain, &u, &v)
}

fn check_chord_budget(max_cells: usize) -> Result<()> {
    check((1..=4096).contains(&max_cells), "Chord cell budget must be 1..4096")
}

fn interpolation_bound(
    s: &Surface,
    domain: [[f64; 2]; 2],
    u: &[KnotPiece],
    v: &[KnotPiece],
) -> Result<f64> {
    let width = |d: [f64; 2]| I::point(d[1]).sub(I::point(d[0]));
    let [u_width, v_width] = [width(domain[0])?, width(domain[1])?];
    let mut maxima = [0f64; 3];
    for &(ku, du) in u {
        for &(kv, dv) in v {
            let j = jets::calculate(s, [ku, kv], [du, dv], None)?;
            let su = u_width.div(width(du)?)?;
            let sv = v_width.div(width(dv)?)?;
            for (maximum, (jet, scale)) in maxima.iter_mut().zip([
                (j[2][0], su.mul(su)?),
                (j[1][1], su.mul(sv)?),
                (j[0][2], sv.mul(sv)?),
            ]) {
                *maximum = maximum.max(norm(jet)?.mul(scale)?.hi);
            }
        }
    }
    let [uu, uv, vv] = maxima.map(I::point);
    Ok(uu.add(uv.mul(I::point(2.))?)?.add(vv)?.mul(I::point(0.125))?.hi)
}

/// Upper bounds for the parameter-matched deviation of a stored triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriangleInterpolationError {
    /// Error of the triangle through the exact surface samples.
    pub interpolation: f64,
    /// Maximum displacement of a stored vertex from its exact sample.
    pub vertex_displacement: f64,
    /// Outward-rounded sum of both error bounds.
    pub total: f64,
}

/// Bound the deviation from the exact surface over the parameter triangle to
/// the stored triangle at matching barycentric coordinates. The UV triangle
/// must have a bounding rectangle of positive width in both axes. The
/// result concerns this correspondence and does not certify mesh topology.
pub fn triangle_interpolation_error(
    s: &Surface,
    uv: [[f64; 2]; 3],
    vertices: [[f64; 3]; 3],
    max_cells: usize,
) -> Result<TriangleInterpolationError> {
    check(
        uv.iter()
            .flatten()
            .chain(vertices.iter().flatten())
            .all(|x| x.is_finite()),
        "Triangle parameters and vertices must be finite",
    )?;
    let domain = std::array::from_fn(|axis| {
        let [a, b, c] = uv.map(|p| p[axis]);
        [a.min(b).min(c), a.max(b).max(c)]
    });
    let interpolation = cell_interpolation_error(s, domain, max_cells)?;
    let mut vertex_displacement = 0f64;
    for (uv, point) in uv.into_iter().zip(vertices) {
        vertex_displacement = vertex_displacement.max(point_distance(s, uv, point)?);
    }
    let total = combine_errors(interpolation, vertex_displacement)?;
    Ok(TriangleInterpolationError {
        interpolation,
        vertex_displacement,
        total,
    })
}

/// Bounds over one parameter rectangle, which may cross creases of the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellBounds {
    /// Interpolation error of every parameter triangle inside the rectangle.
    pub interpolation: f64,
    /// Suprema of `|S_u|` and `|S_v|` per unit of the parameter.
    pub derivative: [f64; 2],
}

/// [`cell_interpolation_error`] without the `C¹` admission, together with the
/// first derivative bounds.
///
/// Along a segment that crosses a crease `u = k` Taylor's formula gains the
/// term `(1-t) J |d_u|`, where `J` is the jump of `S_u` and `t` the crossing.
/// Its weighted sum over the vertices across the crease is `J` times the chord
/// error of `max(u - k, 0)`, at most `J (k-a)(b-k)/(b-a)` on `[a, b]`. A crease
/// that is smooth in space with equal speeds therefore costs nothing, and a
/// real one costs what the mesh really cuts off. A discontinuity still refuses.
///
/// The suprema are taken over about `parts` pieces per axis, which tightens
/// the enclosures of a wide rectangle.
pub fn creased_cell_bounds(s: &Surface, domain: [[f64; 2]; 2], parts: usize) -> Result<CellBounds> {
    check((1..=64).contains(&parts), "Chord cell pieces must be 1..64 per axis")?;
    let count = parts as f64;
    let axes = [
        (&s.knots_u, s.degree_u, s.control_points.len()),
        (&s.knots_v, s.degree_v, s.control_points[0].len()),
    ];
    let width = |d: [f64; 2]| I::point(d[1]).sub(I::point(d[0]));
    let cell = [width(domain[0])?, width(domain[1])?];
    let mut pieces = [vec![], vec![]];
    for axis in 0..2 {
        let (knots, degree, poles) = axes[axis];
        let [a, b] = domain[axis];
        // Rounding dominates the jets of a sliver next to a knot: enclose a wider part of its span.
        let least = (b - a) / 8.;
        pieces[axis] = any_pieces(knots, degree, poles, domain[axis])?
            .into_iter()
            .flat_map(|(k, [lo, hi])| {
                let (first, last) = (knots[k], knots[k + 1]);
                let hi = if hi - lo < least { (lo + least).min(last) } else { hi };
                let lo = if hi - lo < least { (hi - least).max(first) } else { lo };
                let steps = ((hi - lo) / (b - a) * count).ceil().max(1.) as usize;
                let at = move |i: usize| if i == steps { hi } else { lo + (hi - lo) * i as f64 / steps as f64 };
                (0..steps).map(move |i| (k, [at(i), at(i + 1)]))
            })
            .filter(|(_, [lo, hi])| lo < hi)
            .collect();
        check(
            creases(knots, degree, poles, domain[axis]).all(|(_, m)| m <= degree),
            "Chord cell crosses a discontinuity of the surface",
        )?;
    }
    let (mut first, mut second) = ([0f64; 2], [0f64; 3]);
    for &(ku, du) in &pieces[0] {
        for &(kv, dv) in &pieces[1] {
            let net = jets::original_span_net(s, [ku, kv], [du, dv])?;
            let origin = &s.control_points[ku - s.degree_u][kv - s.degree_v];
            let j = jets::jets_second_order(net, origin, [None; 2])?;
            let (wu, wv) = (width(du)?, width(dv)?);
            let (su, sv) = (cell[0].div(wu)?, cell[1].div(wv)?);
            first[0] = first[0].max(norm(j[1][0])?.div(wu)?.hi);
            first[1] = first[1].max(norm(j[0][1])?.div(wv)?.hi);
            for (maximum, (jet, scale)) in second.iter_mut().zip([
                (j[2][0], su.mul(su)?),
                (j[1][1], su.mul(sv)?),
                (j[0][2], sv.mul(sv)?),
            ]) {
                *maximum = maximum.max(norm(jet)?.mul(scale)?.hi);
            }
        }
    }
    let [uu, uv, vv] = second.map(I::point);
    let mut error = uu.add(uv.mul(I::point(2.))?)?.add(vv)?.mul(I::point(0.125))?;
    for axis in 0..2 {
        let (knots, degree, count) = axes[axis];
        let [a, b] = domain[axis];
        for (k, _) in creases(knots, degree, count, domain[axis]) {
            let jump = crease_jump(s, axis, k, &pieces)?;
            let share = width([a, k])?.mul(width([k, b])?)?.div(cell[axis])?;
            error = error.add(I::point(jump).mul(share)?)?;
        }
    }
    check(
        error.hi.is_finite() && first.iter().all(|d| d.is_finite()),
        "Chord cell bound is not finite",
    )?;
    Ok(CellBounds { interpolation: error.hi, derivative: first })
}

/// Largest jump of the first derivative across the crease `k` of one axis.
fn crease_jump(s: &Surface, axis: usize, k: f64, parts: &[Vec<KnotPiece>; 2]) -> Result<f64> {
    let missing = || Error::new("NURBS_INPUT_INVALID", "Crease has no adjacent knot spans");
    let before = parts[axis].iter().find(|(_, d)| d[1] == k).ok_or_else(missing)?;
    let after = parts[axis].iter().find(|(_, d)| d[0] == k).ok_or_else(missing)?;
    let mut jump = 0f64;
    for &(across, range) in &parts[1 - axis] {
        let side = |&(span, d): &KnotPiece, end: usize| -> Result<[I; 3]> {
            let order = |along, other| if axis == 0 { [along, other] } else { [other, along] };
            let [ku, kv] = order(span, across);
            let domain = if axis == 0 { [d, range] } else { [range, d] };
            let corner = if axis == 0 { [Some(end), None] } else { [None, Some(end)] };
            let net = jets::original_span_net(s, [ku, kv], domain)?;
            let origin = &s.control_points[ku - s.degree_u][kv - s.degree_v];
            let j = jets::jets_second_order(net, origin, corner)?;
            let unit = I::point(d[1]).sub(I::point(d[0]))?;
            let jet = if axis == 0 { j[1][0] } else { j[0][1] };
            Ok([jet[0].div(unit)?, jet[1].div(unit)?, jet[2].div(unit)?])
        };
        let (left, right) = (side(before, 1)?, side(after, 0)?);
        let step = [right[0].sub(left[0])?, right[1].sub(left[1])?, right[2].sub(left[2])?];
        jump = jump.max(norm(step)?.hi);
    }
    Ok(jump)
}

fn combine_errors(interpolation: f64, displacement: f64) -> Result<f64> {
    Ok(I::point(interpolation).add(I::point(displacement))?.hi)
}

/// Maximum certified deviation over the complete rectangular mesh grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridInterpolationError {
    pub upper: f64,
    /// Indices of the lower U and V lines of the cell with the largest bound.
    pub worst_cell: [usize; 2],
    pub knot_rectangles: usize,
}

/// Certify a retained UV grid across its entire rectangular domain.
///
/// Vertices are in U-major order, with V varying fastest. The four corners
/// in each cell are covered for either choice of diagonal. Grid lines must
/// increase strictly and may coincide with a kink. A single cell cannot
/// cross a kink. All vertex and knot-rectangle checks share this call, so
/// an invalid cell cannot leave a partially certified result.
pub fn grid_interpolation_error(
    s: &Surface,
    u: &[f64],
    v: &[f64],
    vertices: &[[f64; 3]],
    max_cells: usize,
) -> Result<GridInterpolationError> {
    s.validate()?;
    check_chord_budget(max_cells)?;
    check(u.len() >= 2 && v.len() >= 2, "Chord grid needs two lines per axis")?;
    let grid_cells = (u.len() - 1).checked_mul(v.len() - 1);
    if grid_cells.is_none_or(|count| count > max_cells) {
        return Err(crate::resource("Chord grid exceeds the cell budget"));
    }
    check(
        u.len().checked_mul(v.len()) == Some(vertices.len())
            && vertices.iter().flatten().all(|value| value.is_finite()),
        "Chord grid needs one finite point per UV vertex",
    )?;
    let axis_pieces = |grid: &[f64], knots: &[f64], degree, count| {
        grid.windows(2)
            .map(|pair| pieces(knots, degree, count, [pair[0], pair[1]]))
            .collect::<Result<Vec<_>>>()
    };
    let u_pieces = axis_pieces(u, &s.knots_u, s.degree_u, s.control_points.len())?;
    let v_pieces = axis_pieces(v, &s.knots_v, s.degree_v, s.control_points[0].len())?;
    let total = |axis: &[Vec<KnotPiece>]| axis.iter().map(Vec::len).sum::<usize>();
    let knot_rectangles = total(&u_pieces) * total(&v_pieces);
    if knot_rectangles > max_cells {
        return Err(crate::resource("Chord knot rectangles exceed the work budget"));
    }

    let mut shift = Vec::with_capacity(vertices.len());
    for (&u, row) in u.iter().zip(vertices.chunks_exact(v.len())) {
        for (&v, &vertex) in v.iter().zip(row) {
            shift.push(point_distance(s, [u, v], vertex)?);
        }
    }

    let mut upper = 0f64;
    let mut worst_cell = [0, 0];
    for (i, up) in u_pieces.iter().enumerate() {
        for (j, vp) in v_pieces.iter().enumerate() {
            let domain = [[u[i], u[i + 1]], [v[j], v[j + 1]]];
            let interpolation = interpolation_bound(s, domain, up, vp)?;
            let a = i * v.len() + j;
            let b = a + v.len();
            let displacement = shift[a].max(shift[a + 1]).max(shift[b]).max(shift[b + 1]);
            let cell = combine_errors(interpolation, displacement)?;
            if cell > upper {
                upper = cell;
                worst_cell = [i, j];
            }
        }
    }
    Ok(GridInterpolationError { upper, worst_cell, knot_rectangles })
}

/// Upper bound on `|S(uv) - q|`, evaluated with interval jets.
pub fn point_distance(s: &Surface, uv: [f64; 2], q: [f64; 3]) -> Result<f64> {
    let locate = |knots: &[f64], degree: usize, count: usize, t: f64| -> Result<(usize, [f64; 2], usize)> {
        check(t >= knots[degree] && t <= knots[count], "Point lies outside the surface domain")?;
        let k = (degree..count)
            .filter(|&k| knots[k] < knots[k + 1] && knots[k] <= t && t <= knots[k + 1])
            .last()
            .ok_or_else(|| Error::new("NURBS_INPUT_INVALID", "Surface has no active knot span"))?;
        Ok(if t > knots[k] { (k, [knots[k], t], 1) } else { (k, [t, knots[k + 1]], 0) })
    };
    let (ku, du, cu) = locate(&s.knots_u, s.degree_u, s.control_points.len(), uv[0])?;
    let (kv, dv, cv) = locate(&s.knots_v, s.degree_v, s.control_points[0].len(), uv[1])?;
    let j = jets::calculate(s, [ku, kv], [du, dv], Some([cu, cv]))?;
    let origin = &s.control_points[ku - s.degree_u][kv - s.degree_v];
    let exact: Vec<I> = (0..3).map(|a| j[0][0][a].add(I::point(origin[a]))).collect::<Result<_>>()?;
    let vertex: Vec<I> = q.iter().map(|&x| I::point(x)).collect();
    let d = box_distance(&exact, &vertex)?.1;
    check(d.is_finite(), "Point distance bound is not finite")?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_circle_cylinder_cells_bound_sampled_chords() {
        let s = crate::primitives::cylinder([0.; 3], 2., 3.).unwrap();
        let [u0, u1] = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
        let [v0, v1] = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
        let n = 16;
        for i in 0..n {
            let a = u0 + (u1 - u0) * i as f64 / n as f64;
            let b = u0 + (u1 - u0) * (i + 1) as f64 / n as f64;
            let Ok(bound) = cell_flatness(&s, [[a, b], [v0, v1]]) else { continue };
            let pa = s.evaluate(a, v0).unwrap().point;
            let pb = s.evaluate(b, v0).unwrap().point;
            for k in 0..=20 {
                let t = k as f64 / 20.;
                let p = s.evaluate(a + (b - a) * t, v0).unwrap().point;
                let chord: Vec<f64> = (0..3).map(|c| pa[c] + (pb[c] - pa[c]) * t).collect();
                let d = (0..3).map(|c| (p[c] - chord[c]).powi(2)).sum::<f64>().sqrt();
                assert!(d <= bound, "{d} > {bound}");
            }
            assert!(point_distance(&s, [a, v0], [pa[0], pa[1], pa[2]]).unwrap() < 1e-12);
        }
    }
}
