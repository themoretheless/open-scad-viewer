//! Closed, ordered convex enclosures of trimmed arcs in a lifted UV chart.
use super::*;
use num_rational::BigRational as Q;
type Box2 = [[Q; 2]; 2];

pub(crate) struct ArcCover {
    periods: [Option<Q>; 2],
    extent: Box2,
    boxes: Vec<Box2>,
    vertices: Vec<[Q; 2]>,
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

