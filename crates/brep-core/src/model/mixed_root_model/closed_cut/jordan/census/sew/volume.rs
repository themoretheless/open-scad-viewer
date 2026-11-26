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
    graphs: &[Option<nurbs_core::surface_flux::GraphDensity>],
    polynomial_work: &mut usize,
    out: &mut RootBoundaryVolumeReport,
) -> Result<Option<I>> {
    if out.cells == limits.cells || out.spans == limits.spans {
        return Ok(None);
    }
    out.cells += 1;
    let surface = &topology.faces[faces[face].face].surface;
    let candidate = graphs[face].as_ref().and_then(|g|g.bound_trimmed(rectangle).ok());
    let partial = candidate.as_ref().map(|(_, partial)| *partial);
    let flux = if let Some((bound, _)) = candidate {
        out.spans += 1;
        bound
    } else {
        let flux = nurbs_core::surface_flux::bound(
        surface,
        rectangle,
        limits.axis,
        limits.origin,
        (limits.spans - out.spans).min(100000),
    )?;
    out.spans += flux.spans;
        let Some(flux) = flux.bound else { return Ok(None); };
        flux
    };
    if flux.density == [0., 0.] {
        return Ok(Some(I::point(0.)));
    }
    let area = I::point(rectangle[0][1])
        .sub(I::point(rectangle[0][0]))?
        .mul(I::point(rectangle[1][1]).sub(I::point(rectangle[1][0]))?)?;
    let mut bound = I::new(flux.density[0].min(0.), flux.density[1].max(0.))?.mul(area)?;
    match classify(face, rectangle, out)? {
        Some(true) => {
            bound = I::new(flux.integral[0], flux.integral[1])?;
            // Full tensor faces often have strong curvature but simple exact
            // flux. Spend bounded polynomial work once on the original span.
            let mut algebra = ss::ExactSsAlgebraLimits::default();
            algebra.max_work = algebra.max_work.min(limits.cells).saturating_sub(*polynomial_work);
            if bound.hi - bound.lo > limits.absolute_error && algebra.max_work > 0
                && out.spans < limits.spans
                && rectangle == crate::boolean_robustness::surface_uv_domains(surface)
                && surface.weights.iter().flatten().all(|w| *w == surface.weights[0][0])
            {
                let exact = nurbs_core::surface_flux::polynomial_bound(surface, rectangle,
                    limits.axis, limits.origin, (limits.spans-out.spans).min(100000), algebra)?;
                out.spans += exact.spans;
                *polynomial_work += exact.work;
                if let Some([lo,hi]) = exact.integral { bound = bound.intersect(lo,hi)?; }
            }
        }
        Some(false) => bound = I::point(0.),
        None => {
            if let Some([lo, hi]) = partial { bound = bound.intersect(lo, hi)?; }
        }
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
    /// Integrate a sewn shell from the independently owned domains of its
    /// selected source faces. A cut supplies the classification of its
    /// original and descendant faces, including mixed SS and rim loops.
    pub fn signed_resewn_shell_volume(
        &self,
        shell: usize,
        sources: &[(&MixedBrep, &super::RetainedFaceMap, Option<&ClosedCutCandidate>)],
        tolerance_uv: f64,
        limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        if !tolerance_uv.is_finite() || tolerance_uv <= 0. {
            return Err(unproved("Sewn shell flux needs positive finite UV tolerance"));
        }
        let topology = self.topology();
        let shell = topology.shells.get(shell).filter(|shell| shell.closed)
            .ok_or_else(|| unproved("Sewn flux requires a closed shell"))?;
        let mut positions = std::collections::BTreeMap::new();
        for (position, use_) in shell.faces.iter().enumerate() {
            positions.insert(use_.face, position);
        }
        let mut owners = vec![None; shell.faces.len()];
        let mut groups = Vec::new();
        for (model, map, cut) in sources {
            if !map.source_matches(model) || !map.target_matches(self)
                || cut.is_some_and(|cut| !map.source_matches(cut.model()))
            {
                return Err(unproved("Sewn flux source does not match its topology map"));
            }
            let selected = (0..model.topology().faces.len()).filter_map(|source| {
                let target = map.face(source)?;
                positions.get(&target).map(|&slot| (source, slot))
            }).collect::<Vec<_>>();
            if selected.is_empty() {
                continue;
            }
            for &(source, slot) in &selected {
                if owners[slot].replace((groups.len(), source)).is_some() {
                    return Err(unproved("Sewn flux face has multiple source owners"));
                }
            }
            groups.push((*cut, selected));
        }
        let owners = owners.into_iter().collect::<Option<Vec<_>>>()
            .ok_or_else(|| unproved("Sewn flux face has no source owner"))?;
        let mut out = initialize_flux(limits)?;
        let mut domains = Vec::with_capacity(groups.len());
        let mut roots = vec![[[0.; 2]; 2]; shell.faces.len()];
        let mut direct_faces = Vec::new();
        let mut direct_slots = vec![None; shell.faces.len()];
        for (cut, selected) in groups {
            if let Some(cut) = cut {
                let Some(domain) = RefinedShellDomains::new(cut, limits, &mut out)? else {
                    return Ok(out);
                };
                for (source, slot) in selected {
                    roots[slot] = domain.root(topology, source, shell.faces[slot].face);
                }
                domains.push(Some(domain));
            } else {
                for (_, slot) in selected {
                    direct_slots[slot] = Some(direct_faces.len());
                    direct_faces.push(shell.faces[slot].clone());
                }
                domains.push(None);
            }
        }
        // A sewn SS edge can appear in several sources. The direct faces
        // share its one band census in the target topology.
        let Some(direct) = domain::Domains::from_shell(
            topology, &direct_faces, Some(tolerance_uv), limits, &mut out,
        )? else {
            return Ok(out);
        };
        let mut direct = direct.for_area_integration();
        for (slot, index) in direct_slots.iter().enumerate() {
            if let Some(index) = index {
                roots[slot] = direct.roots[*index];
            }
        }
        integrate_flux(topology, &shell.faces, &roots, limits, out, |slot, rectangle, out| {
            let (group, source) = owners[slot];
            if let Some(domain) = &mut domains[group] {
                domain.classify(source, rectangle, limits, out, false)
            } else {
                direct.classify(direct_slots[slot].unwrap(), rectangle, limits, out)
            }
        })
    }

    /// Signed flux through a closed shell in its stored face orientations.
    /// Material volume additionally requires an embedded, outward shell.
    pub fn signed_trim_shell_flux(
        &self, index: usize, tolerance_uv: f64, limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        let topology = self.topology();
        let shell = topology.shells.get(index).filter(|s| s.closed)
            .ok_or_else(|| unproved("Signed shell flux requires a closed shell"))?;
        if !tolerance_uv.is_finite() || tolerance_uv <= 0. {
            return Err(unproved("Signed shell flux needs positive finite UV tolerance"));
        }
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
    let Some(domains) = domain::Domains::from_shell(topology, faces, rational_tolerance, limits, &mut out)? else {
        return Ok(out);
    };
    let mut domains = domains.for_area_integration();
    let roots = domains.roots.clone();
    let report = integrate_flux(topology, faces, &roots, limits, out, |face, rectangle, out| {
        domains.classify(face, rectangle, limits, out)
    })?;
    debug_assert_eq!(report.propagations, domains.propagation_links());
    Ok(report)
}

/// Integrate all shell faces in one refinement queue. The nesting forest
/// supplies material signs; each shell's original orientation is determined
/// independently from its signed integral interval.
pub(super) fn nested_material_flux(
    model: &MixedBrep, depths: &[usize], tolerance_uv: f64, limits: RootBoundaryVolumeLimits,
) -> Result<([f64; 2], Vec<bool>)> {
    let topology = model.topology();
    let mut faces = Vec::new();
    let mut groups = Vec::new();
    for shell in &topology.shells {
        let first = faces.len();
        faces.extend_from_slice(&shell.faces);
        groups.push(first..faces.len());
    }
    if groups.len() != depths.len() || groups.is_empty() {
        return Err(unproved("Missing shell roles for material flux"));
    }
    let mut out = initialize_flux(limits)?;
    let mut domains = domain::Domains::from_shell(topology,&faces,Some(tolerance_uv),limits,&mut out)?
        .ok_or_else(|| unproved("Incomplete material flux domains"))?.for_area_integration();
    let roots = domains.roots.clone();
    let mut reverse = vec![false; groups.len()];
    let report = integrate_flux_by(topology,&faces,&roots,limits,out,
        |face, rectangle, out| domains.classify(face,rectangle,limits,out),
        |nodes| {
            let mut total = I::point(0.);
            let mut proven = true;
            for (i, group) in groups.iter().enumerate() {
                let signed = nodes[group.clone()].iter().try_fold(I::point(0.), |v,n| v.add(n.bound))?;
                let negative = signed.hi < 0.;
                let positive = signed.lo > 0.;
                proven &= negative || positive;
                let magnitude = if negative { I::new(-signed.hi,-signed.lo)? }
                    else if positive { signed } else { I::new(0.,(-signed.lo).max(signed.hi))? };
                let cavity = depths[i] % 2 == 1;
                reverse[i] = negative != cavity;
                total = if cavity { total.sub(magnitude)? } else { total.add(magnitude)? };
            }
            Ok((total,proven))
        })?;
    let bounds = report.signed_bounds.filter(|b| report.accuracy_proven && b[0] > 0.)
        .ok_or_else(|| unproved(&format!("Material shell flux {:?}: {} ({} cells, {} spans)",
            report.signed_bounds,report.reason,report.cells,report.spans)))?;
    Ok((bounds,reverse))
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
    out: RootBoundaryVolumeReport,
    classify: impl FnMut(usize, [[f64; 2]; 2], &mut RootBoundaryVolumeReport) -> Result<Option<bool>>,
) -> Result<RootBoundaryVolumeReport> {
    integrate_flux_by(topology, faces, roots, limits, out, classify, |nodes| {
        let sum = nodes.iter().try_fold(I::point(0.), |sum, node| sum.add(node.bound))?;
        Ok((sum, true))
    })
}

fn integrate_flux_by(
    topology: &MixedTopology,
    faces: &[brep_topology::FaceUse],
    roots: &[[[f64; 2]; 2]],
    limits: RootBoundaryVolumeLimits,
    mut out: RootBoundaryVolumeReport,
    mut classify: impl FnMut(usize, [[f64; 2]; 2], &mut RootBoundaryVolumeReport) -> Result<Option<bool>>,
    mut sum_flux: impl FnMut(&[Node]) -> Result<(I, bool)>,
) -> Result<RootBoundaryVolumeReport> {
    let graphs = faces.iter().map(|f| nurbs_core::surface_flux::GraphDensity::from_surface(
        &topology.faces[f.face].surface, limits.axis, limits.origin,
    )).collect::<Vec<_>>();
    let mut polynomial_work = 0;
    let mut nodes = Vec::new();
    let mut heap = BinaryHeap::new();
    for face in 0..faces.len() {
        let rectangle = roots[face];
        let Some(bound) = evaluate(topology, faces, &mut classify, face, rectangle, limits, &graphs, &mut polynomial_work, &mut out)?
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
        let (total, signs_proven) = sum_flux(&nodes[..faces.len()])?;
        out.signed_bounds = Some([total.lo, total.hi]);
        if signs_proven && (total.hi - total.lo).next_up() <= limits.absolute_error {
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
        let Some(left) = evaluate(topology, faces, &mut classify, face, a, limits, &graphs, &mut polynomial_work, &mut out)? else {
            out.reason = "root-flux-work-limit";
            break;
        };
        let Some(right) = evaluate(topology, faces, &mut classify, face, b, limits, &graphs, &mut polynomial_work, &mut out)? else {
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
            let refined = nodes[a].bound.add(nodes[b].bound)?;
            nodes[i].bound = nodes[i].bound.intersect(refined.lo, refined.hi)?;
            current = nodes[i].parent;
        }
    }
    Ok(out)
}

use crate::mixed_root_model::{ClosedCutCandidate, CrossedHoleCut, RefinedCutShell};
use crate::root_model::QualifiedRootPeriodicFace;
use nurbs_core::trim_domain::Location;

struct CutFluxDomain<'a> {
    stock: &'a crate::closed_solid::QualifiedClosedSolid,
    face: usize,
    wire: &'a ss::OriginalSsRootWire,
    support: usize,
    orientation: i32,
    tolerance_uv: f64,
    periodic_chart: Option<&'a crate::face_domain::PeriodicRectangleDomain>,
    source: Option<crate::face_domain::FaceDomain>,
    periodic: Option<Arc<QualifiedRootPeriodicFace>>,
    known: Vec<([[f64; 2]; 2], (Option<bool>, Option<bool>))>,
}

impl<'a> CutFluxDomain<'a> {
    fn new(cut: &'a ClosedCutCandidate, limits: RootBoundaryVolumeLimits) -> Result<Self> {
        let source = if cut.periodic_chart.is_some() {
            None
        } else {
            Some(crate::face_domain::FaceDomain::new(
                cut.source.model(), cut.face, cut.limits.tolerance_uv,
            )?)
        };
        let periodic = cut.lifted.as_ref().map(|lift| {
            QualifiedRootPeriodicFace::qualify(lift.clone(), 0, limits.winding).map(Arc::new)
        }).transpose()?;
        Ok(Self {
            stock: &cut.source, face: cut.face, wire: &cut.wire, support: cut.support,
            orientation: cut.orientation, tolerance_uv: cut.limits.tolerance_uv,
            periodic_chart: cut.periodic_chart.as_deref(), source, periodic, known: Vec::new(),
        })
    }

    fn classify(
        &mut self,
        inside: bool,
        rectangle: [[f64; 2]; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<bool>> {
        let select = |(inner, outer)| if inside { inner } else { outer };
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
        let parent = self.periodic_chart.map(|chart| chart.classify_closed_outer(rectangle, 4096))
            .transpose()?.flatten().map(|proof| proof.0);
        let parent = match parent {
            Some(location) => location,
            None => {
                if self.source.is_none() {
                    self.source = Some(crate::face_domain::FaceDomain::new(
                        self.stock.model(), self.face, self.tolerance_uv,
                    )?);
                }
                self.source.as_ref().unwrap().classify(rectangle, 4096)?.location
            }
        };
        let inside_parent = (parent == Location::Inside).then_some(true);
        let proof = if parent == Location::Outside {
            (Some(false), Some(false))
        } else {
            let winding = if let Some(domain) = &self.periodic {
                domain.classify_box(rectangle).map(|proof| proof.outer_winding())
            } else {
                self.wire.winding_box(self.support, rectangle, limits.winding)
                    .map(|proof| proof.winding()).map_err(Into::into)
            };
            match winding {
                Ok(0) => (Some(false), inside_parent),
                Ok(w) if w == self.orientation => (inside_parent, Some(false)),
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

impl CrossedHoleCut {
    /// Integrate one nonperiodic inner component when its outer UV enclosure
    /// is strictly disjoint from the other components of the original cut.
    pub fn signed_inner_flux(
        &self,
        face: usize,
        limits: RootBoundaryVolumeLimits,
    ) -> Result<RootBoundaryVolumeReport> {
        if self.model.snapshot != self.cut_snapshot || !self.inside_faces().contains(&face) {
            return Err(unproved("Inner flux needs a face from this crossed-hole cut"));
        }
        let topology = self.model.topology();
        let surface = &topology.faces[face].surface;
        if surface.periodic_u || surface.periodic_v {
            return Err(unproved("Component flux needs a nonperiodic trim chart"));
        }
        let native = crate::boolean_robustness::surface_uv_domains(surface);
        let enclose = |id: usize| -> Result<[[f64; 2]; 2]> {
            let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
            for coedge in &topology.loops[topology.faces[id].outer].coedges {
                let uv = match (&coedge.pcurve, &topology.edges[coedge.edge].curve) {
                    (MixedPcurve::Root(uv), MixedEdge::Root(edge)) => {
                        let bounds = edge.enclose(limits.geometry)?.uv;
                        [bounds[2 * uv.support], bounds[2 * uv.support + 1]]
                    }
                    (MixedPcurve::RestrictedRim(uv), _) => std::array::from_fn(|axis| {
                        uv.carrier().control_points.iter().fold(
                            [f64::INFINITY, f64::NEG_INFINITY],
                            |[lo, hi], point| [lo.min(point[axis]), hi.max(point[axis])],
                        )
                    }),
                    _ => return Err(unproved("Unknown crossed-hole contour edge")),
                };
                for (range, [lo, hi]) in bounds.iter_mut().zip(uv) {
                    range[0] = range[0].min(lo);
                    range[1] = range[1].max(hi);
                }
            }
            for (range, domain) in bounds.iter_mut().zip(native) {
                range[0] = range[0].max(domain[0]);
                range[1] = range[1].min(domain[1]);
            }
            Ok(bounds)
        };
        let bounds = enclose(face)?;
        for &other in self.inside_faces().iter().filter(|&&other| other != face) {
            if !bounds.iter().zip(enclose(other)?)
                .any(|(a, b)| a[1] < b[0] || b[1] < a[0])
            {
                return Err(unproved("Inner flux component enclosures overlap"));
            }
        }
        let out = initialize_flux(limits)?;
        let mut domain = CutFluxDomain {
            stock: &self.source, face: self.source_face, wire: &self.source_wire,
            support: self.support, orientation: self.orientation, tolerance_uv: self.tolerance_uv,
            periodic_chart: None, source: None, periodic: None, known: Vec::new(),
        };
        integrate_flux(
            topology, &[brep_topology::FaceUse { face, reversed: false }],
            &[bounds], limits, out,
            |_, rectangle, out| domain.classify(true, rectangle, limits, out),
        )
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
            &roots, limits, out, |_, rectangle, out| cut.classify(face == self.inside_face(), rectangle, limits, out))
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
    inside_face: usize,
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
        Ok(Some(Self { inside_face: cut.inside_face(), unchanged_positions, unchanged, cut: CutFluxDomain::new(cut, limits)? }))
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
            return self.cut.classify(face == self.inside_face, rectangle, limits, out);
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
