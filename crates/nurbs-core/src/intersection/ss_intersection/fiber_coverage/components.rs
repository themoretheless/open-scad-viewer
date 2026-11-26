//! Complete connected-component census of the original parameter root set.
//! Physical world branches, periodic quotients and branch topology differ.
use super::*;
mod discovery;
mod open_path;
pub use open_path::{OrientedFiberSpan, OrientedOpenFiberPath};
pub use discovery::{
    DiscoveredMixedFiberComponents, MixedComponentDiscoveryLimits, MixedComponentDiscoveryResult,
    MixedTransitionSearch, connect_mixed_fiber_cover_automatic,
};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiberBridgeSpec {
    pub charts: [usize; 2],
    /// Positive widths request an oriented local overlap. Exactly one fixed
    /// coordinate instead requests a source-certified point connection.
    pub domain: Box4,
}
/// A certified common parameter root at one closed coordinate. It connects
/// components but supplies no open-overlap orientation.
#[derive(Clone, Debug)]
pub struct FiberPointConnection {
    charts: [usize; 2],
    point: QualifiedFiber,
}
impl FiberPointConnection {
    pub fn charts(&self) -> [usize; 2] {
        self.charts
    }
    pub fn point(&self) -> &QualifiedFiber {
        &self.point
    }
    pub(super) fn matches(&self, other: &Self) -> bool {
        self.charts == other.charts
            && self.point.domain() == other.point.domain()
            && self.point.free_axis() == other.point.free_axis()
            && self.point.source().first() == other.point.source().first()
            && self.point.source().second() == other.point.source().second()
            && self.point.report() == other.point.report()
            && self.point.limits().max_rectangles == other.point.limits().max_rectangles
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct FiberSeparation {
    pub charts: [usize; 2],
    pub axis: usize,
    pub intervals: [[f64; 2]; 2],
}

#[derive(Clone, Debug, PartialEq)]
struct GraphFiberSeparation {
    charts: [usize; 2],
    common_root_box: Box4,
}
/// A source-certified point on a product boundary. Several charts can
/// witness the same point; chart witnesses are not a count of physical ports.
#[derive(Clone, Debug, PartialEq)]
pub struct FiberBoundaryWitness {
    pub axis: FiberAxis,
    pub upper: bool,
    pub component: usize,
    pub chart: usize,
    pub parameters: [[f64; 2]; 4],
}

#[derive(Clone, Debug)]
pub struct QualifiedFiberComponents {
    coverage: QualifiedMixedFiberCoverage,
    specs: Vec<FiberBridgeSpec>,
    transitions: Vec<QualifiedFiberTransition>,
    points: Vec<FiberPointConnection>,
    components: Vec<Vec<usize>>,
    separations: Vec<FiberSeparation>,
    graph_separations: Vec<GraphFiberSeparation>,
    rectangles: usize,
    max_rectangles: usize,
}
impl QualifiedFiberComponents {
    pub fn coverage(&self) -> &QualifiedMixedFiberCoverage {
        &self.coverage
    }
    pub fn transitions(&self) -> &[QualifiedFiberTransition] {
        &self.transitions
    }
    pub fn point_connections(&self) -> &[FiberPointConnection] {
        &self.points
    }
    pub fn components(&self) -> &[Vec<usize>] {
        &self.components
    }
    /// Compare the source point to the oriented bilinear carrier at the same
    /// projection. Material orientation of a shell is a separate input.
    pub fn compare_bilinear_carrier_side(&self, support: usize, uv: [f64; 2]) -> Option<std::cmp::Ordering> {
        mixed::BilinearExclusion::new(self.coverage.fibers()[0].source())?.oriented_side(support, uv)
    }

    pub fn simple_iso_segment_crossings(&self, support: usize, from: [f64; 2], to: [f64; 2]) -> Option<usize> {
        mixed::BilinearExclusion::new(self.coverage.fibers()[0].source())?.segment_count(support, from, to)
    }

    /// Independent count of simple roots at each native product boundary
    /// when a bilinear implicitization certifies all eight counts.
    pub fn simple_boundary_root_counts(&self) -> Option<[[usize; 2]; 4]> {
        if !self.coverage.covers_entire_surfaces() { return None; }
        mixed::BilinearExclusion::new(self.coverage.fibers()[0].source())?.boundary_counts()
    }

    /// Assign every simple boundary port to a connected component. Distinct
    /// components witness distinct roots. Equality with the independent shore
    /// count proves that no witness or port on that shore was omitted.
    pub fn complete_simple_boundary_ports(&self) -> Option<Vec<Vec<FiberBoundaryWitness>>> {
        let counts = self.simple_boundary_root_counts()?;
        let mut ports = vec![Vec::new(); self.components.len()];
        for axis in [FiberAxis::FirstU, FiberAxis::FirstV, FiberAxis::SecondU, FiberAxis::SecondV] {
            for upper in [false, true] {
                let mut witnesses = self.boundary_witnesses(axis, upper);
                witnesses.dedup_by_key(|w| w.component);
                if witnesses.len() != counts[axis.index()][usize::from(upper)] { return None; }
                for witness in witnesses {
                    ports[witness.component].push(witness);
                }
            }
        }
        Some(ports)
    }

    /// Components with a certified root on the given product boundary.
    /// A uniform fiber contains a root at every station of its closed free
    /// interval, including its endpoints. A dependent-coordinate interval
    /// merely touching the boundary supplies no such existence witness.
    pub fn components_reaching_boundary(&self, axis: FiberAxis, upper: bool) -> Vec<usize> {
        let mut components: Vec<_> = self.boundary_witnesses(axis, upper)
            .into_iter().map(|w| w.component).collect();
        components.dedup();
        components
    }

    /// UV enclosures on both original supports, in original parameter order.
    pub fn boundary_witnesses(&self, axis: FiberAxis, upper: bool) -> Vec<FiberBoundaryWitness> {
        let end = usize::from(upper);
        let k = axis.index();
        let boundary = self.coverage.domain()[k][end];
        let mut witnesses = Vec::new();
        for (component, charts) in self.components.iter().enumerate() {
            for &chart in charts {
                let fiber = &self.coverage.fibers()[chart];
                if fiber.free_axis() != axis || fiber.domain()[k][end] != boundary {
                    continue;
                }
                // Uniform existence and uniqueness apply to both closed clock
                // endpoints. The full chart box is valid even without a tighter image.
                let mut parameters = fiber.domain();
                if let Some(bounds) = root_box(fiber) {
                    for (range, image) in parameters.iter_mut().zip(bounds) {
                        range[0] = range[0].max(image[0]);
                        range[1] = range[1].min(image[1]);
                    }
                }
                parameters[k] = [boundary; 2];
                witnesses.push(FiberBoundaryWitness { axis, upper, component, chart, parameters });
            }
        }
        witnesses
    }
    /// Rebuild a singleton root on the original carriers for trim endpoint use.
    pub fn qualify_boundary_point(
        &self, witness: &FiberBoundaryWitness, limits: FiberLimits,
    ) -> Result<QualifiedFiber> {
        check(self.boundary_witnesses(witness.axis, witness.upper).contains(witness),
            "Boundary witness does not match this component census")?;
        let chart = &self.coverage.fibers()[witness.chart];
        let clock = witness.axis.index();
        let mut domain = chart.domain();
        domain[clock] = witness.parameters[clock];
        chart.source().certify(domain, witness.axis, limits)?.into_fiber()
            .ok_or_else(|| crate::input("Boundary endpoint singleton root remains unproved"))
    }

    /// Bounds of every root of a certified chart, intersected with its own domain.
    pub fn chart_root_bounds(&self, index: usize) -> Option<[[f64; 2]; 4]> {
        let chart = self.coverage.fibers().get(index)?;
        let image = root_box(chart)?;
        Some(std::array::from_fn(|k| [
            chart.domain()[k][0].max(image[k][0]), chart.domain()[k][1].min(image[k][1]),
        ]))
    }
    pub fn separations(&self) -> &[FiberSeparation] {
        &self.separations
    }
    pub fn rectangles(&self) -> usize {
        self.rectangles
    }
    pub fn reverify(&self) -> Result<()> {
        let fresh = connect_mixed_fiber_cover(&self.coverage, &self.specs, self.max_rectangles)?;
        let fresh = fresh
            .components
            .ok_or_else(|| crate::input("Original parameter component census remains unproved"))?;
        check(
            self.components == fresh.components
                && self.separations == fresh.separations
                && self.graph_separations == fresh.graph_separations
                && self.rectangles == fresh.rectangles
                && self.transitions.len() == fresh.transitions.len()
                && self.points.len() == fresh.points.len()
                && self
                    .points
                    .iter()
                    .zip(&fresh.points)
                    .all(|(a, b)| a.matches(b))
                && self
                    .transitions
                    .iter()
                    .zip(&fresh.transitions)
                    .all(|(a, b)| a.matches(b)),
            "Original component/transition/separation census or shared work changed",
        )
    }
}
pub struct FiberComponentsResult {
    components: Option<QualifiedFiberComponents>,
    reason: &'static str,
    rectangles: usize,
    unresolved_pair: Option<[usize; 2]>,
}
impl FiberComponentsResult {
    pub fn components(&self) -> Option<&QualifiedFiberComponents> {
        self.components.as_ref()
    }
    pub fn into_components(self) -> Option<QualifiedFiberComponents> {
        self.components
    }
    pub fn reason(&self) -> &'static str {
        self.reason
    }
    pub fn rectangles(&self) -> usize {
        self.rectangles
    }
}
fn root_box(f: &QualifiedFiber) -> Option<Box4> {
    let image = f.report().root_image?;
    let mut box4 = f.domain();
    let mut j = 0;
    for a in 0..4 {
        if a != f.free_axis().index() {
            box4[a] = image[j];
            j += 1;
        }
    }
    Some(box4)
}

fn point_box_in_charts(first: &QualifiedFiber, second: &QualifiedFiber, domain: Box4, axis: usize) -> bool {
    let contains = |k: usize, range: [f64; 2]| {
        [first, second].iter().all(|chart| {
            let [lo, hi] = chart.domain()[k];
            lo <= range[0] && range[0] <= range[1] && range[1] <= hi
        })
    };
    let paired = (axis + 2) % 4;
    if !(0..4).filter(|&k| k != paired).all(|k| contains(k, domain[k])) {
        return false;
    }
    if contains(paired, domain[paired]) {
        return true;
    }
    // The solver may need room across a chart boundary for strict inclusion.
    // Exact affine projection still puts the root's matching coordinate in
    // both original charts. Every other coordinate stays in their common box.
    mixed::AffineGraphExclusion::new(first.source())
        .and_then(|proof| proof.matching_parameter(axis, domain[axis][0]))
        .is_ok_and(|mapped| contains(paired, mapped))
}
/// Prove connected components of the complete original PARAMETER root set.
/// Every chart root graph is compact and connected by original uniform
/// contraction on its closed interval. Source-owned bridges prove connections.
/// ALL chart pairs in DIFFERENT graph components must have strictly disjoint
/// original root enclosures; no omitted pair is inferred from graph structure.
/// Complete root coverage then makes these finite disjoint connected unions
/// exactly the parameter connected components of the requested product domain.
/// No physical embedding, periodic quotient, branch degree or cycle claim.
/// Coverage replay and every bridge share one original rectangle allowance.
pub fn connect_mixed_fiber_cover(
    coverage: &QualifiedMixedFiberCoverage,
    specs: &[FiberBridgeSpec],
    max_rectangles: usize,
) -> Result<FiberComponentsResult> {
    check(
        (1..=100000).contains(&max_rectangles) && specs.len() <= 256,
        "Invalid component proof work/bridge budget",
    )?;
    let fs = coverage.fibers();
    check(
        specs.iter().all(|s| {
            s.charts[0] < fs.len() && s.charts[1] < fs.len() && s.charts[0] != s.charts[1]
        }),
        "Component bridge references a missing or identical original chart",
    )?;
    let mut out = FiberComponentsResult {
        components: None,
        reason: "original-coverage-replay-unproven",
        rectangles: 0,
        unresolved_pair: None,
    };
    let mut work = Work {
        used: 0,
        max: max_rectangles,
    };
    if coverage.replay(&mut work).is_err() {
        out.rectangles = work.used;
        return Ok(out);
    }
    let mut transitions = Vec::with_capacity(specs.len());
    let mut points = Vec::new();
    let mut labels = (0..fs.len()).collect::<Vec<_>>();
    for spec in specs {
        if work.used == work.max {
            out.reason = "bridge-work-unproven";
            out.rectangles = work.used;
            return Ok(out);
        }
        let singleton = (0..4)
            .filter(|&k| spec.domain[k][0] == spec.domain[k][1])
            .collect::<Vec<_>>();
        if singleton.len() == 1 {
            let axis = singleton[0];
            check(
                (0..4).all(|k| {
                    spec.domain[k].iter().all(|v| v.is_finite())
                        && spec.domain[k][0] <= spec.domain[k][1]
                        && (k == axis || spec.domain[k][0] < spec.domain[k][1])
                }) && point_box_in_charts(&fs[spec.charts[0]], &fs[spec.charts[1]], spec.domain, axis),
                "Point bridge must prove membership in both original charts with one fixed coordinate",
            )?;
            let axis = [
                FiberAxis::FirstU,
                FiberAxis::FirstV,
                FiberAxis::SecondU,
                FiberAxis::SecondV,
            ][axis];
            let r = fs[spec.charts[0]].source().certify(
                spec.domain,
                axis,
                FiberLimits {
                    max_rectangles: work.max - work.used,
                    preconditioner: None,
                },
            )?;
            work.used += r.report().rectangles;
            let Some(point) = r.into_fiber() else {
                out.reason = "original-point-bridge-unproven";
                out.rectangles = work.used;
                return Ok(out);
            };
            points.push(FiberPointConnection {
                charts: spec.charts,
                point,
            });
        } else {
            let r = qualify_fiber_transition(
                &fs[spec.charts[0]],
                &fs[spec.charts[1]],
                spec.domain,
                work.max - work.used,
            )?;
            work.used += r.rectangles();
            let Some(proof) = r.into_transition() else {
                out.reason = "original-bridge-unproven";
                out.rectangles = work.used;
                return Ok(out);
            };
            transitions.push(proof);
        }
        let a = labels[spec.charts[0]];
        let b = labels[spec.charts[1]];
        let low = a.min(b);
        let high = a.max(b);
        for label in &mut labels {
            if *label == high {
                *label = low;
            }
        }
    }
    out.rectangles = work.used;
    out.reason = "cross-component-root-contact-unproven";
    let mut separations = Vec::new();
    let mut graph_separations = Vec::new();
    let mut affine = None;
    let bilinear = std::cell::OnceCell::new();
    for i in 0..fs.len() {
        for j in i + 1..fs.len() {
            if labels[i] != labels[j] {
                let (Some(a), Some(b)) = (root_box(&fs[i]), root_box(&fs[j])) else {
                    out.unresolved_pair = Some([i, j]);
                    return Ok(out);
                };
                let Some(axis) = (0..4).find(|&k| a[k][1] < b[k][0] || b[k][1] < a[k][0]) else {
                    if work.used == work.max {
                        out.unresolved_pair = Some([i, j]);
                        return Ok(out);
                    }
                    let common_root_box = std::array::from_fn(|k| {
                        [a[k][0].max(b[k][0]), a[k][1].min(b[k][1])]
                    });
                    let projection = affine.get_or_insert_with(|| {
                        mixed::AffineGraphExclusion::new(fs[i].source()).ok()
                    });
                    let allowance = (work.max - work.used).min(128);
                    let (separated, used) = projection.as_ref().map_or((false, 1), |proof| {
                        proof.excludes_subdivided(common_root_box, allowance)
                            .unwrap_or((false, allowance))
                    });
                    work.used += used;
                    let separated = separated || (work.used < work.max && {
                        let proof = bilinear.get_or_init(|| mixed::BilinearExclusion::new(fs[i].source()));
                        proof.as_ref().is_some_and(|proof| {
                            work.used += 1;
                            proof.excludes(common_root_box)
                        })
                    });
                    out.rectangles = work.used;
                    if !separated {
                        out.unresolved_pair = Some([i, j]);
                        return Ok(out);
                    }
                    graph_separations.push(GraphFiberSeparation { charts: [i, j], common_root_box });
                    continue;
                };
                separations.push(FiberSeparation {
                    charts: [i, j],
                    axis,
                    intervals: [a[axis], b[axis]],
                });
            }
        }
    }
    let components = (0..fs.len())
        .filter(|&i| labels[i] == i)
        .map(|i| (0..fs.len()).filter(|&j| labels[j] == i).collect())
        .collect();
    out.reason = "complete-original-parameter-components";
    out.components = Some(QualifiedFiberComponents {
        coverage: coverage.clone(),
        specs: specs.to_vec(),
        transitions,
        points,
        components,
        separations,
        graph_separations,
        rectangles: work.used,
        max_rectangles,
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_component_and_separation_receipts_cannot_be_relabelled() {
        let a = Surface {
            degree_u: 1,
            degree_v: 2,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points: [0.25, 0.5]
                .into_iter()
                .map(|x| {
                    (0..3)
                        .map(|j| vec![x, j as f64 / 2., [0.1875, -0.3125, 0.1875][j]])
                        .collect()
                })
                .collect(),
            weights: vec![vec![1.; 3]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let b = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let source = FiberSources::new(&a, &b).unwrap();
        let fs = [([0.2, 0.3], [0.1, 0.4]), ([0.7, 0.8], [0.6, 0.9])]
            .into_iter()
            .map(|(v, t)| {
                source
                    .certify(
                        [[0., 1.], v, [0.2, 0.55], t],
                        FiberAxis::FirstU,
                        FiberLimits::default(),
                    )
                    .unwrap()
                    .into_fiber()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let cover = cover_mixed_fiber_surfaces(&fs, CoverageLimits::default())
            .unwrap()
            .into_coverage()
            .unwrap();
        let owner = connect_mixed_fiber_cover(&cover, &[], 100000)
            .unwrap()
            .into_components()
            .unwrap();
        owner.reverify().unwrap();
        let mut bad = owner.clone();
        bad.components = vec![vec![0, 1]];
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.components[0].clear();
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.separations.clear();
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.separations[0].intervals[0][0] -= 0.01;
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.separations[0].charts = [0, 0];
        assert!(bad.reverify().is_err());
        let mut bad = owner;
        bad.rectangles -= 1;
        assert!(bad.reverify().is_err());
    }
}
