//! Signed contour area with exact rational bounds on the moving endpoints.
use super::{CircularRimEndpoint, RootedCircularRim};
use crate::face_domain::ExactPcurveSpan;
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
use std::collections::BTreeMap;

type Pole = [Q; 3];
type Bounds = [Q; 2];

fn width([a, b]: [f64; 2]) -> Q {
    Q::from_float(b).unwrap() - Q::from_float(a).unwrap()
}

fn hull(mut values: impl Iterator<Item = Q>) -> Bounds {
    let first = values.next().unwrap();
    values.fold([first.clone(), first], |[a, b], x| {
        [a.min(x.clone()), b.max(x)]
    })
}

fn product(a: &Bounds, b: &Bounds) -> Bounds {
    hull(a.iter().flat_map(|x| b.iter().map(move |y| x * y)))
}

// Accumulate on a shared dyadic grid. Rounding is exact and outward, so
// keeping rational denominator sizes bounded cannot narrow an enclosure.
fn outward([lo, hi]: Bounds) -> Bounds {
    let scale = Q::from_integer((1_u64 << 48).into());
    [
        (&lo * &scale).floor() / &scale,
        (&hi * &scale).ceil() / &scale,
    ]
}

// For homogeneous X,Y,W the integrand x dy - y dx is
// (X Y' - Y X') / W². The parameter here is local to this Bézier segment.
fn density(poles: &[Pole]) -> Option<Bounds> {
    let [x, y, w] = std::array::from_fn(|axis| hull(poles.iter().map(|p| p[axis].clone())));
    if !w[0].is_positive() || poles.len() < 2 {
        return None;
    }
    let degree = Q::from_integer((poles.len() - 1).into());
    let slope = |axis: usize| {
        hull(
            poles
                .windows(2)
                .map(|p| (&p[1][axis] - &p[0][axis]) * &degree),
        )
    };
    let [a, b] = product(&x, &slope(1));
    let [c, d] = product(&y, &slope(0));
    let inverse_square = w.map(|v| (&v * &v).recip());
    Some(product(
        &[a - d, b - c],
        &[inverse_square[1].clone(), inverse_square[0].clone()],
    ))
}

fn bisect(poles: &[Pole]) -> (Vec<Pole>, Vec<Pole>) {
    let two = Q::from_integer(2.into());
    let mut row = poles.to_vec();
    let mut left = Vec::with_capacity(poles.len());
    let mut right = Vec::with_capacity(poles.len());
    while !row.is_empty() {
        left.push(row[0].clone());
        right.push(row[row.len() - 1].clone());
        row = row
            .windows(2)
            .map(|p| std::array::from_fn(|i| (&p[0][i] + &p[1][i]) / &two))
            .collect();
    }
    right.reverse();
    (left, right)
}

fn area(poles: &[Pole], depth: usize) -> Option<Bounds> {
    if depth == 0 {
        return density(poles).map(outward);
    }
    let (left, right) = bisect(poles);
    let [a, b] = area(&left, depth - 1)?;
    let [c, d] = area(&right, depth - 1)?;
    Some([a + c, b + d])
}

fn lies_before_projection(poles: &[Pole], axis: &[Q; 2], threshold: &Q, depth: usize) -> bool {
    let before = |p: &Pole| &axis[0] * &p[0] + &axis[1] * &p[1] < threshold * &p[2];
    if poles.iter().all(before) {
        return true;
    }
    if depth == 0 || !before(&poles[0]) || !before(&poles[poles.len() - 1]) {
        return false;
    }
    let (left, right) = bisect(poles);
    lies_before_projection(&left, axis, threshold, depth - 1)
        && lies_before_projection(&right, axis, threshold, depth - 1)
}

impl RootedCircularRim {
    // A simple bounded region is contained in the convex hull of its outer
    // contour. The exact span supersets cover both algebraic endpoint limits.
    pub(super) fn excludes_planar_region(
        &self,
        face: usize,
        rectangle: [[f64; 2]; 2],
    ) -> crate::Result<bool> {
        if !self.model.faces[face].holes.is_empty()
            || !self
                .boundaries
                .iter()
                .any(|b| b.arcs.iter().any(|a| a.planar_face == face))
        {
            return Ok(false);
        }
        let axis = rectangle.map(|[a, b]| Q::from_float(a * 0.5 + b * 0.5).unwrap());
        let threshold = axis
            .iter()
            .zip(rectangle)
            .map(|(d, r)| d * Q::from_float(r[usize::from(d.is_negative())]).unwrap())
            .sum();
        let spans = self.enclosing_planar_spans(face, self.model.faces[face].outer)?;
        Ok(!spans.is_empty()
            && spans.iter().all(|(_, span)| {
                span.poles.iter().all(|p| p[2].is_positive())
                    && lies_before_projection(&span.poles, &axis, &threshold, 8)
            }))
    }

