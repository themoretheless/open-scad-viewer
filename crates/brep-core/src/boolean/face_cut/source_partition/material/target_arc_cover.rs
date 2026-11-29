//! Closed, ordered convex enclosures of trimmed arcs in a lifted UV chart.
use super::*;
type Box2 = [[Q; 2]; 2];

pub(crate) struct ArcCover {
    periods: [Option<Q>; 2],
    extent: Box2,
    boxes: Vec<Box2>,
    vertices: Vec<[Q; 2]>,
}

fn root_boxes(root: &ss::OriginalSsRootEdge, support: usize, reversed: bool) -> Option<Vec<Box2>> {
    let bounds = root
        .enclose_subarcs(8, Default::default())
        .or_else(|_| root.enclose(Default::default()).map(|b| vec![b]))
        .ok()?;
    let mut boxes: Vec<_> = bounds
        .into_iter()
        .map(|b| {
            [b.uv[2 * support], b.uv[2 * support + 1]].map(|r| r.map(|v| Q::from_float(v).unwrap()))
        })
        .collect();
    if reversed {
        boxes.reverse();
    }
    Some(boxes)
}

/// Bound each physical subarc including uncertainty in the endpoint parameters.
/// A cut between isolators belongs to every admissible realization of the edge.
fn rim_boxes(curve: &crate::Curve, mut clocks: [[Q; 2]; 2]) -> Option<Vec<Box2>> {
    let reversed = clocks[1][1] < clocks[0][0];
    if reversed {
        clocks.reverse();
    }
    let [low, high] = clocks;
    if low[1] >= high[0] {
        return None;
    }
    let mut previous = low[0].clone();
    let mut boxes = Vec::new();
    for i in 1..=4 {
        let next = if i == 4 {
            high[1].clone()
        } else {
            &low[1] + (&high[0] - &low[1]) * Q::new(i.into(), 4.into())
        };
        let spans =
            crate::profile::pcurve_trim::exact_pcurve_spans(curve, [previous, next.clone()])
                .ok()?;
        let mut poles = spans.into_iter().flat_map(|span| span.poles);
        let euclidean = |p: [Q; 3]| {
            let [x, y, w] = p;
            (w > Q::from_integer(0.into())).then(|| [x / &w, y / &w])
        };
        let mut bounds = euclidean(poles.next()?)?.map(|v| [v.clone(), v]);
        for p in poles {
            for (r, v) in bounds.iter_mut().zip(euclidean(p)?) {
                if v < r[0] {
                    r[0] = v;
                } else if v > r[1] {
                    r[1] = v;
                }
            }
        }
        boxes.push(bounds);
        previous = next;
    }
    if reversed {
        boxes.reverse();
    }
    Some(boxes)
}

impl ArcCover {
    pub(crate) fn mixed_loop(
        topology: &crate::mixed_root_model::MixedTopology, wire: usize,
        surface: &crate::Surface, subdivisions: usize, geometry: ss::OriginalSsCurveLimits,
    ) -> Result<Option<Self>> {
        let mut boxes = Vec::new();
        for c in &topology.loops[wire].coedges {
            let (carrier, clocks) = match &c.pcurve {
                MixedPcurve::Root(p) => {
                    let MixedEdge::Root(root) = &topology.edges[c.edge].curve else { return Ok(None) };
                    let source = root.curve().source();
                    if [source.first(), source.second()].get(p.support) != Some(&surface)
                        || c.trim().is_some() || p.reversed != c.reversed { return Ok(None) }
                    let mut parts = root.enclose_subarcs(subdivisions, geometry)?;
                    if c.reversed { parts.reverse(); }
                    boxes.extend(parts.into_iter().map(|b| {
                        [b.uv[2*p.support], b.uv[2*p.support+1]].map(|r| r.map(|x| Q::from_float(x).unwrap()))
                    }));
                    continue;
                }
                MixedPcurve::RestrictedRim(r) => {
                    let mut clocks = r.clocks().clone();
                    if c.reversed { clocks.reverse(); }
                    (r.carrier(), clocks)
                }
                MixedPcurve::Rational(r) => {
                    let range = c.trim().map_or_else(|| r.domain(), |t| t.pcurve_parameter);
                    (r, range.map(|x| { let v = Q::from_float(x).unwrap(); [v.clone(), v] }))
                }
            };
            let Some(parts) = rim_boxes(carrier, clocks) else { return Ok(None) };
            boxes.extend(parts);
        }
        Self::on_surface(boxes, surface)
    }

