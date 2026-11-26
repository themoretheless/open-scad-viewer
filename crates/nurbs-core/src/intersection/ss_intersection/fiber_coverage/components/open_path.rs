//! A sequence of chart arcs with shared original-root selectors at its joins.
use super::*;
use crate::ss_intersection::{
    OriginalSsCurveLimits, OriginalSsRootCurve, OriginalSsRootEdge, OriginalSsRootPoint,
    bind_original_ss_port,
};
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub struct OrientedFiberSpan {
    pub chart: usize,
    pub forward: bool,
    fiber: QualifiedFiber,
}

#[derive(Clone, Debug)]
pub struct OrientedOpenFiberPath {
    spans: Vec<OrientedFiberSpan>,
    ports: Vec<QualifiedFiber>,
}
impl OrientedOpenFiberPath {
    pub fn spans(&self) -> &[OrientedFiberSpan] {
        &self.spans
    }
    /// Match the source-owned charts before using component labels from a census.
    pub fn component_in(&self, owner: &QualifiedFiberComponents) -> Option<usize> {
        owner.components().iter().position(|charts| self.spans.iter().all(|span| {
            charts.contains(&span.chart) && {
                let f = &owner.coverage().fibers()[span.chart];
                f.domain() == span.fiber.domain() && f.free_axis() == span.fiber.free_axis()
                    && f.source().first() == span.fiber.source().first()
                    && f.source().second() == span.fiber.source().second()
            }
        }))
    }
    pub fn ports(&self) -> &[QualifiedFiber] {
        &self.ports
    }

    /// Original root edges with the same selector object on both incident ends.
    pub fn root_edges(&self, limits: OriginalSsCurveLimits) -> Result<Vec<OriginalSsRootEdge>> {
        use std::sync::Arc;
        let selectors = self
            .ports
            .iter()
            .map(|p| {
                let clock = p.domain()[p.free_axis().index()];
                check(
                    clock[0] == clock[1],
                    "Open trim port needs a singleton clock",
                )?;
                let curve = Arc::new(OriginalSsRootCurve::from_native(p.clone()));
                OriginalSsRootPoint::new(curve, clock[0]).map(Arc::new)
            })
            .collect::<Result<Vec<_>>>()?;
        self.spans
            .iter()
            .zip(selectors.windows(2))
            .map(|(span, ends)| {
                let target = Arc::new(OriginalSsRootCurve::from_native(span.fiber.clone()));
                let bind = |i: usize| {
                    bind_original_ss_port(ends[i].clone(), target.clone(), [0; 4], limits)
                };
                let edge = OriginalSsRootEdge::new(bind(0)?, bind(1)?)?;
                check(
                    edge.forward() == span.forward,
                    "Original trim edge direction changed",
                )?;
                Ok(edge)
            })
            .collect()
    }

    pub fn world_station(
        &self,
        span: usize,
        fraction: f64,
        limits: FiberLimits,
    ) -> Result<[[f64; 2]; 3]> {
        let uv = self.parameter_station(span, fraction, limits)?;
        self.spans[span].fiber.source().root_world_bounds(uv)
    }

    /// Bound both native UV pairs at a fraction of the span's oriented
    /// chart clock. Adjacent spans share the exact same endpoint selector.
    pub fn parameter_station(
        &self,
        span: usize,
        fraction: f64,
        limits: FiberLimits,
    ) -> Result<Box4> {
        use crate::numerics::distance_bounds::Interval;
        let fiber = &self
            .spans
            .get(span)
            .ok_or_else(|| crate::input("Invalid open path span"))?
            .fiber;
        check(
            (0.0..=1.0).contains(&fraction),
            "Invalid open path station fraction",
        )?;
        let bounds = |point: &QualifiedFiber| -> Result<Box4> {
            let image =
                root_box(point).ok_or_else(|| crate::input("Missing original root bounds"))?;
            Ok(std::array::from_fn(|k| {
                [
                    image[k][0].max(point.domain()[k][0]),
                    image[k][1].min(point.domain()[k][1]),
                ]
            }))
        };
        let a = bounds(&self.ports[span])?;
        let b = bounds(&self.ports[span + 1])?;
        if fraction == 0. {
            return Ok(a);
        }
        if fraction == 1. {
            return Ok(b);
        }
        let k = fiber.free_axis().index();
        let t = Interval::point(fraction);
        let clock = Interval::new(a[k][0], a[k][1])?
            .mul(Interval::point(1.).sub(t)?)?
            .add(Interval::new(b[k][0], b[k][1])?.mul(t)?)?;
        let mut domain = fiber.domain();
        let clock = clock.intersect(domain[k][0], domain[k][1])?;
        domain[k] = [clock.lo, clock.hi];
        let station = fiber
            .source()
            .certify(domain, fiber.free_axis(), limits)?
            .into_fiber()
            .ok_or_else(|| crate::input("Open path station remains unproved"))?;
        bounds(&station)
    }
}

