//! Sufficient exact simplicity proof for a positive-weight planar Bezier wire.
use num_rational::BigRational as Q;
use std::collections::BTreeSet;

type Bounds = [(Q, Q); 2];

// In the open parameter interval every Bernstein weight is strictly positive.
// A nonconstant coordinate is therefore strictly inside its control range.
fn contains(range: &(Q, Q), value: &Q) -> bool {
    if range.0 == range.1 {
        value == &range.0
    } else {
        &range.0 < value && value < &range.1
    }
}

fn overlap(a: &(Q, Q), b: &(Q, Q)) -> bool {
    if a.0 == a.1 {
        return contains(b, &a.0);
    }
    if b.0 == b.1 {
        return contains(a, &b.0);
    }
    a.0 < b.1 && b.0 < a.1
}

pub(super) fn simple(wire: &[Vec<[Q; 3]>]) -> bool {
    let mut vertices = BTreeSet::new();
    let mut starts = Vec::with_capacity(wire.len());
    let mut boxes: Vec<Bounds> = Vec::with_capacity(wire.len());
    for curve in wire {
        let points: Vec<[Q; 2]> = curve
            .iter()
            .map(|p| [&p[0] / &p[2], &p[1] / &p[2]])
            .collect();
        let Some(last) = points.last() else {
            return false;
        };
        if !vertices.insert(points[0].clone()) {
            return false;
        }
        starts.push(points[0].clone());
        // For positive rational weights, ordered control coordinates give a
        // monotone coordinate (the derivative numerator is a positive sum of
        // weighted pairwise differences). Distinct ends make it strict.
        let monotone = (0..2).any(|k| {
            let order = points[0][k].cmp(&last[k]);
            !order.is_eq()
                && points
                    .windows(2)
                    .all(|p| p[0][k].cmp(&p[1][k]) != order.reverse())
        });
        if !monotone {
            return false;
        }
        let bounds: Bounds = std::array::from_fn(|k| {
            let values = points.iter().map(|p| &p[k]);
            (
                values.clone().fold(&last[k], Ord::min).clone(),
                values.fold(&last[k], Ord::max).clone(),
            )
        });
        if boxes
            .iter()
            .any(|other| (0..2).all(|k| overlap(&bounds[k], &other[k])))
        {
            return false;
        }
        boxes.push(bounds);
    }
    // Each edge is injective, so its own two endpoints cannot also occur in
    // its interior. All other vertices must be separated from that interior.
    boxes.iter().enumerate().all(|(i, b)| {
        starts.iter().enumerate().all(|(j, p)| {
            j == i || j == (i + 1) % starts.len() || (0..2).any(|k| !contains(&b[k], &p[k]))
        })
    })
}

/// A bounded planar face with one verified outer wire. Directed edges retain
/// their UV controls and the exact plane carries their spatial embedding.
pub struct RunoutCapFace<'a> {
    runout: &'a super::QualifiedEndRunout,
    end: usize,
    plane: [Q; 4],
    omitted_axis: usize,
    wire: Vec<Vec<[Q; 3]>>,
    seam: usize,
}

