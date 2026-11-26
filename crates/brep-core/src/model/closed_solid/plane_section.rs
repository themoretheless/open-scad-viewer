//! Sections of complete, single-span ruled charts at transverse edge roots.
use super::*;
use crate::Surface;
use num_rational::BigRational as Q;
use num_traits::Zero;
use nurbs_core::intersection::CertifiedPlaneCrossing;
use nurbs_core::ss_intersection::QualifiedSsAlgebraicClock;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct PlaneSectionPort {
    pub edge: usize,
    pub root: CertifiedPlaneCrossing,
    /// Selected exact root in the owning edge's native parameter.
    pub clock: QualifiedSsAlgebraicClock,
}

#[derive(Clone, Debug)]
pub struct PlaneSectionArc {
    pub face: usize,
    /// Native axis of the ruling. In normalized face coordinates (t,r),
    /// the full arc satisfies (1-r) H0(t) + r H1(t) = 0, with t along
    /// the other axis. Coefficients are exact rational Bernstein values.
    pub ruling_axis: usize,
    pub height_coefficients: [Vec<Q>; 2],
    pub start: PlaneSectionPort,
    /// Endpoints on this face in traversal order, before changing UV charts.
    pub face_uv: [[[f64; 2]; 2]; 2],
}

#[derive(Clone, Debug)]
pub struct PlaneSectionCycle {
    /// Each arc exits at the next arc's start, including the last-to-first join.
    pub arcs: Vec<PlaneSectionArc>,
}

fn monotone(values: &[f64]) -> bool {
    values.windows(2).all(|p| p[0] <= p[1]) || values.windows(2).all(|p| p[0] >= p[1])
}

// Ordered boundary heights ensure at most one cut per interior ruling.
// The admissible profile parameters can form several disjoint intervals.
// Coincident height rows use the separate monotone-profile check.
fn section_axis(s: &Surface, axis: usize, level: f64) -> Option<usize> {
    let sizes = [s.control_points.len(), s.control_points[0].len()];
    let degrees = [s.degree_u, s.degree_v];
    if s.periodic_u
        || s.periodic_v
        || (0..2).any(|k| {
            let knots = [&s.knots_u, &s.knots_v][k];
            sizes[k] != degrees[k] + 1
                || !knots[..sizes[k]].iter().all(|v| *v == knots[0])
                || !knots[sizes[k]..].iter().all(|v| *v == knots[sizes[k]])
        })
    {
        return None;
    }
    (0..2).find(|&axis_r| {
        if degrees[axis_r] != 1 {
            return false;
        }
        let mut rows = [Vec::new(), Vec::new()];
        let mut equal_weights = true;
        for i in 0..sizes[1 - axis_r] {
            let [a, b] = if axis_r == 0 {
                [[0, i], [1, i]]
            } else {
                [[i, 0], [i, 1]]
            };
            let (wa, wb) = (s.weights[a[0]][a[1]], s.weights[b[0]][b[1]]);
            equal_weights &= wa == wb;
            if wa <= 0. || wb <= 0. {
                return false;
            }
            for (row, [u, v]) in rows.iter_mut().zip([a, b]) {
                row.push(s.control_points[u][v][axis]);
            }
        }
        let [a, b] = rows;
        // Opposite strict signs on the two Bernstein rows certify a unique
        // transverse root on every ruling, even with unequal weights and
        // nonmonotone control heights. The homogeneous numerator is affine
        // in the ruling parameter and the denominator stays positive.
        if (a.iter().all(|&h| h < level) && b.iter().all(|&h| h > level))
            || (b.iter().all(|&h| h < level) && a.iter().all(|&h| h > level))
        {
            return true;
        }
        if !equal_weights {
            return false;
        }
        if a == b {
            return monotone(&a)
                && a[0] != *a.last().unwrap()
                && a[0] != level
                && *a.last().unwrap() != level;
        }
        // A positive Bernstein basis makes the inequality strict on
        // the open span if at least one coefficient differs.
        let ordered =
            a.iter().zip(&b).all(|(x, y)| x <= y) || a.iter().zip(&b).all(|(x, y)| x >= y);
        ordered
            && [0, a.len() - 1]
                .into_iter()
                .all(|i| a[i] != level || b[i] != level)
    })
}

