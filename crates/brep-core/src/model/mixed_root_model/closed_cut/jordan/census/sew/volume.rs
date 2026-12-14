//! Outward original-source flux on complete root-trimmed domains. Unknown
//! cells keep a full pointwise [0,1] mask; failed children never erase parents.
use super::*;
use nurbs_core::interval_eval::Interval as I;
use std::collections::BinaryHeap;
mod domain;
#[derive(Clone, Copy)]
pub struct RootBoundaryVolumeLimits {
    pub axis: usize,
    pub origin: f64,
    pub absolute_error: f64,
    pub cells: usize,
    pub spans: usize,
    pub arc_subdivisions: usize,
    pub band_queries: usize,
    pub winding_queries: usize,
    pub winding: ss::OriginalSsWindingLimits,
    pub geometry: ss::OriginalSsCurveLimits,
}
impl Default for RootBoundaryVolumeLimits {
    fn default() -> Self {
        Self {
            axis: 2,
            origin: 0.,
            absolute_error: 1e-4,
            cells: 16384,
            spans: 32768,
            arc_subdivisions: 8,
            band_queries: 16384,
            winding_queries: 1024,
            winding: Default::default(),
            geometry: Default::default(),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct RootBoundaryVolumeReport {
    pub signed_bounds: Option<[f64; 2]>,
    pub accuracy_proven: bool,
    pub cells: usize,
    pub spans: usize,
    pub band_queries: usize,
    pub winding_queries: usize,
    pub seeds: usize,
    pub propagations: usize,
    pub reason: &'static str,
}
struct Node {
    face: usize,
    rectangle: [[f64; 2]; 2],
    bound: I,
    parent: Option<usize>,
    children: Option<[usize; 2]>,
}
#[derive(Clone, Copy)]
struct Priority {
    width: f64,
    index: usize,
}
impl PartialEq for Priority {
    fn eq(&self, b: &Self) -> bool {
        self.width.total_cmp(&b.width).is_eq() && self.index == b.index
    }
}
impl Eq for Priority {}
impl PartialOrd for Priority {
    fn partial_cmp(&self, b: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(b))
    }
}
impl Ord for Priority {
    fn cmp(&self, b: &Self) -> std::cmp::Ordering {
        self.width
            .total_cmp(&b.width)
            .then(self.index.cmp(&b.index))
    }
}
fn evaluate(
    topology: &MixedTopology,
    faces: &[brep_topology::FaceUse],
    domains: &mut domain::Domains,
    face: usize,
    rectangle: [[f64; 2]; 2],
    limits: RootBoundaryVolumeLimits,
    out: &mut RootBoundaryVolumeReport,
) -> Result<Option<I>> {
    if out.cells == limits.cells || out.spans == limits.spans {
        return Ok(None);
    }
    out.cells += 1;
    let surface = &topology.faces[faces[face].face].surface;
    let flux = nurbs_core::surface_flux::bound(
        surface,
        rectangle,
        limits.axis,
        limits.origin,
        (limits.spans - out.spans).min(100000),
    )?;
    out.spans += flux.spans;
    let Some(flux) = flux.bound else {
        return Ok(None);
    };
    if flux.density == [0., 0.] {
        return Ok(Some(I::point(0.)));
    }
    let area = I::point(rectangle[0][1])
        .sub(I::point(rectangle[0][0]))?
        .mul(I::point(rectangle[1][1]).sub(I::point(rectangle[1][0]))?)?;
    let mut bound = I::new(flux.density[0].min(0.), flux.density[1].max(0.))?.mul(area)?;
    match domains.classify(face, rectangle, limits, out)? {
        Some(true) => bound = I::new(flux.integral[0], flux.integral[1])?,
        Some(false) => bound = I::point(0.),
        None => {}
    }
    if faces[face].reversed {
        bound = I::new(-bound.hi, -bound.lo)?;
    }
    Ok(Some(bound))
}
impl QualifiedPairedRootBoundary {
    pub fn volume_bounds(
        &self,
        limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        let topology = self.model.topology();
        let faces = topology.shells[0]
            .faces
            .as_slice()
            .try_into()
            .map_err(|_| unproved("Expected two paired root faces"))?;
        root_shell_volume(topology, faces, limits)
    }
}

pub(super) fn root_shell_volume(
    topology: &MixedTopology,
    faces: &[brep_topology::FaceUse; 2],
    limits: RootBoundaryVolumeLimits,
) -> Result<RootBoundaryVolumeReport> {
    shell_volume(topology, faces, None, limits)
}

pub(super) fn shell_volume(
    topology: &MixedTopology,
    faces: &[brep_topology::FaceUse],
    rational_tolerance: Option<f64>,
    limits: RootBoundaryVolumeLimits,
) -> Result<RootBoundaryVolumeReport> {
    if limits.axis >= 3
        || !limits.origin.is_finite()
        || !limits.absolute_error.is_finite()
        || limits.absolute_error <= 0.
        || !(2..=1000000).contains(&limits.cells)
        || !(2..=1000000).contains(&limits.spans)
        || !(1..=64).contains(&limits.arc_subdivisions)
        || !limits.arc_subdivisions.is_power_of_two()
        || limits.band_queries > 1000000
        || limits.winding_queries > 65536
    {
        return Err(unproved("Invalid root-boundary volume work or accuracy"));
    }
    let mut out = RootBoundaryVolumeReport {
        signed_bounds: None,
        accuracy_proven: false,
        cells: 0,
        spans: 0,
        band_queries: 0,
        winding_queries: 0,
        seeds: 0,
        propagations: 0,
        reason: "root-band-work-unproved",
    };
    let Some(mut domains) =
        domain::Domains::from_shell(topology, faces, rational_tolerance, limits, &mut out)?
            .map(domain::Domains::for_flux)
    else {
        return Ok(out);
    };
    let mut nodes = Vec::new();
    let mut heap = BinaryHeap::new();
    for face in 0..faces.len() {
        let rectangle = domains.roots[face];
        let Some(bound) = evaluate(
            topology,
            faces,
            &mut domains,
            face,
            rectangle,
            limits,
            &mut out,
        )?
        else {
            out.reason = "initial-flux-work-unproved";
            return Ok(out);
        };
        let index = nodes.len();
        nodes.push(Node {
            face,
            rectangle,
            bound,
            parent: None,
            children: None,
        });
        heap.push(Priority {
            width: bound.hi - bound.lo,
            index,
        });
    }
    loop {
        let total = nodes[..faces.len()]
            .iter()
            .try_fold(I::point(0.), |sum, node| sum.add(node.bound))?;
        out.signed_bounds = Some([total.lo, total.hi]);
        if (total.hi - total.lo).next_up() <= limits.absolute_error {
            out.accuracy_proven = true;
            out.reason = "complete-root-domain-flux";
            break;
        }
        let Some(priority) = heap.pop() else {
            out.reason = "root-domain-refinement-unproved";
            break;
        };
        let node = &nodes[priority.index];
        let face = node.face;
        let rectangle = node.rectangle;
        let axis = if rectangle[0][1] - rectangle[0][0] >= rectangle[1][1] - rectangle[1][0] {
            0
        } else {
            1
        };
        let mid = rectangle[axis][0] * 0.5 + rectangle[axis][1] * 0.5;
        if !(rectangle[axis][0] < mid && mid < rectangle[axis][1]) {
            out.reason = "root-flux-subdivision-unrepresentable";
            break;
        }
        let mut a = rectangle;
        let mut b = rectangle;
        a[axis][1] = mid;
        b[axis][0] = mid;
        let Some(left) = evaluate(topology, faces, &mut domains, face, a, limits, &mut out)? else {
            out.reason = "root-flux-work-limit";
            break;
        };
        let Some(right) = evaluate(topology, faces, &mut domains, face, b, limits, &mut out)?
        else {
            out.reason = "root-flux-work-limit";
            break;
        };
        let children = [nodes.len(), nodes.len() + 1];
        for (rectangle, bound, index) in [(a, left, children[0]), (b, right, children[1])] {
            nodes.push(Node {
                face,
                rectangle,
                bound,
                parent: Some(priority.index),
                children: None,
            });
            heap.push(Priority {
                width: bound.hi - bound.lo,
                index,
            });
        }
        nodes[priority.index].children = Some(children);
        let mut current = Some(priority.index);
        while let Some(i) = current {
            let [a, b] = nodes[i].children.unwrap();
            nodes[i].bound = nodes[a].bound.add(nodes[b].bound)?;
            current = nodes[i].parent;
        }
    }
    debug_assert_eq!(out.propagations, domains.propagation_links());
    Ok(out)
}

mod point;
pub(super) use point::shell_point;
pub use point::{RootSolidPointLimits, RootSolidPointReport, RootSolidRayReport};

mod material_box;
pub(super) use material_box::shell_material_box;
pub use material_box::{QualifiedRootMaterialBox, RootMaterialBoxLimits, RootMaterialBoxWork};

mod source_box;
pub use source_box::{QualifiedRootSurfaceMaterialBox, RootSurfaceMaterialLimits};

mod cavity;
pub use cavity::{
    QualifiedRootCavitySolid, RootCavityCoverageWork, RootCavityLimits, RootDisjointBodyAssembly,
    RootShellSubtraction,
};

mod relation;
pub use relation::{QualifiedRootRelation, RootRelationKind, RootRelationLimits, RootRelationWork};

mod shell_forest;
pub use shell_forest::QualifiedRootShellForest;
pub(super) use shell_forest::analyze_shell_nesting;

mod root_boolean;
pub use root_boolean::{QualifiedRootBoolean, SeparatedRootBoolean};

impl MixedBrep {
    /// Integrate the actual oriented face uses, including every child of a split face.
    pub fn signed_trim_shell_flux(
        &self, shell: usize, tolerance_uv: f64, limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        if !tolerance_uv.is_finite() || tolerance_uv <= 0. {
            return Err(unproved("Shell flux needs a positive finite UV tolerance"));
        }
        let topology = self.topology();
        let shell = topology.shells.get(shell).ok_or_else(|| unproved("Missing trimmed shell"))?;
        shell_volume(topology, &shell.faces, Some(tolerance_uv), limits)
    }

    /// Bound signed flux through one trimmed face in its stored orientation.
    /// A single face flux does not qualify a solid or establish its volume.
    pub fn signed_trim_face_flux(
        &self,
        face: usize,
        tolerance_uv: f64,
        limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        let topology = self.topology();
        if face >= topology.faces.len() || !tolerance_uv.is_finite() || tolerance_uv <= 0. {
            return Err(unproved("Trimmed face flux needs a valid face and UV tolerance"));
        }
        shell_volume(
            topology, &[brep_topology::FaceUse { face, reversed: false }],
            Some(tolerance_uv), limits,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_trim_flux_preserves_extended_carrier_domains() {
        let limits = RootBoundaryVolumeLimits {
            absolute_error: 1e-3,
            ..Default::default()
        };
        let tolerance_uv = 1e-7;
        let assert_unit_flux = |label: &str, report: &RootBoundaryVolumeReport| {
            assert!(report.accuracy_proven, "{label}: {report:?}");
            let [lo, hi] = report.signed_bounds.expect("signed flux bounds");
            assert!(lo <= 1. && 1. <= hi, "{label}: {report:?}");
            assert!(hi - lo <= limits.absolute_error, "{label}: {report:?}");
            [lo, hi]
        };
        let legacy = crate::extrude_polygon_with_holes(
            &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            &[],
            0.,
            1.,
        )
        .unwrap();
        let mixed = MixedBrep::from_legacy(&legacy).unwrap();
        let top = mixed
            .topology()
            .faces
            .iter()
            .position(|face| {
                face.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|point| point[2] == 1.)
            })
            .expect("unit extrusion top face at z = 1");
        let reference_face = mixed
            .signed_trim_face_flux(top, tolerance_uv, limits)
            .expect("untrimmed reference face flux must complete");
        let reference_shell = mixed
            .signed_trim_shell_flux(0, tolerance_uv, limits)
            .expect("untrimmed reference shell flux must complete");
        let face_bounds = assert_unit_flux("untrimmed reference face", &reference_face);
        let shell_bounds = assert_unit_flux("untrimmed reference shell", &reference_shell);

        let mut reports = Vec::new();
        for reverse_carrier in [false, true] {
            let mut topology = mixed.topology().clone();
            for wire in &mut topology.loops {
                for c in &mut wire.coedges {
                    let MixedPcurve::Rational(original) = &c.pcurve else {
                        panic!("unit extrusion must have rational pcurves");
                    };
                    assert_eq!(original.degree, 1);
                    assert_eq!(original.control_points.len(), 2);
                    assert!(c.trim().is_none());
                    let a = &original.control_points[0];
                    let b = &original.control_points[1];
                    let mut carrier = crate::Curve {
                        degree: 1,
                        knots: vec![0., 0., 3., 3.],
                        control_points: vec![
                            a.iter().zip(b).map(|(a, b)| 2. * a - b).collect(),
                            a.iter().zip(b).map(|(a, b)| 2. * b - a).collect(),
                        ],
                        weights: vec![1., 1.],
                        periodic: false,
                    };
                    let pcurve_parameter = if reverse_carrier {
                        carrier.control_points.reverse();
                        [2., 1.]
                    } else {
                        [1., 2.]
                    };
                    let MixedEdge::Rational(world) = &topology.edges[c.edge].curve else {
                        panic!("unit extrusion must have rational world edges");
                    };
                    let mut curve_parameter = world.domain();
                    if c.reversed {
                        curve_parameter.reverse();
                    }
                    // Authored pcurve traversal is independent of the world reversal flag.
                    *c = brep_topology::Coedge::new(
                        c.edge,
                        c.reversed,
                        MixedPcurve::Rational(carrier),
                    )
                    .with_trim(brep_topology::CoedgeTrim {
                        curve_parameter,
                        pcurve_parameter,
                        periodic_lift: [[0; 2]; 2],
                    })
                    .unwrap();
                }
            }
            let trimmed = MixedBrep::from_topology(topology)
                .expect("extended carriers with active trims must validate as storage");
            reports.push((
                reverse_carrier,
                "top face",
                trimmed.signed_trim_face_flux(top, tolerance_uv, limits),
                face_bounds,
            ));
            reports.push((
                reverse_carrier,
                "shell",
                trimmed.signed_trim_shell_flux(0, tolerance_uv, limits),
                shell_bounds,
            ));
        }
        assert!(
            reports.iter().all(|(_, _, report, _)| report.is_ok()),
            "active pcurve trims must form closed flux domains: {reports:#?}"
        );
        for (reverse_carrier, kind, report, reference) in reports {
            let label = format!("{kind}, reverse_carrier={reverse_carrier}");
            let bounds = assert_unit_flux(&label, &report.unwrap());
            for axis in 0..2 {
                assert!(
                    (bounds[axis] - reference[axis]).abs() <= limits.absolute_error,
                    "{label}: trimmed {bounds:?} must match reference {reference:?}"
                );
            }
        }
    }
}