impl super::QualifiedEndRunout {
    /// Check the three longitudinal joins across the two back walls, from
    /// support 1 around the back to support 0. All four charts must use
    /// the same U coordinate on the retained interval.
    pub fn verify_back_wall_joins(
        &self,
        walls: [&nurbs_core::surface::Surface; 2],
        max_work: u64,
    ) -> nurbs_core::Result<bool> {
        use nurbs_core::{
            curve::Curve, curve_surface_affine, surface::Axis, surface_blend::Boundary,
        };
        for wall in walls {
            wall.validate()?;
        }
        if self.boundaries != [Boundary::VEnd, Boundary::VStart]
            || self.reverse_u != [false, false]
            || self.traces[0].along != self.traces[1].along
        {
            return Ok(false);
        }
        let chain = [&self.supports[1], walls[0], walls[1], &self.supports[0]];
        let [lo, hi] = self.traces[0].along;
        let mut remaining = max_work.min(cad_predicates::MAX_WORK);
        for pair in chain.windows(2) {
            let left = pair[0];
            let right = pair[1];
            let high_v = left.knots_v[left.control_points[0].len()];
            let low_v = right.knots_v[right.degree_v];
            let carrier = left.iso(Axis::V, high_v)?;
            let [start, finish] = carrier.domain();
            // Use the complete original carrier to avoid rounded fractions
            // for the normalized endpoints of a cropped interval.
            if start > lo
                || hi > finish
                || right.knots_u[right.degree_u] != start
                || right.knots_u[right.control_points.len()] != finish
            {
                return Ok(false);
            }
            for (surface, v) in [(left, high_v), (right, low_v)] {
                if remaining == 0 {
                    return Ok(false);
                }
                let trace = Curve::from_polyline(vec![vec![start, v], vec![finish, v]])?;
                let Some(proof) = curve_surface_affine::verify_algebraic(
                    &carrier,
                    &trace,
                    surface,
                    [[0., 1.], [1., 1.]],
                    remaining,
                )?
                else {
                    return Ok(false);
                };
                remaining -= proof.work_used;
                if proof.outcome != cad_predicates::BezierIdentity::Equal {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    pub fn build_planar_end_face(
        &self,
        end: usize,
        plane: [Q; 4],
        omitted_axis: usize,
        wire: Vec<Vec<[Q; 3]>>,
        seam: usize,
    ) -> nurbs_core::Result<RunoutCapFace<'_>> {
        if !self.verify_planar_end_wire(end, &plane, omitted_axis, &wire, seam)? {
            return Err(super::refused(
                "Cap boundary or runout seam remains unproven",
            ));
        }
        Ok(RunoutCapFace {
            runout: self,
            end,
            plane,
            omitted_axis,
            wire,
            seam,
        })
    }
}

impl<'a> RunoutCapFace<'a> {
    pub fn runout(&self) -> &'a super::QualifiedEndRunout {
        self.runout
    }
    pub(super) fn plane(&self) -> &[Q; 4] {
        &self.plane
    }
    pub fn end(&self) -> usize {
        self.end
    }
    pub fn seam(&self) -> usize {
        self.seam
    }
    pub fn wire(&self) -> &[Vec<[Q; 3]>] {
        &self.wire
    }

    /// Resolve the two cap edges adjoining the seam to their owning supports.
    /// Indices are in original wire order, returned in support order.
    pub fn support_edges(&self) -> nurbs_core::Result<Option<[usize; 2]>> {
        let n = self.wire.len();
        let mut edges = [(self.seam + n - 1) % n, (self.seam + 1) % n];
        if self.end == 1 {
            edges.reverse();
        }
        if edges[0] == edges[1] || edges.contains(&self.seam) {
            return Ok(None);
        }
        for (side, &edge) in edges.iter().enumerate() {
            if !self.matches_support_edge(side, edge)? {
                return Ok(None);
            }
        }
        Ok(Some(edges))
    }

    /// Check a directed cap line against an original retained support with
    /// one Bezier U span and linear V. Endpoints and midpoint establish the
    /// degree-at-most-two cross-multiplied coordinate identities.
    pub fn matches_support_edge(&self, side: usize, edge: usize) -> nurbs_core::Result<bool> {
        use nurbs_core::surface_blend::Boundary;
        let support = self
            .runout
            .supports
            .get(side)
            .ok_or_else(|| super::refused("Unknown support"))?;
        let transverse = match self.runout.boundaries[side] {
            Boundary::VStart => true,
            Boundary::VEnd => false,
            _ => return Ok(false),
        };
        let end = self.end ^ usize::from(self.runout.reverse_u[side]);
        let trace = self.runout.traces[side];
        let mut interval = if transverse {
            [trace.at, support.knots_v[support.control_points[0].len()]]
        } else {
            [support.knots_v[support.degree_v], trace.at]
        };
        if end == 1 {
            interval.reverse();
        }
        self.matches_wall_section(edge, support, trace.along[end], interval)
    }

    /// Compare a cap edge with an independently supplied wall's directed
    /// isoparametric section, using original U and V coordinates.
    pub fn matches_wall_section(
        &self,
        edge: usize,
        support: &nurbs_core::surface::Surface,
        u: f64,
        v: [f64; 2],
    ) -> nurbs_core::Result<bool> {
        support.validate()?;
        let cap = self
            .spatial_edge(edge)
            .ok_or_else(|| super::refused("Unknown cap edge"))?;
        let count = support.control_points.len();
        if cap.len() != 2
            || support.control_points[0][0].len() != 3
            || support.periodic_u
            || support.periodic_v
            || count != support.degree_u + 1
            || support.degree_v != 1
            || support.control_points[0].len() != 2
            || !support.knots_u[..count]
                .iter()
                .all(|x| *x == support.knots_u[0])
            || !support.knots_u[count..]
                .iter()
                .all(|x| *x == support.knots_u[count])
            || support.knots_v[0] != support.knots_v[1]
            || support.knots_v[2] != support.knots_v[3]
        {
            return Ok(false);
        }
        let u_domain = support.knots_u[0]..=support.knots_u[count];
        let v_domain = support.knots_v[1]..=support.knots_v[2];
        if !u_domain.contains(&u) || v[0] == v[1] || !v.iter().all(|t| v_domain.contains(t)) {
            return Ok(false);
        }
        let source = super::bezier_u_section(support, u)?;
        let q = |x| Q::from_float(x).ok_or_else(|| super::refused("Unrepresentable support data"));
        let first = q(support.knots_v[1])?;
        let width = q(support.knots_v[2])? - &first;
        let interval = [(q(v[0])? - &first) / &width, (q(v[1])? - &first) / &width];
        let zero = Q::from_integer(0.into());
        let one = Q::from_integer(1.into());
        for t in [zero, Q::new(1.into(), 2.into()), one] {
            let v = &interval[0] + &t * (&interval[1] - &interval[0]);
            let lift = |k: usize| &source[0][k] + &v * (&source[1][k] - &source[0][k]);
            let point = |k: usize| &cap[0][k] + &t * (&cap[1][k] - &cap[0][k]);
            if (0..3).any(|k| lift(k) * point(3) != point(k) * lift(3)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Lift every Bezier control using the homogeneous plane equation.
    pub fn spatial_edge(&self, index: usize) -> Option<Vec<[Q; 4]>> {
        let curve = self.wire.get(index)?;
        let axes: Vec<_> = (0..3).filter(|axis| *axis != self.omitted_axis).collect();
        Some(
            curve
                .iter()
                .map(|[u, v, w]| {
                    let missing =
                        -(&self.plane[axes[0]] * u + &self.plane[axes[1]] * v + &self.plane[3] * w)
                            / &self.plane[self.omitted_axis];
                    let mut point = std::array::from_fn(|_| missing.clone());
                    point[axes[0]] = u.clone();
                    point[axes[1]] = v.clone();
                    point[3] = w.clone();
                    point
                })
                .collect(),
        )
    }
}
