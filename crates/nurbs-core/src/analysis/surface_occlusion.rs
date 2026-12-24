//! Uniform orthographic curve/surface ray coverage. All decisions enclose the
//! original rational charts; display triangles and point sampling are unused.
use crate::{
    Result, check, curve::Curve, distance_bounds::Interval as I, surface::Surface,
    surface_measure::jets,
};

pub type Rectangle = [[f64; 2]; 2];
#[derive(Debug)]
pub struct Report {
    /// For every point of the complete curve span, a surface point exists in
    /// each listed UV box with identical XY and strictly greater Z.
    pub covers: Vec<Rectangle>,
    /// Cells which may still occlude. A caller may exclude them using trims;
    /// otherwise it must refine the curve or explicitly retain uncertainty.
    pub unresolved: Vec<Rectangle>,
    pub cells: usize,
    pub budget_exhausted: bool,
}
fn bounds(c: &Curve) -> [I; 3] {
    std::array::from_fn(|k| I {
        lo: c
            .control_points
            .iter()
            .map(|p| p[k])
            .fold(f64::INFINITY, f64::min),
        hi: c
            .control_points
            .iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max),
    })
}
/// Jets of the surface in the drawing frame. The shared kernel keeps positions relative to the first control
/// point of the span; a query is absolute, so that point has to be added back.
fn first_jets(s: &Surface, span: [usize; 2], uv: Rectangle) -> Result<jets::FirstJets> {
    let mut j = jets::calculate_first_stable(s, span, uv)?;
    let origin = &s.control_points[span[0] - s.degree_u][span[1] - s.degree_v];
    for k in 0..3 {
        j[0][k] = j[0][k].add(I::point(origin[k]))?;
    }
    Ok(j)
}
fn absolute(a: I) -> f64 {
    a.lo.abs().max(a.hi.abs())
}
/// Parametric Krawczyk inclusion: the XY right-hand side ranges over the
/// complete curve hull. Strict inclusion and contraction establish a root for
/// EVERY right-hand side, not merely for the curve midpoint.
fn uniform_root(
    s: &Surface,
    span: [usize; 2],
    uv: Rectangle,
    target: [I; 3],
    j: jets::FirstJets,
) -> Result<Option<Rectangle>> {
    let midpoint = uv.map(|d| d[0] * 0.5 + d[1] * 0.5);
    let center = first_jets(s, span, midpoint.map(|t| [t, t]))?;
    let matrix: [[f64; 2]; 2] = std::array::from_fn(|k| {
        std::array::from_fn(|axis| {
            let v = center[axis + 1][k];
            v.lo * 0.5 + v.hi * 0.5
        })
    });
    let determinant = matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0];
    if !determinant.is_finite() || determinant == 0. {
        return Ok(None);
    }
    let inverse = [
        [matrix[1][1] / determinant, -matrix[0][1] / determinant],
        [-matrix[1][0] / determinant, matrix[0][0] / determinant],
    ];
    if inverse.iter().flatten().any(|v| !v.is_finite()) {
        return Ok(None);
    }
    let mut result = uv;
    for i in 0..2 {
        let mut value = I::point(midpoint[i]);
        for k in 0..2 {
            value = value.sub(I::point(inverse[i][k]).mul(center[0][k].sub(target[k])?)?)?;
        }
        let mut contraction = I::point(0.);
        for axis in 0..2 {
            let mut coefficient = I::point(if axis == i { 1. } else { 0. });
            for k in 0..2 {
                coefficient = coefficient.sub(I::point(inverse[i][k]).mul(j[axis + 1][k])?)?;
            }
            contraction = contraction.add(I::point(absolute(coefficient)))?;
            value = value.add(
                coefficient
                    .mul(I::new(uv[axis][0], uv[axis][1])?.sub(I::point(midpoint[axis]))?)?,
            )?;
        }
        if contraction.hi >= 1. || value.lo <= uv[i][0] || value.hi >= uv[i][1] {
            return Ok(None);
        }
        result[i] = [value.lo, value.hi];
    }
    Ok(Some(result))
}
/// Full-multiplicity knot boundaries are exact retained control rows/columns.
/// When one projected coordinate is constant on that entire row, the remaining
/// coordinate is a one-dimensional uniform root problem. This handles chart
/// seams without perturbing a ray off its authored drawing coordinate.
fn boundary_cover(
    s: &Surface,
    span: [usize; 2],
    uv: Rectangle,
    target: [I; 3],
) -> Result<Option<Rectangle>> {
    for fixed in 0..2 {
        let degree = if fixed == 0 { s.degree_u } else { s.degree_v };
        let knots = if fixed == 0 { &s.knots_u } else { &s.knots_v };
        let free = 1 - fixed;
        for (parameter, index) in [
            (knots[span[fixed]], span[fixed] - degree),
            (knots[span[fixed] + 1], span[fixed]),
        ] {
            if parameter < uv[fixed][0]
                || parameter > uv[fixed][1]
                || knots.iter().filter(|t| **t == parameter).count() < degree
            {
                continue;
            }
            for coordinate in 0..2 {
                if target[coordinate].lo != target[coordinate].hi {
                    continue;
                }
                let matches_coord = if fixed == 0 {
                    s.control_points[index]
                        .iter()
                        .all(|p| p[coordinate] == target[coordinate].lo)
                } else {
                    s.control_points
                        .iter()
                        .all(|r| r[index][coordinate] == target[coordinate].lo)
                };
                if !matches_coord {
                    continue;
                }
                let remaining = 1 - coordinate;
                let mid = uv[free][0] * 0.5 + uv[free][1] * 0.5;
                let mut domain = uv;
                domain[fixed] = [parameter, parameter];
                let jet = first_jets(s, span, domain)?;
                let mut center_domain = domain;
                center_domain[free] = [mid, mid];
                let center = first_jets(s, span, center_domain)?;
                let derivative = center[free + 1][remaining];
                let approximate = derivative.lo * 0.5 + derivative.hi * 0.5;
                if approximate == 0. || !approximate.is_finite() {
                    continue;
                }
                let inverse = 1. / approximate;
                if !inverse.is_finite() {
                    continue;
                }
                let contraction =
                    I::point(1.).sub(I::point(inverse).mul(jet[free + 1][remaining])?)?;
                if absolute(contraction) >= 1. {
                    continue;
                }
                let root = I::point(mid)
                    .sub(I::point(inverse).mul(center[0][remaining].sub(target[remaining])?)?)?
                    .add(contraction.mul(I::new(uv[free][0], uv[free][1])?.sub(I::point(mid))?)?)?;
                if root.lo <= uv[free][0] || root.hi >= uv[free][1] {
                    continue;
                }
                domain[free] = [root.lo, root.hi];
                if first_jets(s, span, domain)?[0][2]
                    .sub(target[2])?
                    .lo
                    > 0.
                {
                    return Ok(Some(domain));
                }
            }
        }
    }
    Ok(None)
}
/// A sufficient closed-rectangle cover for rational extrusion charts. One
/// paper coordinate depends only on the nonlinear parameter; the other is
/// affine in the extrusion parameter. Endpoint bracketing supplies existence
/// even on a chart seam. No absence/visibility conclusion follows from None.
pub fn extrusion_cover(
    s: &Surface,
    c: &Curve,
    tolerance: f64,
    max_spans: usize,
) -> Result<Option<Rectangle>> {
    s.validate()?;
    c.validate()?;
    check(
        s.control_points.iter().flatten().all(|p| p.len() == 3)
            && c.control_points.iter().all(|p| p.len() == 3)
            && c.control_points.len() == c.degree + 1
            && !c.periodic
            && c.knots[..=c.degree].iter().all(|t| *t == c.domain()[0])
            && c.knots[c.degree + 1..].iter().all(|t| *t == c.domain()[1])
            && tolerance.is_finite()
            && tolerance > 0.
            && (1..=4096).contains(&max_spans),
        "Invalid extrusion coverage request",
    )?;
    let target = bounds(c);
    for free in 0..2 {
        let nonlinear = 1 - free;
        let degrees = [s.degree_u, s.degree_v];
        let counts = [s.control_points.len(), s.control_points[0].len()];
        let knots = [&s.knots_u, &s.knots_v];
        if degrees[free] != 1 || counts[free] != 2 {
            continue;
        }
        let spans: Vec<_> = (degrees[nonlinear]..counts[nonlinear])
            .filter(|i| knots[nonlinear][*i] < knots[nonlinear][*i + 1])
            .collect();
        if spans.len() > max_spans {
            continue;
        }
        let point = |i: usize, j: usize| {
            if free == 1 {
                &s.control_points[i][j]
            } else {
                &s.control_points[j][i]
            }
        };
        let weight = |i: usize, j: usize| {
            if free == 1 {
                s.weights[i][j]
            } else {
                s.weights[j][i]
            }
        };
        for span in spans {
            let first = span - degrees[nonlinear];
            let last = span;
            let ends = [knots[nonlinear][span], knots[nonlinear][span + 1]];
            if ends
                .iter()
                .any(|t| knots[nonlinear].iter().filter(|q| **q == *t).count() < degrees[nonlinear])
                || !(first..=last).all(|i| weight(i, 0) == weight(i, 1))
            {
                continue;
            }
            let minimum_z = (first..=last)
                .flat_map(|i| [point(i, 0)[2], point(i, 1)[2]])
                .fold(f64::INFINITY, f64::min);
            if I::point(minimum_z).sub(target[2])?.lo <= tolerance {
                continue;
            }
            for coordinate in 0..2 {
                let other = 1 - coordinate;
                if !(first..=last).all(|i| {
                    point(i, 0)[coordinate] == point(i, 1)[coordinate]
                        && point(i, 0)[other] == point(first, 0)[other]
                        && point(i, 1)[other] == point(first, 1)[other]
                }) {
                    continue;
                }
                let x = [point(first, 0)[coordinate], point(last, 0)[coordinate]];
                let y = [point(first, 0)[other], point(first, 1)[other]];
                if x[0] == x[1]
                    || y[0] == y[1]
                    || target[coordinate].lo < x[0].min(x[1])
                    || target[coordinate].hi > x[0].max(x[1])
                    || target[other].lo < y[0].min(y[1])
                    || target[other].hi > y[0].max(y[1])
                {
                    continue;
                }
                let free_domain = [knots[free][1], knots[free][2]];
                let normalized = target[other]
                    .sub(I::point(y[0]))?
                    .div_signed(I::point(y[1]).sub(I::point(y[0]))?)?;
                let parameters = I::point(free_domain[0])
                    .add(normalized.mul(I::point(free_domain[1]).sub(I::point(free_domain[0]))?)?)?
                    .intersect(free_domain[0], free_domain[1])?;
                let mut cover = [[0.; 2]; 2];
                cover[nonlinear] = ends;
                cover[free] = [parameters.lo, parameters.hi];
                return Ok(Some(cover));
            }
        }
    }
    Ok(None)
}
/// Coordinates must already be in the chosen drawing frame: XY on paper,
/// positive Z toward the viewer. The curve must be one positive-weight,
/// clamped Bézier span so its original controls enclose the complete image.
pub fn inspect(s: &Surface, c: &Curve, tolerance_mm: f64, max_cells: usize) -> Result<Report> {
    s.validate()?;
    c.validate()?;
    check(
        s.control_points.iter().flatten().all(|p| p.len() == 3)
            && c.control_points.iter().all(|p| p.len() == 3)
            && c.control_points.len() == c.degree + 1
            && !c.periodic
            && c.knots[..=c.degree].iter().all(|t| *t == c.domain()[0])
            && c.knots[c.degree + 1..].iter().all(|t| *t == c.domain()[1])
            && tolerance_mm.is_finite()
            && tolerance_mm > 0.
            && (1..=100000).contains(&max_cells),
        "Surface occlusion requires a 3D clamped curve, positive tolerance and 1..100000 cells",
    )?;
    let target = bounds(c);
    let mut pending = Vec::new();
    for u in s.degree_u..s.control_points.len() {
        for v in s.degree_v..s.control_points[0].len() {
            if s.knots_u[u] < s.knots_u[u + 1] && s.knots_v[v] < s.knots_v[v + 1] {
                pending.push((
                    [u, v],
                    [
                        [s.knots_u[u], s.knots_u[u + 1]],
                        [s.knots_v[v], s.knots_v[v + 1]],
                    ],
                    0usize,
                ));
            }
        }
    }
    check(
        pending.len() <= 4096,
        "Surface occlusion exceeds 4096 original knot rectangles",
    )?;
    let mut result = Report {
        covers: Vec::new(),
        unresolved: Vec::new(),
        cells: 0,
        budget_exhausted: false,
    };
    while let Some((span, uv, depth)) = pending.pop() {
        if result.cells == max_cells {
            result.budget_exhausted = true;
            result.unresolved.push(uv);
            result
                .unresolved
                .extend(pending.into_iter().map(|(_, uv, _)| uv));
            break;
        }
        result.cells += 1;
        let j = first_jets(s, span, uv)?;
        if (0..2).any(|k| j[0][k].hi < target[k].lo || target[k].hi < j[0][k].lo)
            || j[0][2].sub(target[2])?.hi <= tolerance_mm
        {
            continue;
        }
        if let Some(root) = boundary_cover(s, span, uv, target)? {
            if first_jets(s, span, root)?[0][2]
                .sub(target[2])?
                .lo
                > tolerance_mm
            {
                result.covers.push(root);
                // The boundary root proves coverage, but does not exclude other
                // roots of this cell or the unvisited charts. Preserve them for
                // callers whose UV trims exclude this particular cover.
                result.unresolved.push(uv);
                result
                    .unresolved
                    .extend(pending.into_iter().map(|(_, uv, _)| uv));
                break;
            }
        }
        if let Some(root) = uniform_root(s, span, uv, target, j)? {
            let z = first_jets(s, span, root)?[0][2];
            let gap = z.sub(target[2])?;
            if gap.lo > tolerance_mm {
                result.covers.push(root);
            } else if gap.hi > tolerance_mm {
                result.unresolved.push(root);
            }
            continue;
        }
        // Overlapping proof boxes avoid treating artificial subdivision seams
        // as geometric boundaries. The enlarged box remains inside the original
        // knot rectangle, and inclusion is checked again with its own jets.
        let knots = [&s.knots_u, &s.knots_v];
        let expanded: Rectangle = std::array::from_fn(|axis| {
            let margin = (uv[axis][1] - uv[axis][0]) * 0.25;
            [
                (uv[axis][0] - margin).max(knots[axis][span[axis]]),
                (uv[axis][1] + margin).min(knots[axis][span[axis] + 1]),
            ]
        });
        if expanded != uv && result.cells < max_cells {
            result.cells += 1;
            let jet = first_jets(s, span, expanded)?;
            if let Some(root) = uniform_root(s, span, expanded, target, jet)? {
                let gap = first_jets(s, span, root)?[0][2].sub(target[2])?;
                if gap.lo > tolerance_mm {
                    result.covers.push(root);
                    continue;
                } else if gap.hi <= tolerance_mm {
                    continue;
                }
            }
        }
        let axis = usize::from(
            (uv[1][1] - uv[1][0]) / (s.knots_v[span[1] + 1] - s.knots_v[span[1]])
                > (uv[0][1] - uv[0][0]) / (s.knots_u[span[0] + 1] - s.knots_u[span[0]]),
        );
        let mid = uv[axis][0] * 0.5 + uv[axis][1] * 0.5;
        if depth == 24 || mid <= uv[axis][0] || mid >= uv[axis][1] {
            result.unresolved.push(uv);
            continue;
        }
        let mut left = uv;
        let mut right = uv;
        left[axis][1] = mid;
        right[axis][0] = mid;
        pending.push((span, right, depth + 1));
        pending.push((span, left, depth + 1));
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn arch() -> Surface {
        Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![0.5, 0., 3.], vec![0.5, 1., 3.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 3],
            periodic_u: false,
            periodic_v: false,
        }
    }
    #[test]
    fn rational_extrusion_cover_includes_closed_chart_seams_without_a_false_absence_claim() {
        let mut surface = arch();
        surface.weights[1] = vec![0.7; 2];
        let span = Curve::from_polyline(vec![vec![0., 0., -1.], vec![0.5, 1., -1.]]).unwrap();
        let cover = extrusion_cover(&surface, &span, 1e-6, 64).unwrap().unwrap();
        assert_eq!(cover, [[0., 1.], [0., 1.]]);
        let outside = Curve::from_polyline(vec![vec![-1., 0., -1.], vec![2., 1., -1.]]).unwrap();
        assert!(
            extrusion_cover(&surface, &outside, 1e-6, 64)
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn exact_knot_boundary_cover_preserves_the_authored_ray_coordinate() {
        let surface = arch();
        let ray_span =
            Curve::from_polyline(vec![vec![0., 0.25, -1.], vec![0., 0.75, -1.]]).unwrap();
        let report = inspect(&surface, &ray_span, 1e-6, 128).unwrap();
        assert!(
            report
                .covers
                .iter()
                .any(|uv| uv[0] == [0., 0.] && uv[1][0] < 0.25 && uv[1][1] > 0.75)
        );
        // The boundary cover does not assert all other charts were excluded.
        assert!(!report.unresolved.is_empty());
    }
    #[test]
    fn curved_chart_covers_entire_span_and_excludes_front_or_outside() {
        let surface = arch();
        let behind = Curve::from_polyline(vec![vec![0.4, 0.4, -1.], vec![0.6, 0.6, -1.]]).unwrap();
        let report = inspect(&surface, &behind, 1e-6, 4096).unwrap();
        assert!(!report.covers.is_empty());
        for points in [
            vec![vec![0.4, 0.4, 5.], vec![0.6, 0.6, 5.]],
            vec![vec![2., 0.4, -1.], vec![3., 0.6, -1.]],
        ] {
            let report =
                inspect(&surface, &Curve::from_polyline(points).unwrap(), 1e-6, 4096).unwrap();
            assert!(report.covers.is_empty());
            assert!(report.unresolved.is_empty());
        }
    }
    #[test]
    fn rational_chart_and_work_exhaustion_never_report_false_visibility() {
        let mut surface = arch();
        surface.weights[1] = vec![0.7; 2];
        let behind =
            Curve::from_polyline(vec![vec![0.45, 0.45, -1.], vec![0.46, 0.46, -1.]]).unwrap();
        assert!(
            !inspect(&surface, &behind, 1e-6, 4096)
                .unwrap()
                .covers
                .is_empty()
        );
        let wide = Curve::from_polyline(vec![vec![-1., 0.5, -1.], vec![2., 0.5, -1.]]).unwrap();
        let limited = inspect(&surface, &wide, 1e-6, 1).unwrap();
        assert!(limited.budget_exhausted);
        assert!(!limited.unresolved.is_empty());
        assert!(limited.covers.is_empty());
    }
    /// A quarter of a cylinder of radius 5 that leans on the sheet, away from the origin of its space.
    fn leaning() -> Surface {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let row = |a: [f64; 3], b: [f64; 3]| vec![a.to_vec(), b.to_vec()];
        Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                row([-4.191933217971018, 2.29006355423646, 1.4776010333066978], [-18.574699376097108, -24.03741330247472, 1.4776010333066978]),
                row([-2.8952163177098638, 1.5816638830012693, 6.2542834789347275], [-17.277982475835955, -24.745812973709914, 6.2542834789347275]),
                row([1.2967169002611538, -0.7083996712351905, 4.77668244562803], [-13.086049257864936, -27.035876527946375, 4.77668244562803]),
            ],
            weights: vec![vec![1.; 2], vec![half; 2], vec![1.; 2]],
            periodic_u: false,
            periodic_v: false,
        }
    }
    #[test]
    fn coverage_is_asked_at_absolute_places() {
        let surface = leaning();
        let ray = |at: [f64; 3]| Curve::from_polyline(vec![at.to_vec(), vec![at[0] + 1e-6, at[1], at[2]]]).unwrap();
        // Beside the wall nothing is above.
        let beside = inspect(&surface, &ray([-2.6999464514011366, -15.371575626202622, 0.]), 1e-5, 512).unwrap();
        assert!(beside.covers.is_empty() && beside.unresolved.is_empty(), "{beside:?}");
        // Below a point of the wall there is, and the proof names the place.
        let at = surface.evaluate(0.3, 0.6).unwrap().point;
        let below = inspect(&surface, &ray([at[0], at[1], at[2] - 1.]), 1e-5, 512).unwrap();
        assert!(below.covers.iter().any(|uv| uv[0][0] <= 0.3 && 0.3 <= uv[0][1] && uv[1][0] <= 0.6 && 0.6 <= uv[1][1]), "{below:?}");
        let above = inspect(&surface, &ray([at[0], at[1], at[2] + 1.]), 1e-5, 512).unwrap();
        assert!(above.covers.is_empty(), "{above:?}");
    }
}

#[path = "surface_occlusion_ball.rs"]
mod ball;
pub use ball::ball_silhouette_excludes;
