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
    classify: &mut impl FnMut(usize, [[f64; 2]; 2], &mut RootBoundaryVolumeReport) -> Result<Option<bool>>,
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
    match classify(face, rectangle, out)? {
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
        let faces = topology.shells[0].faces.as_slice().try_into()
            .map_err(|_| unproved("Expected two paired root faces"))?;
        root_shell_volume(topology, faces, limits)
    }
}

impl MixedBrep {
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
    let mut out = initialize_flux(limits)?;
    let Some(mut domains) = domain::Domains::from_shell(topology, faces, rational_tolerance, limits, &mut out)? else {
        return Ok(out);
    };
    let roots = domains.roots.clone();
    let report = integrate_flux(topology, faces, &roots, limits, out, |face, rectangle, out| {
        domains.classify(face, rectangle, limits, out)
    })?;
    debug_assert_eq!(report.propagations, domains.propagation_links());
    Ok(report)
}

fn initialize_flux(limits: RootBoundaryVolumeLimits) -> Result<RootBoundaryVolumeReport> {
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
    Ok(RootBoundaryVolumeReport {
        signed_bounds: None,
        accuracy_proven: false,
        cells: 0,
        spans: 0,
        band_queries: 0,
        winding_queries: 0,
        seeds: 0,
        propagations: 0,
        reason: "root-band-work-unproved",
    })
}