    /// Indices of regions whose simplicity and positive outer winding
    /// could not be established on the authored contours.
    pub fn audit_trim_winding(
        &self,
        tolerance_uv: f64,
        max_pairs: usize,
        max_cells: usize,
        max_domain_cells: usize,
    ) -> crate::Result<Vec<usize>> {
        let report = crate::face_domain::audit_trim_regions(
            &self.model,
            tolerance_uv,
            max_pairs,
            max_cells,
            max_domain_cells,
        )?;
        let rooted_faces: std::collections::BTreeSet<_> =
            super::circular_rim_rooted_boundaries(&self.model, &self.roots)?
                .into_iter()
                .flat_map(|boundary| boundary.arcs.into_iter().map(|arc| arc.planar_face))
                .collect();
        let cells_per_rooted_face = (max_cells - report.cells) / rooted_faces.len().max(1);
        let mut unresolved = Vec::new();
        for (face, entry) in report.faces.iter().enumerate() {
            if entry
                .as_ref()
                .is_some_and(|r| r.valid == Some(true) && r.winding.first() == Some(&Some(1)))
            {
                continue;
            }
            let f = &self.model.faces[face];
            if cells_per_rooted_face > 0
                && rooted_faces.contains(&face)
                && f.holes.is_empty()
                && report
                    .unsupported_active_faces
                    .iter()
                    .any(|(index, _)| *index == face)
                && self.inspect_planar_winding(face, f.outer, cells_per_rooted_face)? == Some(1)
            {
                continue;
            }
            unresolved.push(face);
        }
        Ok(unresolved)
    }

    pub fn inspect_planar_winding(
        &self,
        face: usize,
        wire: usize,
        max_cells: usize,
    ) -> crate::Result<Option<i8>> {
        if !self.inspect_planar_contour(face, wire, max_cells)?.simple {
            return Ok(None);
        }
        let spans = self.enclosing_planar_spans(face, wire)?;
        Ok(self.planar_winding(face, &spans))
    }

    fn planar_winding(&self, face: usize, spans: &[(usize, ExactPcurveSpan)]) -> Option<i8> {
        // Bound the amount that may be removed from the enclosing span
        // at either end, in the original carrier clock.
        let mut uncertainty = BTreeMap::new();
        let boundaries = super::circular_rim_rooted_boundaries(&self.model, &self.roots).ok()?;
        for boundary in &boundaries {
            for arc in boundary.arcs.iter().filter(|arc| arc.planar_face == face) {
                let bound = arc
                    .endpoints
                    .iter()
                    .filter_map(|end| match end {
                        CircularRimEndpoint::Root(id) => {
                            Some(width(self.roots[*id].parameter_interval()))
                        }
                        _ => None,
                    })
                    .sum::<Q>();
                uncertainty.insert(arc.edge, bound);
            }
            for line in &boundary.lines {
                if line.planar_joins.iter().any(|join| join.face == face) {
                    uncertainty.insert(line.edge, width(line.root_parameter_interval));
                }
            }
        }
        let mut lower = Q::zero();
        let mut upper = Q::zero();
        for (edge, span) in spans {
            let [a, b] = area(&span.poles, 4)?;
            let mut error = Q::zero();
            if let Some(u) = uncertainty.get(edge).filter(|u| !u.is_zero()) {
                let span_width = (&span.interval[1] - &span.interval[0]).abs();
                if u >= &span_width {
                    return None;
                }
                let [lo, hi] = density(&span.poles)?;
                error = lo.abs().max(hi.abs()) * u / span_width;
            }
            let [a, b] = outward([a - &error, b + error]);
            lower += a;
            upper += b;
        }
        if lower.is_positive() {
            Some(1)
        } else if upper.is_negative() {
            Some(-1)
        } else {
            None
        }
    }
}