    pub(super) fn build(
        material: &PartitionMaterial<'_>,
        wire: &Loop<TargetProjection>,
        surface: &crate::Surface,
    ) -> Result<Option<Self>> {
        let mut boxes = Vec::new();
        for c in &wire.coedges {
            if let TargetProjection::Rim(curve) = &c.pcurve {
                let interval = c
                    .trim()
                    .map_or_else(|| curve.domain(), |trim| trim.pcurve_parameter);
                let clocks = interval.map(|v| {
                    let endpoint = Q::from_float(v).unwrap();
                    [endpoint.clone(), endpoint]
                });
                let Some(parts) = rim_boxes(curve, clocks) else {
                    return Ok(None);
                };
                boxes.extend(parts);
                continue;
            }
            let Some(chain) = material.source_chain(c.edge)? else {
                return Ok(None);
            };
            let offset = boxes.len();
            for &n in chain {
                match &material.source.edges[n].curve {
                    Regular(MixedEdge::Root(root)) if root.curve().source().second() == surface => {
                        let Some(parts) = root_boxes(root, 1, false) else {
                            return Ok(None);
                        };
                        boxes.extend(parts);
                    }
                    Conic {
                        section,
                        geometry: CrossingEdge::Line(i),
                    } => {
                        let a = section.line_arc_station(*i, &Q::from_integer(0.into()))?;
                        let b = section.line_arc_station(*i, &Q::from_integer(1.into()))?;
                        boxes.push(std::array::from_fn(|k| {
                            let mut r = [a[k + 2].clone(), b[k + 2].clone()];
                            r.sort();
                            r
                        }));
                    }
                    Conic {
                        section,
                        geometry: CrossingEdge::Ellipse(i),
                    } => {
                        for j in 0..8 {
                            let range = [j, j + 1].map(|v| Q::new(v.into(), 8.into()));
                            let Some([_, _, u, v]) = section.ellipse_arc_bounds(*i, range)? else {
                                return Ok(None);
                            };
                            boxes.push([u, v]);
                        }
                    }
                    _ => return Ok(None),
                }
            }
            if c.reversed {
                boxes[offset..].reverse();
            }
        }
        Self::on_surface(boxes, surface)
    }