fn integrate_flux(
    topology: &MixedTopology,
    faces: &[brep_topology::FaceUse],
    roots: &[[[f64; 2]; 2]],
    limits: RootBoundaryVolumeLimits,
    mut out: RootBoundaryVolumeReport,
    mut classify: impl FnMut(usize, [[f64; 2]; 2], &mut RootBoundaryVolumeReport) -> Result<Option<bool>>,
) -> Result<RootBoundaryVolumeReport> {
    let mut nodes = Vec::new();
    let mut heap = BinaryHeap::new();
    for face in 0..faces.len() {
        let rectangle = roots[face];
        let Some(bound) = evaluate(topology, faces, &mut classify, face, rectangle, limits, &mut out)?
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
        let total = nodes[..faces.len()].iter().try_fold(I::point(0.), |sum, node| sum.add(node.bound))?;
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
        let source = roots[face];
        let relative = |axis: usize| {
            (rectangle[axis][1] - rectangle[axis][0]) / (source[axis][1] - source[axis][0])
        };
        let axis = usize::from(relative(1) > relative(0));
        let mid = rectangle[axis][0] * 0.5 + rectangle[axis][1] * 0.5;
        if !(rectangle[axis][0] < mid && mid < rectangle[axis][1]) {
            out.reason = "root-flux-subdivision-unrepresentable";
            break;
        }
        let mut a = rectangle;
        let mut b = rectangle;
        a[axis][1] = mid;
        b[axis][0] = mid;
        let Some(left) = evaluate(topology, faces, &mut classify, face, a, limits, &mut out)? else {
            out.reason = "root-flux-work-limit";
            break;
        };
        let Some(right) = evaluate(topology, faces, &mut classify, face, b, limits, &mut out)? else {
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
    Ok(out)
}

use crate::mixed_root_model::{ClosedCutCandidate, RefinedCutShell};
use crate::root_model::QualifiedRootPeriodicFace;
use nurbs_core::trim_domain::Location;

struct CutFluxDomain<'a> {
    cut: &'a ClosedCutCandidate,
    source: crate::face_domain::FaceDomain,
    periodic: Option<Arc<QualifiedRootPeriodicFace>>,
    known: Vec<([[f64; 2]; 2], (Option<bool>, Option<bool>))>,
}

impl<'a> CutFluxDomain<'a> {
    fn new(cut: &'a ClosedCutCandidate, limits: RootBoundaryVolumeLimits) -> Result<Self> {
        let source = crate::face_domain::FaceDomain::new(
            cut.source.model(), cut.face, cut.limits.tolerance_uv,
        )?;
        let periodic = cut.lifted.as_ref().map(|lift| {
            QualifiedRootPeriodicFace::qualify(lift.clone(), 0, limits.winding).map(Arc::new)
        }).transpose()?;
        Ok(Self { cut, source, periodic, known: Vec::new() })
    }

    fn classify(
        &mut self,
        face: usize,
        rectangle: [[f64; 2]; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<bool>> {
        let select = |(inner, outer)| if face == self.cut.inside_face() { inner } else { outer };
        if let Some(value) = self.known.iter().find_map(|(bounds, proof)| {
            let contains = (0..2).all(|axis|
                bounds[axis][0] <= rectangle[axis][0] && rectangle[axis][1] <= bounds[axis][1]
            );
            contains.then(|| select(*proof)).flatten()
        }) {
            out.propagations += 1;
            return Ok(Some(value));
        }
        if out.winding_queries == limits.winding_queries {
            return Ok(None);
        }
        out.winding_queries += 1;
        let parent = self.cut.periodic_chart.as_ref().map(|chart| chart.classify(rectangle, 4096))
            .transpose()?.flatten().map(|proof| proof.0);
        let parent = match parent {
            Some(location) => location,
            None => self.source.classify(rectangle, 4096)?.location,
        };
        let inside_parent = (parent == Location::Inside).then_some(true);
        let proof = if parent == Location::Outside {
            (Some(false), Some(false))
        } else {
            let winding = if let Some(domain) = &self.periodic {
                domain.classify_box(rectangle).map(|proof| proof.outer_winding())
            } else {
                self.cut.wire.winding_box(self.cut.support, rectangle, limits.winding)
                    .map(|proof| proof.winding()).map_err(Into::into)
            };
            match winding {
                Ok(0) => (Some(false), inside_parent),
                Ok(w) if w == self.cut.orientation => (inside_parent, Some(false)),
                _ => (None, None),
            }
        };
        if proof.0.is_some() || proof.1.is_some() {
            self.known.push((rectangle, proof));
            out.seeds += 1;
        }
        Ok(select(proof))
    }
}

impl ClosedCutCandidate {
    /// Integrate one child using the proved original face and contour
    /// membership, including restricted rational arcs on crossed hole rims.
    pub fn signed_child_flux(
        &self,
        face: usize,
        limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        if face != self.source_face() && face != self.inside_face() {
            return Err(unproved("Child flux needs a face from the qualified cut"));
        }
        let out = initialize_flux(limits)?;
        let topology = self.model().topology();
        let roots = [crate::boolean_robustness::surface_uv_domains(&topology.faces[face].surface)];
        let mut cut = CutFluxDomain::new(self, limits)?;
        integrate_flux(topology, &[brep_topology::FaceUse { face, reversed: false }],
            &roots, limits, out, |_, rectangle, out| cut.classify(face, rectangle, limits, out))
    }

    /// Integrate the refined closed shell with its actual face uses. Unchanged
    /// regions retain their source trim authority after subdivision of rims.
    /// The report is signed; inner shells retain their source orientation.
    pub fn signed_refined_shell_volume(
        &self,
        limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        self.own_refined_shell()?.signed_volume(limits)
    }
}

impl RefinedCutShell<'_> {
    pub fn signed_volume(&self, limits: RootBoundaryVolumeLimits) -> Result<RootBoundaryVolumeReport> {
        let mut out = initialize_flux(limits)?;
        let Some(mut domains) = RefinedShellDomains::new(self.cut, limits, &mut out)? else {
            return Ok(out);
        };
        let topology = self.model.topology();
        let shell = &topology.shells[self.shell];
        let roots = self.source_faces.iter().zip(&shell.faces)
            .map(|(&source, target)| domains.root(topology, source, target.face)).collect::<Vec<_>>();
        integrate_flux(topology, &shell.faces, &roots, limits, out, |index, rectangle, out| {
            domains.classify(self.source_faces[index], rectangle, limits, out, false)
        })
    }
}

struct RefinedShellDomains<'a> {
    unchanged_positions: std::collections::BTreeMap<usize, usize>,
    unchanged: domain::Domains,
    cut: CutFluxDomain<'a>,
}

impl<'a> RefinedShellDomains<'a> {
    fn new(
        cut: &'a ClosedCutCandidate,
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<Self>> {
        let original = MixedBrep::from_closed_solid(&cut.source)?;
        let shell_id = original.topology().shells.iter().position(|shell|
            shell.faces.iter().any(|use_| use_.face == cut.source_face())
        ).ok_or_else(|| unproved("Missing original shell for finite cut"))?;
        let original_uses: Vec<_> = original.topology().shells[shell_id].faces.iter()
            .filter(|use_| use_.face != cut.source_face()).cloned().collect();
        let Some(unchanged) = domain::Domains::from_shell(
            original.topology(), &original_uses, Some(cut.limits.tolerance_uv), limits, out,
        )? else { return Ok(None); };
        let unchanged_positions = original_uses.iter().enumerate()
            .map(|(index, use_)| (use_.face, index)).collect();
        Ok(Some(Self { unchanged_positions, unchanged, cut: CutFluxDomain::new(cut, limits)? }))
    }

    fn root(&self, topology: &MixedTopology, face: usize, target: usize) -> [[f64; 2]; 2] {
        self.unchanged_positions.get(&face).map_or_else(
            || crate::boolean_robustness::surface_uv_domains(&topology.faces[target].surface),
            |&index| self.unchanged.roots[index],
        )
    }

    fn classify(
        &mut self,
        face: usize,
        rectangle: [[f64; 2]; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
        direct_fallback: bool,
    ) -> Result<Option<bool>> {
        let Some(&index) = self.unchanged_positions.get(&face) else {
            return self.cut.classify(face, rectangle, limits, out);
        };
        let location = self.unchanged.classify(index, rectangle, limits, out)?;
        if location.is_none() && direct_fallback {
            self.unchanged.classify_box(index, rectangle, limits, out)
        } else {
            Ok(location)
        }
    }
}

mod point;
pub(super) use point::shell_point;
pub use point::{RootSolidPointLimits,RootSolidPointReport,RootSolidRayReport};

mod material_box;
pub(super) use material_box::shell_material_box;
pub use material_box::{RootMaterialBoxLimits,RootMaterialBoxWork,QualifiedRootMaterialBox};

mod source_box;
pub use source_box::{RootSurfaceMaterialLimits,QualifiedRootSurfaceMaterialBox};

mod cavity;
pub use cavity::{RootDisjointBodyAssembly, RootShellSubtraction, RootCavityLimits,RootCavityCoverageWork,QualifiedRootCavitySolid};

mod relation;
pub use relation::{RootRelationKind,RootRelationLimits,RootRelationWork,QualifiedRootRelation};

mod shell_forest;
pub(super) use shell_forest::analyze_shell_nesting;
pub use shell_forest::QualifiedRootShellForest;

mod root_boolean;
pub use root_boolean::{QualifiedRootBoolean, SeparatedRootBoolean};
