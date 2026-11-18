//! Exact open traversal of a connected, completely covered original root set.
use super::*;
use crate::ss_intersection::{
    OriginalSsCurveLimits, OriginalSsRootCurve, OriginalSsRootEdge, OriginalSsRootPoint,
    bind_original_ss_port,
};
use std::sync::Arc;

fn selector(fiber: &QualifiedFiber, parameter: f64) -> Result<Arc<OriginalSsRootPoint>> {
    let curve = Arc::new(OriginalSsRootCurve::from_native(fiber.clone()));
    Ok(Arc::new(OriginalSsRootPoint::new(curve, parameter)?))
}

/// Walk from one product-boundary root to the other, retaining exact shared
/// selectors. Repeated charts and unproved local continuation refuse.
/// Every interior chart endpoint has a proved neighborhood on both sides.
/// Together with local root uniqueness and the complete connected atlas,
/// this gives a compact parameter arc with exactly the two boundary ports.
/// The oriented walk cannot stop at any other endpoint.
/// Rectangle allowances apply separately to the two endpoint censuses
/// and to the shared transition search. World embedding additionally requires
/// injective supports or an independent self-intersection proof.
pub fn order_discovered_open_fiber_arc(
    owner: &QualifiedDiscoveredFiberComponents,
    component: usize,
    max_rectangles: usize,
    limits: OriginalSsCurveLimits,
) -> Result<Vec<OriginalSsRootEdge>> {
    owner.reverify()?;
    let ports = owner.boundary_ports(component, max_rectangles)?;
    check(
        ports.len() == 2,
        "An open traversal requires two distinct boundary roots",
    )?;
    let continuations = owner.endpoint_continuations(component, max_rectangles)?;
    let atlas = owner.owner();
    let fibers = atlas.fibers();
    let product = atlas.domain();
    let mut chart = ports[0].chart;
    let axis = ports[0].point.free_axis().index();
    let start_parameter = ports[0].point.domain()[axis][0];
    let mut forward = start_parameter == product[axis][0];
    let mut start = selector(&fibers[chart], start_parameter)?;
    let mut visited = vec![false; fibers.len()];
    let mut edges = Vec::new();
    let mut remaining = max_rectangles;
    loop {
        check(!visited[chart], "Open traversal revisited a chart")?;
        visited[chart] = true;
        let fiber = &fibers[chart];
        let free = fiber.free_axis().index();
        let end = usize::from(forward);
        let parameter = fiber.domain()[free][end];
        let at_boundary = parameter == product[free][end];
        let finish = if at_boundary {
            let target = &ports[1].point;
            let target_axis = target.free_axis().index();
            check(
                target_axis == free && target.domain()[target_axis][0] == parameter,
                "Open traversal reached the wrong product boundary",
            )?;
            selector(&fibers[ports[1].chart], parameter)?
        } else {
            selector(fiber, parameter)?
        };
        let curve = Arc::new(OriginalSsRootCurve::from_native(fiber.clone()));
        let edge = OriginalSsRootEdge::new(
            bind_original_ss_port(start, curve.clone(), [0; 4], limits)?,
            bind_original_ss_port(finish.clone(), curve, [0; 4], limits)?,
        )?;
        check(
            edge.forward() == forward,
            "Open traversal endpoint order disagrees with chart",
        )?;
        edges.push(edge);
        if at_boundary {
            return Ok(edges);
        }
        let next = continuations
            .iter()
            .find(|link| link.chart == chart && link.end == end)
            .ok_or_else(|| crate::input("Open traversal lost an endpoint continuation"))?
            .next;
        if fiber.free_axis() != fibers[next].free_axis() {
            forward = continuation_direction(fiber, &fibers[next], forward, &mut remaining)?;
        }
        chart = next;
        start = finish;
    }
}

/// An open parameter arc embedded in the original world geometry.
/// Exact world points cannot repeat because both original UV charts are
/// globally injective on their parts of the covered product.
pub struct QualifiedEmbeddedOpenFiberArc {
    owner: Arc<QualifiedDiscoveredFiberComponents>,
    component: usize,
    limits: OriginalSsCurveLimits,
    max_rectangles: usize,
    edges: Vec<OriginalSsRootEdge>,
}
impl QualifiedEmbeddedOpenFiberArc {
    pub fn qualify(
        owner: Arc<QualifiedDiscoveredFiberComponents>,
        component: usize,
        max_rectangles: usize,
        limits: OriginalSsCurveLimits,
    ) -> Result<Self> {
        let atlas = owner.owner();
        let domain = atlas.domain();
        for (surface, uv) in [
            (atlas.source().first(), [domain[0], domain[1]]),
            (atlas.source().second(), [domain[2], domain[3]]),
        ] {
            let proof = crate::surface_injectivity::certify_on_refined(surface, uv, 4096, 2)?;
            check(
                proof.proven,
                "Embedded open arc needs both original support injections",
            )?;
        }
        let edges = order_discovered_open_fiber_arc(&owner, component, max_rectangles, limits)?;
        Ok(Self {
            owner,
            component,
            limits,
            max_rectangles,
            edges,
        })
    }

    pub fn edges(&self) -> &[OriginalSsRootEdge] {
        &self.edges
    }

    pub fn reverify(&self) -> Result<()> {
        let fresh = Self::qualify(
            self.owner.clone(),
            self.component,
            self.max_rectangles,
            self.limits,
        )?;
        check(
            fresh.edges.len() == self.edges.len(),
            "Embedded SS arc edge count changed",
        )?;
        for (stored, replay) in self.edges.iter().zip(&fresh.edges) {
            stored.reverify()?;
            check(
                stored.curve().same_definition(replay.curve())?
                    && stored.forward() == replay.forward()
                    && stored.start().parameter_bounds() == replay.start().parameter_bounds()
                    && stored.end().parameter_bounds() == replay.end().parameter_bounds(),
                "Embedded SS arc graph, endpoints or direction changed",
            )?;
        }
        Ok(())
    }
}

fn continuation_direction(
    source: &QualifiedFiber,
    target: &QualifiedFiber,
    forward: bool,
    remaining: &mut usize,
) -> Result<bool> {
    let from = source.domain();
    let to = target.domain();
    let axis = source.free_axis().index();
    let exit = from[axis][usize::from(forward)];
    let mut inner = from[axis][usize::from(!forward)];
    let common: Box4 =
        std::array::from_fn(|k| [from[k][0].max(to[k][0]), from[k][1].min(to[k][1])]);
    for _ in 0..24 {
        inner = inner * 0.5 + exit * 0.5;
        let range = [inner.min(exit), inner.max(exit)];
        if inner == exit || *remaining == 0 {
            break;
        }
        if range[0] < common[axis][0] || range[1] > common[axis][1] {
            continue;
        }
        let mut bridge = common;
        bridge[axis] = range;
        if bridge.iter().any(|d| d[0] >= d[1]) {
            break;
        }
        // The overlap includes the exit itself. A bridge elsewhere in the
        // common box cannot establish the direction at this junction.
        let result = qualify_fiber_transition(source, target, bridge, *remaining)?;
        *remaining -= result.rectangles();
        if let Some(proof) = result.into_transition() {
            return Ok(forward == (proof.orientation() == TransitionOrientation::Forward));
        }
    }
    Err(crate::input(
        "Direction at the original chart endpoint remains unproved",
    ))
}