    pub(super) fn source(
        material: &PartitionMaterial<'_>,
        wire: usize,
        surface: &crate::Surface,
    ) -> Result<Option<Self>> {
        let mut boxes = Vec::new();
        for c in &material.source.loops[wire].coedges {
            let (carrier, clocks) = match &c.pcurve {
                Regular(MixedPcurve::Root(projection)) => {
                    let Regular(MixedEdge::Root(root)) = &material.source.edges[c.edge].curve
                    else {
                        return Ok(None);
                    };
                    let support = projection.support;
                    let bound_surface = match support {
                        0 => root.curve().source().first(),
                        1 => root.curve().source().second(),
                        _ => return Ok(None),
                    };
                    if surface != bound_surface
                        || c.trim().is_some()
                        || projection.reversed != c.reversed
                    {
                        return Ok(None);
                    }
                    let Some(parts) = root_boxes(root, support, c.reversed) else {
                        return Ok(None);
                    };
                    boxes.extend(parts);
                    continue;
                }
                Regular(MixedPcurve::RestrictedRim(r)) => {
                    let mut clocks = r.clocks().clone();
                    if c.reversed {
                        clocks.reverse();
                    }
                    (r.carrier(), clocks)
                }
                Regular(MixedPcurve::Rational(r)) => {
                    let interval = c.trim().map_or_else(|| r.domain(), |t| t.pcurve_parameter);
                    (
                        r,
                        interval.map(|v| {
                            let q = Q::from_float(v).unwrap();
                            [q.clone(), q]
                        }),
                    )
                }
                _ => return Ok(None),
            };
            // Every retained restriction of a positive-weight rational rim
            // lies within the convex hull of its authored UV poles.
            if carrier.weights.iter().any(|w| *w <= 0.)
                || carrier.control_points.is_empty()
                || carrier.control_points.iter().any(|p| p.len() != 2)
            {
                return Ok(None);
            }
            if let Some(parts) = rim_boxes(carrier, clocks) {
                boxes.extend(parts);
                continue;
            }
            boxes.push(std::array::from_fn(|k| {
                let mut r = [f64::INFINITY, f64::NEG_INFINITY];
                for p in &carrier.control_points {
                    r = [r[0].min(p[k]), r[1].max(p[k])];
                }
                r.map(|v| Q::from_float(v).unwrap())
            }));
        }
        Self::on_surface(boxes, surface)
    }

    fn on_surface(boxes: Vec<Box2>, surface: &crate::Surface) -> Result<Option<Self>> {
        let mut periods = [None, None];
        for (k, periodic) in [surface.periodic_u, surface.periodic_v]
            .into_iter()
            .enumerate()
        {
            if periodic {
                if nurbs_core::periodic_trim::verify_surface_seam_identity(surface, k)?.is_none() {
                    return Ok(None);
                }
                let [lo, hi] = crate::boolean_robustness::surface_uv_domains(surface)[k];
                periods[k] = Q::from_float(hi).zip(Q::from_float(lo)).map(|(a, b)| a - b);
                if periods[k]
                    .as_ref()
                    .is_none_or(|p| p <= &Q::from_integer(0.into()))
                {
                    return Ok(None);
                }
            }
        }
        Self::from_boxes(boxes, periods)
    }

    fn from_boxes(mut boxes: Vec<Box2>, periods: [Option<Q>; 2]) -> Result<Option<Self>> {
        if boxes.is_empty() {
            return Ok(None);
        }
        let mut extent = boxes[0].clone();
        for i in 0..boxes.len() {
            for (k, period) in periods.iter().enumerate() {
                if i > 0
                    && let Some(p) = period
                {
                    // Exactly one lattice translation must contain the common joint.
                    let low = ((&boxes[i - 1][k][0] - &boxes[i][k][1]) / p).ceil();
                    let high = ((&boxes[i - 1][k][1] - &boxes[i][k][0]) / p).floor();
                    if low != high {
                        return Ok(None);
                    }
                    let shift = low * p;
                    for endpoint in &mut boxes[i][k] {
                        *endpoint += &shift;
                    }
                }
                extent[k][0] = extent[k][0].clone().min(boxes[i][k][0].clone());
                extent[k][1] = extent[k][1].clone().max(boxes[i][k][1].clone());
            }
        }
        // Wide diagonal loops can have overlapping bounding rectangles in
        // adjacent charts while their physical trim boundaries stay disjoint.
        let wide = periods.iter().enumerate().any(|(k, p)| {
            p.as_ref()
                .is_some_and(|period| &extent[k][1] - &extent[k][0] >= *period)
        });
        if wide {
            let zero = Q::from_integer(0.into());
            for (i, a) in boxes.iter().enumerate() {
                for b in &boxes[i..] {
                    let mut nonzero = false;
                    let overlaps = (0..2).all(|k| {
                        if let Some(p) = &periods[k] {
                            let lo = ((&a[k][0] - &b[k][1]) / p).ceil();
                            let hi = ((&a[k][1] - &b[k][0]) / p).floor();
                            nonzero |= lo < zero || hi > zero;
                            lo <= hi
                        } else {
                            a[k][0] <= b[k][1] && b[k][0] <= a[k][1]
                        }
                    });
                    if overlaps && nonzero {
                        return Ok(None);
                    }
                }
            }
        }
        let mut vertices = Vec::with_capacity(boxes.len());
        for (a, b) in boxes.iter().cycle().skip(boxes.len() - 1).zip(&boxes) {
            let joint: Box2 = std::array::from_fn(|k| {
                [
                    a[k][0].clone().max(b[k][0].clone()),
                    a[k][1].clone().min(b[k][1].clone()),
                ]
            });
            if joint.iter().any(|r| r[0] > r[1]) {
                return Ok(None);
            }
            vertices.push(joint.map(|[lo, hi]| (lo + hi) / Q::from_integer(2.into())));
        }
        Ok(Some(Self {
            boxes,
            vertices,
            extent,
            periods,
        }))
    }