fn edge_clock(
    edge: &crate::Curve,
    axis: usize,
    level: f64,
    interval: [f64; 2],
) -> Result<QualifiedSsAlgebraicClock> {
    let [lo, hi] = edge.domain().map(|t| Q::from_float(t).unwrap());
    let level = Q::from_float(level).unwrap();
    let mut rows: Vec<Vec<Q>> = edge
        .control_points
        .iter()
        .zip(&edge.weights)
        .map(|(p, w)| vec![(Q::from_float(p[axis]).unwrap() - &level) * Q::from_float(*w).unwrap()])
        .collect();
    // The boundary identity already established a clamped Bezier edge.
    // De Casteljau in the native clock, scaled by the positive span length
    // at each stage, gives the power polynomial without dividing coefficients.
    while rows.len() > 1 {
        rows = rows
            .windows(2)
            .map(|pair| {
                let mut out = vec![Q::zero(); pair[0].len() + 1];
                for (k, (a, b)) in pair[0].iter().zip(&pair[1]).enumerate() {
                    out[k] += &hi * a - &lo * b;
                    out[k + 1] += b - a;
                }
                out
            })
            .collect();
    }
    let p = rows.pop().unwrap();
    let mut bounds = interval.map(|t| Q::from_float(t).unwrap());
    for endpoint in &bounds {
        if p.iter()
            .rev()
            .fold(Q::zero(), |sum, c| sum * endpoint + c)
            .is_zero()
        {
            bounds = [endpoint.clone(), endpoint.clone()];
            break;
        }
    }
    QualifiedSsAlgebraicClock::qualify(p, bounds, Default::default())
}

fn surface_port(
    s: &Surface,
    pc: &crate::Curve,
    edge: &crate::Curve,
    root: [f64; 2],
) -> Result<Option<[[f64; 2]; 2]>> {
    use nurbs_core::interval_eval::Interval as I;
    let Some((fixed, row)) = crate::shared_boundary::boundary(s, pc, edge) else {
        return Ok(None);
    };
    let domains = crate::boolean_robustness::surface_uv_domains(s);
    let last = if fixed == 0 {
        s.control_points[0].len() - 1
    } else {
        s.control_points.len() - 1
    };
    let pole = |i: usize| {
        if fixed == 0 {
            &s.control_points[row][i]
        } else {
            &s.control_points[i][row]
        }
    };
    if pole(0) == pole(last) {
        return Ok(None);
    }
    let [lo, hi] = edge.domain().map(I::point);
    let t = I::new(root[0], root[1])?.sub(lo)?.div_signed(hi.sub(lo)?)?;
    let free = 1 - fixed;
    let [a, b] = domains[free].map(I::point);
    let forward = pole(0) == &edge.control_points[0];
    let coord = if forward {
        a.add(t.mul(b.sub(a)?)?)?
    } else {
        b.add(t.mul(a.sub(b)?)?)?
    };
    let mut uv = domains;
    uv[free] = [
        coord.lo.max(domains[free][0]),
        coord.hi.min(domains[free][1]),
    ];
    uv[fixed] = [domains[fixed][usize::from(row != 0)]; 2];
    Ok(Some(uv))
}