impl QualifiedFiberComponents {
    pub fn oriented_open_path(
        &self,
        component: usize,
        limits: FiberLimits,
    ) -> Result<OrientedOpenFiberPath> {
        let ports = self
            .complete_simple_boundary_ports()
            .ok_or_else(|| crate::input("Incomplete boundary census for open path"))?;
        let [start, end] = ports.get(component).map(Vec::as_slice).unwrap_or_default() else {
            return Err(crate::input(
                "Open path requires two distinct certified boundary ports",
            ));
        };
        let mut parent = vec![None; self.coverage.fibers().len()];
        let mut pending = VecDeque::from([start.chart]);
        while let Some(from) = pending.pop_front() {
            if from == end.chart {
                break;
            }
            for (index, spec) in self.specs.iter().enumerate() {
                let [a, b] = spec.charts;
                let to = if a == from {
                    b
                } else if b == from {
                    a
                } else {
                    continue;
                };
                if to != start.chart && parent[to].is_none() {
                    parent[to] = Some((from, index));
                    pending.push_back(to);
                }
            }
        }
        let mut route = Vec::new();
        let mut at = end.chart;
        while at != start.chart {
            let (from, edge) =
                parent[at].ok_or_else(|| crate::input("Missing original path bridge"))?;
            route.push((from, edge));
            at = from;
        }
        route.reverse();
        let mut points = vec![self.qualify_boundary_point(start, limits)?];
        let mut transitions = Vec::new();
        for &(_, edge) in &route {
            let spec = &self.specs[edge];
            let mut domain = spec.domain;
            let chart = &self.coverage.fibers()[spec.charts[0]];
            let (point, orientation) = if domain.iter().any(|r| r[0] == r[1]) {
                let point = self
                    .points
                    .iter()
                    .find(|p| p.charts == spec.charts && p.point.domain() == domain)
                    .ok_or_else(|| crate::input("Missing singleton path bridge"))?;
                (point.point.clone(), None)
            } else {
                let proof = self
                    .transitions
                    .iter()
                    .find(|t| {
                        t.bridge().domain() == domain
                            && t.first().domain() == chart.domain()
                            && t.first().free_axis() == chart.free_axis()
                            && t.second().domain()
                                == self.coverage.fibers()[spec.charts[1]].domain()
                            && t.second().free_axis()
                                == self.coverage.fibers()[spec.charts[1]].free_axis()
                    })
                    .ok_or_else(|| crate::input("Missing oriented path bridge"))?;
                let k = chart.free_axis().index();
                let mid = domain[k][0] * 0.5 + domain[k][1] * 0.5;
                domain[k] = [mid; 2];
                let point = chart
                    .source()
                    .certify(domain, chart.free_axis(), limits)?
                    .into_fiber()
                    .ok_or_else(|| crate::input("Unproven open path junction"))?;
                (point, Some(proof.orientation()))
            };
            points.push(point);
            transitions.push(orientation);
        }
        points.push(self.qualify_boundary_point(end, limits)?);
        let mut spans = Vec::new();
        for (i, chart) in route.iter().map(|p| p.0).chain(Some(end.chart)).enumerate() {
            let axis = self.coverage.fibers()[chart].free_axis().index();
            let range = |point: &QualifiedFiber| -> Result<[f64; 2]> {
                let image = root_box(point)
                    .ok_or_else(|| crate::input("Missing path station bounds"))?[axis];
                let r = point.domain()[axis];
                Ok([image[0].max(r[0]), image[1].min(r[1])])
            };
            let a = range(&points[i])?;
            let b = range(&points[i + 1])?;
            check(
                a[1] < b[0] || b[1] < a[0],
                "Open path stations have unproved order",
            )?;
            spans.push(OrientedFiberSpan {
                chart,
                fiber: self.coverage.fibers()[chart].clone(),
                forward: a[1] < b[0],
            });
        }
        for (join, pair) in transitions.iter().zip(spans.windows(2)) {
            let aligned = match join {
                Some(orientation) => *orientation == TransitionOrientation::Forward,
                None if self.coverage.fibers()[pair[0].chart].free_axis()
                    == self.coverage.fibers()[pair[1].chart].free_axis() =>
                {
                    true
                }
                None => pair[0].fiber.aligned_clock_at_shared_root(&pair[1].fiber)?,
            };
            check(
                aligned == (pair[0].forward == pair[1].forward),
                "Open path reverses at junction",
            )?;
        }
        Ok(OrientedOpenFiberPath {
            spans,
            ports: points,
        })
    }
}