    pub(crate) fn inside(&self, query: &Box2) -> Option<bool> {
        if self.periods.iter().all(Option::is_none) {
            return self.inside_lift(query);
        }
        let mut query = query.clone();
        let mut shifts: [Vec<Q>; 2] = std::array::from_fn(|_| vec![Q::from_integer(0.into())]);
        for (k, period) in self.periods.iter().enumerate() {
            if let Some(p) = period {
                // Any interval at least one period wide covers the whole circle.
                query[k][1] = query[k][1].clone().min(&query[k][0] + p);
                let mut low = ((&self.extent[k][0] - &query[k][1]) / p).ceil();
                let high = ((&self.extent[k][1] - &query[k][0]) / p).floor();
                if low > high {
                    return Some(false);
                }
                shifts[k].clear();
                while low <= high {
                    shifts[k].push(&low * p);
                    low += Q::from_integer(1.into());
                }
            }
        }
        let mut inside = false;
        for u in &shifts[0] {
            for v in &shifts[1] {
                let shift = [u, v];
                let lifted = std::array::from_fn(|k| query[k].each_ref().map(|x| x + shift[k]));
                inside |= self.inside_lift(&lifted)?;
            }
        }
        Some(inside)
    }

    fn inside_lift(&self, query: &Box2) -> Option<bool> {
        if self
            .boxes
            .iter()
            .any(|b| (0..2).all(|k| query[k][0] <= b[k][1] && b[k][0] <= query[k][1]))
        {
            return None;
        }
        // Each physical arc deforms into its chord inside its own convex box.
        // Adjacent endpoints deform together in the intersection of their boxes.
        let (x, y) = (&query[0][0], &query[1][0]);
        let mut winding: i32 = 0;
        for (a, b) in self
            .vertices
            .iter()
            .zip(self.vertices.iter().cycle().skip(1))
        {
            let up = &a[1] <= y && y < &b[1];
            let down = &b[1] <= y && y < &a[1];
            if up || down {
                let left = (&b[0] - &a[0]) * (y - &a[1]);
                let right = (&b[1] - &a[1]) * (x - &a[0]);
                if up && left > right {
                    winding += 1;
                }
                if down && left < right {
                    winding -= 1;
                }
            }
        }
        match winding {
            0 => Some(false),
            1 | -1 => Some(true),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    mod cylinder {
        use crate as brep_core;
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/common/full_periodic_cylinder.rs"
        ));
    }
    #[allow(dead_code)]
    mod section {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../nurbs-core/tests/common/periodic_ss_wire.rs"
        ));
    }

    #[test]
    fn periodic_root_section_and_original_rim_bound_material_across_seam() {
        let model = cylinder::source();
        let surface = &model.faces[0].surface;
        let wire = section::wire_at_height(1.);
        assert_eq!(wire.edges()[0].curve().source().first(), surface);
        let q = |v| Q::from_float(v).unwrap();
        let clocks = |a, b| [[q(a), q(a)], [q(b), q(b)]];
        let mut arcs = Vec::new();
        for (lo, hi) in [(3., 4.), (0., 1.)] {
            for edge in wire.edges() {
                let u = edge.start().point().binary_parameter().unwrap();
                if lo <= u && u < hi {
                    arcs.extend(root_boxes(edge, 0, false).unwrap());
                }
            }
        }
        let generator =
            |u, a, b| crate::Curve::from_polyline(vec![vec![u, a], vec![u, b]]).unwrap();
        arcs.extend(rim_boxes(&generator(1., 0.5, 0.), clocks(0., 1.)).unwrap());
        let bottom = &model.loops[model.faces[0].outer].coedges[0].pcurve;
        for (a, b) in [(0.25, 0.), (1., 0.75)] {
            arcs.extend(rim_boxes(bottom, clocks(a, b)).unwrap());
        }
        arcs.extend(rim_boxes(&generator(3., 0., 0.5), clocks(0., 1.)).unwrap());
        let cover = ArcCover::on_surface(arcs, surface).unwrap().unwrap();
        for u in [0., 4.] {
            let probe = |v| [[q(u - 0.125), q(u + 0.125)], [q(v), q(v)]];
            assert_eq!(cover.inside(&probe(0.25)), Some(true));
            assert_eq!(cover.inside(&probe(0.75)), Some(false));
            assert_eq!(cover.inside(&probe(0.5)), None);
            assert_eq!(cover.inside(&probe(0.)), None);
        }
    }

    #[test]
    fn periodic_arc_cover_classifies_both_sides_of_seam() {
        let model = cylinder::source();
        let surface = &model.faces[0].surface;
        let rect = |x0: i32, x1: i32, y0: i32, y1: i32| {
            [
                [x0, x1].map(|v| Q::new(v.into(), 2.into())),
                [y0, y1].map(|v| Q::new(v.into(), 8.into())),
            ]
        };
        let boxes = vec![
            rect(7, 8, 2, 2),
            rect(0, 1, 2, 2),
            rect(1, 1, 2, 6),
            rect(0, 1, 6, 6),
            rect(7, 8, 6, 6),
            rect(7, 7, 2, 6),
        ];
        let cover = ArcCover::on_surface(boxes, surface).unwrap().unwrap();
        for x in [-8, 0, 8, 16] {
            let mut across = rect(x, x, 4, 4);
            let quarter = Q::new(1.into(), 4.into());
            across[0][0] -= &quarter;
            across[0][1] += &quarter;
            assert_eq!(cover.inside(&across), Some(true));
            assert_eq!(cover.inside(&rect(x, x, 2, 2)), None);
            assert_eq!(cover.inside(&rect(x + 4, x + 4, 4, 4)), Some(false));
        }
        let winding = vec![rect(0, 4, 4, 4), rect(4, 8, 4, 4)];
        assert!(ArcCover::on_surface(winding, surface).unwrap().is_none());
    }

    #[test]
    fn wide_diagonal_loop_checks_each_periodic_copy() {
        let q = |n: i32| Q::new(n.into(), 4.into());
        let rim = |a: [i32; 2], b: [i32; 2]| {
            std::array::from_fn(|k| [q(a[k].min(b[k])), q(a[k].max(b[k]))])
        };
        let mut polygon: Vec<_> = (0..=52).map(|x| [x, x]).collect();
        polygon.extend((0..=52).rev().map(|x| [x, x + 4]));
        let edges = polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .map(|(&a, &b)| rim(a, b))
            .collect();
        let cover = ArcCover::from_boxes(edges, [Some(q(16)), None])
            .unwrap()
            .unwrap();
        for x in [-14, 2, 18, 50] {
            for y in [4, 20, 36, 52] {
                assert_eq!(cover.inside(&rim([x, y], [x, y])), Some(true));
            }
            assert_eq!(cover.inside(&rim([x, 10], [x, 10])), Some(false));
            assert_eq!(cover.inside(&rim([x, 18], [x, 18])), None);
        }
        // Both coordinates wrap. Translates along each axis are clear;
        // changing the lattice can introduce a purely diagonal collision.
        let edges = || {
            polygon
                .iter()
                .zip(polygon.iter().cycle().skip(1))
                .map(|(&a, &b)| rim(a, b))
                .collect()
        };
        let cylinder = cylinder::source();
        let circle = &cylinder.faces[0].surface;
        let ring: Vec<_> = circle.control_points.iter().map(|row| &row[0]).collect();
        let surface = crate::Surface {
            degree_u: 2,
            degree_v: 2,
            periodic_u: true,
            periodic_v: true,
            knots_u: circle.knots_u.iter().map(|k| 2. * k).collect(),
            knots_v: circle.knots_u.iter().map(|k| 3. * k).collect(),
            control_points: ring
                .iter()
                .map(|u| {
                    ring.iter()
                        .map(|v| vec![(3. + v[0]) * u[0], (3. + v[0]) * u[1], v[1]])
                        .collect()
                })
                .collect(),
            weights: circle
                .weights
                .iter()
                .map(|u| circle.weights.iter().map(|v| u[0] * v[0]).collect())
                .collect(),
        };
        let torus = ArcCover::on_surface(edges(), &surface).unwrap().unwrap();
        for point in polygon.iter() {
            let u = (point[0] as f64 / 4.).rem_euclid(8.);
            let v = (point[1] as f64 / 4.).rem_euclid(12.);
            let xyz = surface.evaluate(u, v).unwrap().point;
            assert!(((xyz[0].hypot(xyz[1]) - 3.).powi(2) + xyz[2] * xyz[2] - 1.).abs() < 1e-12);
        }
        for du in [-32, 0, 32] {
            for dv in [-48, 0, 48] {
                let point = [2 + du, 4 + dv];
                assert_eq!(torus.inside(&rim(point, point)), Some(true));
                let outside = [2 + du, 10 + dv];
                assert_eq!(torus.inside(&rim(outside, outside)), Some(false));
            }
        }
        assert_eq!(torus.inside(&rim([2, 4], [98, 4])), None);
        assert!(
            ArcCover::from_boxes(edges(), [Some(q(32)), Some(q(32))])
                .unwrap()
                .is_none()
        );
        // Widen the strip until the boundary touches its translated copy.
        for vertex in &mut polygon[53..] {
            vertex[1] += 12;
        }
        let touching = polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .map(|(&a, &b)| rim(a, b))
            .collect();
        assert!(
            ArcCover::from_boxes(touching, [Some(q(16)), None])
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn restricted_rational_rim_boxes_follow_uncertain_reversed_endpoints() {
        let curve = crate::Curve {
            degree: 1,
            knots: vec![0., 0., 0.5, 1., 1.],
            control_points: vec![vec![0., 0.], vec![1., 2.], vec![2., 0.]],
            weights: vec![1., 2., 1.],
            periodic: false,
        };
        let q = |n: i32, d: i32| Q::new(n.into(), d.into());
        let clocks = [[q(3, 4), q(7, 8)], [q(1, 8), q(1, 4)]];
        let boxes = rim_boxes(&curve, clocks.clone()).unwrap();
        let contains = |b: &Box2, p: [Q; 2]| (0..2).all(|i| b[i][0] <= p[i] && p[i] <= b[i][1]);
        // Independent homogeneous linear interpolation at 7/8 and 1/8.
        assert!(contains(&boxes[0], [q(8, 5), q(4, 5)]));
        assert!(contains(boxes.last().unwrap(), [q(2, 5), q(4, 5)]));
        assert!(boxes.iter().all(|b| b[0][0] > q(0, 1) && b[0][1] < q(2, 1)));
        assert!(boxes.iter().any(|b| contains(b, [q(1, 1), q(2, 1)])));
        let mut forward = rim_boxes(&curve, [clocks[1].clone(), clocks[0].clone()]).unwrap();
        forward.reverse();
        assert_eq!(forward, boxes);
    }
}