impl QualifiedClosedSolid {
    /// Ordered transverse contours on a rectangular coordinate-plane chart.
    /// Each root is isolated on its actual edge and shared by both face uses.
    pub fn ruled_plane_section_cycles(
        &self,
        plane: &Surface,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<Vec<PlaneSectionCycle>>> {
        plane.validate()?;
        if !(1..=100_000).contains(&max_cells) || !tolerance.is_finite() || tolerance <= 0. {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Invalid section root limits",
            ));
        }
        let Some(axis) = (0..3).find(|&k| {
            plane
                .control_points
                .iter()
                .flatten()
                .all(|p| p.len() == 3 && p[k] == plane.control_points[0][0][k])
        }) else {
            return Ok(None);
        };
        let level = plane.control_points[0][0][axis];
        let plane_bounds: [[f64; 2]; 3] = std::array::from_fn(|k| {
            plane
                .control_points
                .iter()
                .flatten()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                    [lo.min(p[k]), hi.max(p[k])]
                })
        });
        let model = self.model();
        let mut roots = BTreeMap::new();
        let mut owners = BTreeMap::<(usize, usize), Vec<(usize, usize)>>::new();
        let mut face_uv = BTreeMap::new();
        let mut pairs = BTreeMap::new();
        let mut budget = max_cells;
        for (face_id, face) in model.faces.iter().enumerate() {
            let s = &face.surface;
            let poles = || s.control_points.iter().flatten();
            if poles().all(|p| p[axis] < level) || poles().all(|p| p[axis] > level) {
                continue;
            }
            if poles().any(|p| {
                (0..3)
                    .any(|k| k != axis && (p[k] < plane_bounds[k][0] || p[k] > plane_bounds[k][1]))
            }) {
                return Ok(None);
            }
            let Some(ruling) = section_axis(s, axis, level) else {
                return Ok(None);
            };
            if !face.holes.is_empty()
                || crate::face_domain::FaceDomain::new(model, face_id, self.policy.tolerance_uv)?
                    .literal_rectangle()
                    != Some(crate::boolean_robustness::surface_uv_domains(s))
            {
                return Ok(None);
            }
            let mut ports = Vec::new();
            for usage in &model.loops[face.outer].coedges {
                let edge = &model.edges[usage.edge];
                if usage.trim().is_some() {
                    return Ok(None);
                }
                if !roots.contains_key(&usage.edge) {
                    if budget == 0 || edge.curve.periodic {
                        return Ok(None);
                    }
                    let report = nurbs_core::intersection::intersect_curve_plane_certified_report(
                        &edge.curve,
                        plane,
                        tolerance,
                        budget,
                    )?;
                    budget -= report.cells;
                    if !report.complete || report.overlap.is_some() {
                        return Ok(None);
                    }
                    for r in &report.crossings {
                        let [lo, hi] = edge.curve.domain();
                        if r.curve_parameter[0] <= lo || r.curve_parameter[1] >= hi {
                            return Ok(None);
                        }
                    }
                    roots.insert(usage.edge, report.crossings);
                }
                for (index, root) in roots[&usage.edge].iter().enumerate() {
                    let Some(uv) =
                        surface_port(s, &usage.pcurve, &edge.curve, root.curve_parameter)?
                    else {
                        return Ok(None);
                    };
                    let port = (usage.edge, index);
                    face_uv.insert((face_id, port), uv);
                    ports.push(port);
                }
            }
            if ports.is_empty() {
                continue;
            }
            // On an ordered ruled chart the section is a single-valued
            // graph wherever it exists. Each transverse boundary crossing
            // starts or ends one interval in the profile parameter.
            if ports.len() > 2 {
                let span = |port| face_uv[&(face_id, port)][1 - ruling];
                ports.sort_by(|a, b| span(*a)[0].total_cmp(&span(*b)[0]));
                if ports.windows(2).any(|p| span(p[0])[1] >= span(p[1])[0]) {
                    return Ok(None);
                }
            }
            if ports.len() % 2 != 0 {
                return Ok(None);
            }
            for (branch, pair) in ports.chunks_exact(2).enumerate() {
                let node = (face_id, branch);
                if pair[0] == pair[1] {
                    return Ok(None);
                }
                for &port in pair {
                    owners.entry(port).or_default().push(node);
                }
                pairs.insert(node, ([pair[0], pair[1]], ruling));
            }
        }
        if owners.values().any(|f| f.len() != 2 || f[0] == f[1]) {
            return Ok(None);
        }
        let mut remaining: BTreeSet<_> = pairs.keys().copied().collect();
        let mut cycles = Vec::new();
        while let Some(&first) = remaining.first() {
            let mut node = first;
            let initial = pairs[&first].0[0];
            let mut edge = initial;
            let mut arcs = Vec::new();
            loop {
                if !remaining.remove(&node) {
                    return Ok(None);
                }
                let face = node.0;
                let (ports, ruling_axis) = pairs[&node];
                let exit = if ports[0] == edge { ports[1] } else { ports[0] };
                let s = &model.faces[face].surface;
                let count = [s.control_points.len(), s.control_points[0].len()][1 - ruling_axis];
                let height_coefficients = std::array::from_fn(|j| {
                    (0..count)
                        .map(|i| {
                            let [u, v] = if ruling_axis == 0 { [j, i] } else { [i, j] };
                            let h = Q::from_float(s.control_points[u][v][axis]).unwrap()
                                - Q::from_float(level).unwrap();
                            h * Q::from_float(s.weights[u][v]).unwrap()
                        })
                        .collect()
                });
                arcs.push(PlaneSectionArc {
                    ruling_axis,
                    height_coefficients,
                    face_uv: [face_uv[&(face, edge)], face_uv[&(face, exit)]],
                    face,
                    start: PlaneSectionPort {
                        edge: edge.0,
                        clock: edge_clock(
                            &model.edges[edge.0].curve,
                            axis,
                            level,
                            roots[&edge.0][edge.1].curve_parameter,
                        )?,
                        root: roots[&edge.0][edge.1].clone(),
                    },
                });
                edge = exit;
                let next = &owners[&edge];
                node = if next[0] == node { next[1] } else { next[0] };
                if node == first {
                    if edge != initial {
                        return Ok(None);
                    }
                    break;
                }
            }
            cycles.push(PlaneSectionCycle { arcs });
        }
        Ok(Some(cycles))
    }
}

mod line;
pub use line::{PlaneLineEndpoint,SectionLinePort,SectionLineNetwork,RetainedSectionTrace,SectionTraceVertex,SectionWireEdge,SectionCapWires};
mod boundary;
pub use boundary::{PlaneCutBoundary, PlaneCutEdge, PlaneCutPcurve, PlaneCutVertex};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transverse_ruled_section_accepts_independent_positive_weights() {
        let mut surface = Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            periodic_u: false,
            periodic_v: false,
            control_points: [[-1., 1.], [-3., 4.], [-2., 2.]]
                .into_iter()
                .enumerate()
                .map(|(i, row)| vec![vec![i as f64, 0., row[0]], vec![i as f64, 1., row[1]]])
                .collect(),
            weights: vec![vec![1., 2.], vec![4., 1.], vec![2., 3.]],
        };
        surface.validate().unwrap();
        assert_eq!(section_axis(&surface, 2, 0.), Some(1));
        surface.control_points[1][1][2] = -1.;
        assert_eq!(section_axis(&surface, 2, 0.), None);
    }
}
