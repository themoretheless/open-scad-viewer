use super::*;
use crate::root_model::{
    QualifiedRootLoopWinding, QualifiedRootPeriodicFace, RootBrep, RootFaceContour, RootFaceRegion,
};
#[derive(Clone, Copy)]
struct Known {
    rectangle: [[f64; 2]; 2],
    inside: bool,
    // None is a native winding seed; Some is an intersecting root-free cell.
    via: Option<usize>,
}
pub(super) struct Domains {
    pub roots: Vec<[[f64; 2]; 2]>,
    faces: Vec<FluxDomain>,
    area_only: bool,
}

type ArcCover = crate::boolean::face_cut::source_partition::ArcCover;

struct FluxDomain {
    mixed: Vec<(bool, ArcCover)>,
    mixed_outer: bool,
    root_outer: bool,
    wires: Vec<FluxWire>,
    periodic_root_face: Option<PeriodicRootDomain>,
    bands: Vec<[[f64; 2]; 2]>,
    known: Vec<Known>,
    rational: Option<crate::face_domain::FaceDomain>,
    rational_holes: Vec<crate::face_domain::FaceDomain>,
}

enum PeriodicRootDomain {
    Lifted(Arc<QualifiedRootPeriodicFace>),
    LiftedHoles(Vec<Arc<QualifiedRootPeriodicFace>>),
    Exterior(Arc<RootBrep>),
}

impl PeriodicRootDomain {
    fn new(
        surface: &crate::Surface,
        wires: &[FluxWire],
        root_outer: bool,
        tolerance_mm: f64,
        limits: ss::OriginalSsWindingLimits,
    ) -> Result<Self> {
        let lifted = |outer, holes| {
            let face = Arc::new(RootBrep::periodic_face_contours(
                surface.clone(), outer, holes, tolerance_mm,
            )?);
            Ok(Arc::new(QualifiedRootPeriodicFace::qualify(face, 0, limits)?))
        };
        if !root_outer {
            // Disjoint holes need separate lifts. Treating the first hole
            // as the outer contour would make the remaining holes invisible.
            let holes = wires.iter().map(|wire| lifted(wire.contour.clone(), vec![]))
                .collect::<Result<Vec<_>>>();
            if let Ok(holes) = holes {
                return Ok(Self::LiftedHoles(holes));
            }
        }
        let mut contours = wires.iter().map(|wire| wire.contour.clone());
        let outer = contours.next().ok_or_else(|| unproved("Missing periodic SS contour"))?;
        let face = Arc::new(RootBrep::periodic_face_contours(
            surface.clone(), outer, contours.collect(), tolerance_mm,
        )?);
        if root_outer {
            if let Ok(domain) = QualifiedRootPeriodicFace::qualify(face.clone(), 0, limits) {
                return Ok(Self::Lifted(Arc::new(domain)));
            }
        }
        if surface.periodic_u != surface.periodic_v {
            return Ok(Self::Exterior(face));
        }
        Err(unproved("Doubly periodic flux requires a bounded lifted trim"))
    }
}

struct FluxWire {
    contour: RootFaceContour,
    mixed_chart: Option<Arc<RootBrep>>,
}

impl FluxWire {
    fn new(
        contour: RootFaceContour,
        surface: &crate::Surface,
        periodic: bool,
        tolerance_mm: f64,
    ) -> Result<Self> {
        let source = contour.wire.edges()[0].curve().source();
        let common_pair = contour.wire.edges().iter().zip(&contour.supports).all(|(edge, &support)| {
            let current = edge.curve().source();
            support == contour.supports[0]
                && current.first() == source.first() && current.second() == source.second()
                && [edge.start(), edge.end()].iter().all(|port| matches!(
                    port.kind(), ss::OriginalSsPortKind::SameRootSelector | ss::OriginalSsPortKind::OriginalParameterRoot
                ))
        });
        let mixed_chart = if !periodic && !common_pair {
            Some(Arc::new(RootBrep::face_contours(surface.clone(), contour.clone(), vec![], tolerance_mm)?))
        } else {
            None
        };
        Ok(Self { contour, mixed_chart })
    }

    fn winding(&self, rectangle: [[f64; 2]; 2], limits: ss::OriginalSsWindingLimits) -> Result<i32> {
        if let Some(chart) = &self.mixed_chart {
            return Ok(QualifiedRootLoopWinding::qualify(chart.clone(), 0, 0, rectangle, limits)?.winding());
        }
        if self.contour.supports.iter().any(|&support| support != self.contour.supports[0]) {
            return Err(unproved("Periodic mixed contour requires a joint winding proof"));
        }
        Ok(self.contour.wire.winding_box(self.contour.supports[0], rectangle, limits)?.winding())
    }
}
fn rectangle_disjoint(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> bool {
    (0..2).any(|k| a[k][1] < b[k][0] || b[k][1] < a[k][0])
}

fn project_root_band(
    projected: [[f64; 2]; 2],
    native: [[f64; 2]; 2],
    periodic: [bool; 2],
) -> Vec<[[f64; 2]; 2]> {
    let ranges = |axis| {
        if periodic[axis] {
            super::super::super::periodic_cover_ranges(projected[axis], native[axis])
                .unwrap_or_else(|| vec![native[axis]])
        } else {
            vec![projected[axis]]
        }
    };
    let [u, v] = [ranges(0), ranges(1)];
    u.into_iter().flat_map(|u| v.iter().map(move |&v| [u, v])).collect()
}
impl Domains {
    pub fn new(
        boundary: &QualifiedPairedRootBoundary,
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<Self>> {
        let t = boundary.model.topology();
        let faces = t.shells[0].faces.as_slice().try_into()
            .map_err(|_| unproved("Expected two paired root faces"))?;
        Self::from_faces(t, faces, limits, out)
    }

    pub(super) fn from_faces(
        t: &MixedTopology,
        faces: &[brep_topology::FaceUse; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<Self>> {
        Self::from_shell(t, faces, None, limits, out)
    }

    pub(super) fn from_shell(
        t: &MixedTopology,
        faces: &[brep_topology::FaceUse],
        rational_tolerance: Option<f64>,
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<Self>> {
        let mut used_edges = std::collections::BTreeSet::new();
        for use_ in faces {
            let face = &t.faces[use_.face];
            for l in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for c in &t.loops[l].coedges {
                    if matches!(&c.pcurve, MixedPcurve::Root(_)) {
                        used_edges.insert(c.edge);
                    }
                }
            }
        }
        if used_edges.len().checked_mul(limits.arc_subdivisions)
            .is_none_or(|n| n > limits.band_queries)
        {
            return Ok(None);
        }
        let mut bands = Vec::new();
        let mut indices = std::collections::BTreeMap::new();
        for id in used_edges {
            let MixedEdge::Root(edge) = &t.edges[id].curve else {
                return Err(unproved("Volume domain contains an unowned rational rim"));
            };
            let d = edge.parameter_bounds();
            let natural = edge.curve().parameter_domain();
            let range = [
                clock(&d[0], true)?.max(natural[0]),
                clock(&d[1], false)?.min(natural[1]),
            ];
            let mut breaks: Vec<_> = (0..=limits.arc_subdivisions)
                .map(|i| {
                    range[0] + (range[1] - range[0]) * (i as f64 / limits.arc_subdivisions as f64)
                })
                .collect();
            breaks[0] = range[0];
            breaks[limits.arc_subdivisions] = range[1];
            let start = bands.len();
            for d in breaks.windows(2) {
                if !(range[0] <= d[0] && d[0] < d[1] && d[1] <= range[1]) {
                    return Err(unproved("Root band subdivision is not representable"));
                }
                out.band_queries += 1;
                bands.push(edge.curve().enclose([d[0], d[1]], limits.geometry)?.uv);
            }
            indices.insert(id, start..bands.len());
        }
        let mut roots = Vec::with_capacity(faces.len());
        let mut domains = Vec::with_capacity(faces.len());
        for use_ in faces {
            let face = &t.faces[use_.face];
            let surface = &face.surface;
            let native = crate::boolean_robustness::surface_uv_domains(surface);
            let periodic = [surface.periodic_u, surface.periodic_v];
            let periodic_face = periodic.into_iter().any(|flag| flag);
            let mut root_bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
            let mut root_outer = false;
            let mut wires = Vec::new();
            let mut mixed = Vec::new();
            let mut mixed_outer = false;
            let mut rational = Vec::new();
            let mut face_bands = Vec::new();
            let mut explicit_rational_trim = false;
            for l in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let wire = &t.loops[l].coedges;
                if wire.iter().any(|c| matches!(c.pcurve, MixedPcurve::RestrictedRim(_))) ||
                    (wire.iter().any(|c| matches!(c.pcurve, MixedPcurve::Root(_))) &&
                     wire.iter().any(|c| matches!(c.pcurve, MixedPcurve::Rational(_)))) {
                    let Some(cover) = ArcCover::mixed_loop(t, l, surface, limits.arc_subdivisions, limits.geometry)?
                        else { return Ok(None) };
                    let outer = l == face.outer;
                    mixed.push((outer, cover));
                    mixed_outer |= outer;
                    root_outer |= outer;
                    continue;
                }
                if matches!(wire[0].pcurve, MixedPcurve::Rational(_)) {
                    let mut curves = Vec::new();
                    for c in wire {
                        let MixedPcurve::Rational(curve) = &c.pcurve else {
                            return Err(unproved("Flux loop mixes rational and SS edges"));
                        };
                        if let Some(trim) = c.trim() {
                            explicit_rational_trim = true;
                            let coedge = crate::Coedge::new(c.edge, c.reversed, curve.clone()).with_trim(trim)?;
                            curves.extend(crate::face_domain::active_coedge_pcurves(&face.surface, &coedge)?);
                        } else {
                            curves.push(curve.clone());
                        }
                    }
                    rational.push(curves);
                    continue;
                }
                root_outer |= l == face.outer;
                let mut supports = Vec::new();
                let mut edges = Vec::new();
                for c in wire {
                    let (MixedEdge::Root(e), MixedPcurve::Root(p)) = (&t.edges[c.edge].curve, &c.pcurve) else {
                        return Err(unproved("Flux loop mixes SS and rational edges"));
                    };
                    supports.push(p.support);
                    edges.push(if c.reversed {
                        ss::OriginalSsRootEdge::new(e.end().clone(), e.start().clone())?
                    } else {
                        e.clone()
                    });
                    for i in indices[&c.edge].clone() {
                        let projected = [bands[i][2 * p.support], bands[i][2 * p.support + 1]];
                        if l == face.outer {
                            for (range, uv) in root_bounds.iter_mut().zip(projected) {
                                range[0] = range[0].min(uv[0]);
                                range[1] = range[1].max(uv[1]);
                            }
                        }
                        if periodic_face {
                            face_bands.extend(project_root_band(projected, native, periodic));
                        } else {
                            face_bands.push(projected);
                        }
                    }
                }
                wires.push(FluxWire::new(
                    RootFaceContour { wire: ss::OriginalSsRootWire::new(edges)?, supports },
                    surface, periodic_face, t.tolerance_mm,
                )?);
            }
            let periodic_root_face = if periodic_face && !wires.is_empty() {
                Some(PeriodicRootDomain::new(surface, &wires, root_outer && !mixed_outer, t.tolerance_mm, limits.winding)?)
            } else {
                None
            };
            // A nonperiodic outer loop of positive-weight rational pcurves
            // encloses material only inside its control-point bounding box.
            let mut rational_bounds = native;
            if !periodic_face && !root_outer && !explicit_rational_trim {
                if let Some(outer) = rational.first() {
                    for axis in 0..2 {
                        let poles = outer.iter().flat_map(|c| &c.control_points).map(|p| p[axis]);
                        let lo = poles.clone().fold(f64::INFINITY,f64::min).max(native[axis][0]);
                        let hi = poles.fold(f64::NEG_INFINITY,f64::max).min(native[axis][1]);
                        if lo < hi { rational_bounds[axis] = [lo,hi]; }
                    }
                }
            }
            let mut rational_holes = Vec::new();
            let rational = if rational.is_empty() {
                None
            } else {
                let tolerance = rational_tolerance
                    .ok_or_else(|| unproved("Root flux domain contains a rational rim"))?;
                let periodic = explicit_rational_trim && periodic_face;
                if periodic && !root_outer {
                    let contours = crate::face_domain::project_periodic_pcurves(surface, &rational)?;
                    Some(crate::face_domain::FaceDomain::from_pcurves(surface, &contours, tolerance)?)
                } else {
                    let mut loops = rational.into_iter();
                    let outer = if root_outer { None } else { loops.next() };
                    for hole in loops {
                        let contours = if periodic {
                            crate::face_domain::project_periodic_pcurves(surface, &[hole])?
                        } else {
                            vec![hole]
                        };
                        rational_holes.push(crate::face_domain::FaceDomain::from_pcurves(surface, &contours, tolerance)?);
                    }
                    outer.map(|outer| {
                        crate::face_domain::FaceDomain::from_pcurves(surface, &[outer], tolerance)
                    }).transpose()?
                }
            };
            roots.push(if root_outer && !mixed_outer && !periodic_face {
                root_bounds
            } else {
                rational_bounds
            });
            domains.push(FluxDomain {
                root_outer,
                mixed, mixed_outer,
                wires,
                periodic_root_face,
                bands: face_bands,
                known: Vec::new(),
                rational,
                rational_holes,
            });
        }
        Ok(Some(Self { roots, faces: domains, area_only: false }))
    }

    /// Consume a fresh domain before collecting any winding witnesses.
    /// Area-only decisions must never escape into contact or ray queries.
    pub(super) fn for_area_integration(mut self) -> Self {
        self.area_only = true;
        self
    }

    pub fn classify(
        &mut self,
        face: usize,
        rectangle: [[f64; 2]; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<bool>> {
        let domain = &mut self.faces[face];
        if !domain.mixed.is_empty() {
            let query = rectangle.map(|r| r.map(|v| num_rational::BigRational::from_float(v).unwrap()));
            for (outer, cover) in &domain.mixed {
                let Some(inside) = cover.inside(&query) else { return Ok(None) };
                if inside != *outer { return Ok(Some(false)); }
            }
        }
        let rational = domain.classify_rational(rectangle, self.area_only)?;
        if rational != Some(true) {
            return Ok(rational);
        }
        if domain.wires.is_empty() {
            return Ok(Some(true));
        }
        if domain
            .bands
            .iter()
            .any(|&band| !rectangle_disjoint(rectangle, band))
        {
            return Ok(None);
        }
        let via = domain.known
            .iter()
            .position(|k| !rectangle_disjoint(rectangle, k.rectangle));
        let inside = if let Some(parent) = via {
            out.propagations += 1;
            domain.known[parent].inside
        } else if domain.periodic_root_face.is_some() {
            let Some(inside) = domain.classify_periodic_root(rectangle, limits, out) else {
                return Ok(None);
            };
            inside
        } else {
            let point = rectangle.map(|d| (d[0] * 0.5 + d[1] * 0.5).max(d[0]).min(d[1]));
            let mut inside = true;
            for (i, wire) in domain.wires.iter().enumerate() {
                if out.winding_queries == limits.winding_queries {
                    return Ok(None);
                }
                out.winding_queries += 1;
                let Ok(w) = wire.winding(point.map(|x| [x; 2]), limits.winding)
                else {
                    return Ok(None);
                };
                if domain.root_outer && !domain.mixed_outer && i == 0 {
                    if w == 0 {
                        inside = false;
                        break;
                    }
                    if w != 1 {
                        return Ok(None);
                    }
                } else {
                    if w == -1 {
                        inside = false;
                        break;
                    }
                    if w != 0 {
                        return Ok(None);
                    }
                }
            }
            out.seeds += 1;
            inside
        };
        domain.known.push(Known {
            rectangle,
            inside,
            via,
        });
        Ok(Some(inside))
    }
    /// A direct whole-box winding proof can resolve conservative band overlap.
    /// Unlike a witness alone, this certifies the ENTIRE query rectangle.
    pub fn classify_box(
        &mut self,
        face: usize,
        rectangle: [[f64; 2]; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Result<Option<bool>> {
        let domain = &mut self.faces[face];
        if !domain.mixed.is_empty() {
            let query = rectangle.map(|r| r.map(|v| num_rational::BigRational::from_float(v).unwrap()));
            for (outer, cover) in &domain.mixed {
                let Some(inside) = cover.inside(&query) else { return Ok(None) };
                if inside != *outer { return Ok(Some(false)); }
            }
        }
        let rational = domain.classify_rational(rectangle, self.area_only)?;
        if rational != Some(true) {
            return Ok(rational);
        }
        if let Some(parent) = domain.known.iter().position(|k| {
            (0..2).all(|a| {
                k.rectangle[a][0] <= rectangle[a][0] && rectangle[a][1] <= k.rectangle[a][1]
            })
        }) {
            let inside = domain.known[parent].inside;
            domain.known.push(Known {
                rectangle,
                inside,
                via: Some(parent),
            });
            out.propagations += 1;
            return Ok(Some(inside));
        }
        if domain.periodic_root_face.is_some() {
            let Some(inside) = domain.classify_periodic_root(rectangle, limits, out) else {
                return Ok(None);
            };
            domain.known.push(Known { rectangle, inside, via: None });
            return Ok(Some(inside));
        }
        let mut inside = true;
        for (i, wire) in domain.wires.iter().enumerate() {
            if out.winding_queries == limits.winding_queries {
                return Ok(None);
            }
            out.winding_queries += 1;
            let Ok(w) = wire.winding(rectangle, limits.winding) else {
                return Ok(None);
            };
            if domain.root_outer && !domain.mixed_outer && i == 0 {
                if w == 0 {
                    inside = false;
                    break;
                }
                if w != 1 {
                    return Ok(None);
                }
            } else {
                if w == -1 {
                    inside = false;
                    break;
                }
                if w != 0 {
                    return Ok(None);
                }
            }
        }
        domain.known.push(Known {
            rectangle,
            inside,
            via: None,
        });
        out.seeds += 1;
        Ok(Some(inside))
    }
    pub fn propagation_links(&self) -> usize {
        self.faces
            .iter()
            .flat_map(|face| &face.known)
            .filter(|k| k.via.is_some())
            .count()
    }
}


impl FluxDomain {
    fn classify_periodic_root(
        &self,
        rectangle: [[f64; 2]; 2],
        limits: RootBoundaryVolumeLimits,
        out: &mut RootBoundaryVolumeReport,
    ) -> Option<bool> {
        let queries = out.winding_queries.checked_add(self.wires.len())?;
        if queries > limits.winding_queries {
            return None;
        }
        let face = self.periodic_root_face.as_ref()?;
        out.winding_queries = queries;
        let inside = match face {
            PeriodicRootDomain::Lifted(domain) => {
                domain.classify_box(rectangle).ok()?.region() == &RootFaceRegion::InsideSupport
            }
            PeriodicRootDomain::LiftedHoles(holes) => {
                let mut inside = false;
                for hole in holes {
                    if hole.classify_box(rectangle).ok()?.region() == &RootFaceRegion::InsideSupport {
                        inside = true;
                        break;
                    }
                }
                inside
            }
            PeriodicRootDomain::Exterior(domain) => domain.qualify_periodic_face_box_from_exterior(
                0, rectangle, ss::OriginalSsPathLimits {
                    max_segments: limits.winding.max_segments,
                    geometry: limits.winding.geometry,
                    ..Default::default()
                }
            ).ok()?.inside(),
        };
        out.seeds += 1;
        // If the exterior boundary is rational, the SS-only mask describes
        // omitted material. The rational trim has already been classified.
        Some(inside == self.root_outer)
    }

    fn classify_rational(&self, rectangle: [[f64; 2]; 2], area_only: bool) -> Result<Option<bool>> {
        use nurbs_core::trim_domain::Location;
        let classify = |d: &crate::face_domain::FaceDomain| {
            if area_only { d.region.classify_for_area(rectangle, 100000) }
            else { d.classify(rectangle, 100000) }
        };
        if let Some(rational) = &self.rational {
            if !rational.contains_natural_rectangle(rectangle) { return Ok(None); }
            if !rational.contains_closed_rectangle(rectangle) {
                match classify(rational)?.location {
                    Location::Inside => (),
                    Location::Outside => return Ok(Some(false)),
                    _ => return Ok(None),
                }
            }
        }
        // Each authored hole is a standalone winding domain. Only a box
        // proved outside every hole can use the retained SS-domain bound.
        let mut unresolved_hole = false;
        for hole in &self.rational_holes {
            if !hole.contains_natural_rectangle(rectangle) { return Ok(None); }
            if let Some(bounds) = hole.literal_rectangle().filter(|_| area_only) {
                if hole.contains_closed_rectangle(rectangle)
                    && (0..2).all(|k| rectangle[k][0] < rectangle[k][1])
                {
                    return Ok(Some(false));
                }
                if disjoint_flux_interiors(rectangle, bounds) {
                    continue;
                }
            }
            match classify(hole)?.location {
                Location::Inside => return Ok(Some(false)),
                Location::Outside => (),
                _ => unresolved_hole = true,
            }
        }
        if unresolved_hole {
            return Ok(None);
        }
        Ok(Some(true))
    }
}

// A shared edge has zero area in a surface integral. Point and line probes
// still require the ordinary boundary classifier.
fn disjoint_flux_interiors(cell: [[f64; 2]; 2], hole: [[f64; 2]; 2]) -> bool {
    cell.iter().all(|[a, b]| a < b)
        && (0..2).any(|k| cell[k][1] <= hole[k][0] || hole[k][1] <= cell[k][0])
}

#[cfg(test)]
mod periodic_root_flux_tests {
    use super::*;
    use crate::root_model::{RootBrep, RootFaceContour};

    #[test]
    fn rectangular_hole_flux_preserves_slivers_and_boundary_probes() {
        let hole = [[0.25, 0.75]; 2];
        assert!(disjoint_flux_interiors([[0., 0.25], [0.3, 0.5]], hole));
        assert!(!disjoint_flux_interiors([[0., 0.25_f64.next_up()], [0.3, 0.5]], hole));
        assert!(!disjoint_flux_interiors([[0.25; 2], [0.3, 0.5]], hole));
    }

    #[test]
    fn contact_query_keeps_the_boundary_of_a_rational_hole() {
        let cube = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let domain = FluxDomain {
            root_outer: true,
            wires: vec![],
            periodic_root_face: None,
            bands: vec![],
            known: vec![],
            rational: None,
            rational_holes: vec![crate::face_domain::FaceDomain::new(&cube, 0, 1e-7).unwrap()],
        };
        let touching = [[0., 0.5], [0.25, 0.75]];
        assert_eq!(domain.classify_rational(touching, false).unwrap(), None);
        assert_eq!(domain.classify_rational(touching, true).unwrap(), Some(false));
    }

    #[allow(dead_code)]
    mod fixture {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../nurbs-core/tests/common/periodic_ss_wire.rs"));
    }

    #[test]
    fn mixed_flux_integrates_periodic_strip_bounded_by_implicit_edges() {
        let lower = fixture::wire_at_height(1.);
        let upper = fixture::wire_at_height(1.5);
        let surface = lower.edges()[0].curve().source().first().clone();
        let upper = ss::OriginalSsRootWire::new(upper.edges().iter().rev().map(|edge| {
            ss::OriginalSsRootEdge::new(edge.end().clone(), edge.start().clone()).unwrap()
        }).collect()).unwrap();
        let contour = |wire: ss::OriginalSsRootWire| RootFaceContour {
            supports: vec![0; wire.edges().len()],
            wire,
        };
        let root = RootBrep::periodic_face_contours(
            surface, contour(lower), vec![contour(upper)], 1e-7,
        ).unwrap();
        let mixed = MixedBrep::from_root(&root).unwrap();
        let proof = shell_volume(
            mixed.topology(), &[brep_topology::FaceUse { face: 0, reversed: false }],
            Some(1e-8), RootBoundaryVolumeLimits { axis: 0, absolute_error: 0.2, ..Default::default() },
        ).unwrap();
        let [lo, hi] = proof.signed_bounds.expect(proof.reason);
        let expected = std::f64::consts::FRAC_PI_2;
        assert!(proof.accuracy_proven && lo <= expected && expected <= hi,
            "{}: [{lo}, {hi}], {} cells and {} queries", proof.reason, proof.cells, proof.winding_queries);
    }

    #[test]
    fn mixed_sewing_and_flux_certify_closed_periodic_band() {
        use crate::root_model::{QualifiedRootShellPositiveFlux, RootPeriodicBandLimits, RootShellFluxLimits};
        use super::super::super::patch_shells::{admit_disjoint_boolean_shells, sew_selected_shells};

        let lower = fixture::section_at_height(1.);
        let upper = fixture::section_at_height(1.5);
        let swapped = ss::FiberSources::new(upper.source().second(), upper.source().first()).unwrap();
        let upper = ss::qualify_periodic_plane_ss(&swapped, Default::default()).unwrap();
        assert_ne!(lower.periodic_surface(), upper.periodic_surface());
        let band = QualifiedRootShellPositiveFlux::qualify_periodic_band(
            [&lower, &upper], 1e-7,
            RootPeriodicBandLimits {
                max_chart_attempts: 64,
                max_orientation_probes: 128,
                max_chart_spans: 8192,
                max_contact_cells: 4096,
                flux: RootShellFluxLimits {
                    axis: 2, origin: 1., max_cells: 2048, max_spans: 8192, max_depth: 16,
                    winding: Default::default(),
                },
            },
        ).unwrap();
        let mixed = MixedBrep::from_root(&band.to_body().unwrap()).unwrap();
        let topology = mixed.topology();
        let mut reversed_source = topology.clone();
        for edge in &mut reversed_source.edges {
            let MixedEdge::Root(root) = &edge.curve else { unreachable!() };
            edge.curve = MixedEdge::Root(ss::OriginalSsRootEdge::new(root.end().clone(), root.start().clone()).unwrap());
            edge.vertices.swap(0, 1);
        }
        for coedge in reversed_source.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
            let MixedPcurve::Root(curve) = &mut coedge.pcurve else { unreachable!() };
            coedge.reversed = !coedge.reversed;
            curve.reversed = coedge.reversed;
        }
        let patches = topology.shells[0].faces.iter().cloned().enumerate().map(|(i, face)| {
            (if i == 0 { &reversed_source } else { topology }, [face])
        });
        let sewn = sew_selected_shells(patches, topology.tolerance_mm).unwrap();
        let topology = sewn.topology();
        assert_eq!(topology.faces.len(), 3);
        assert_eq!(topology.edges.len(), 8);
        assert_eq!(topology.shells.len(), 1);
        assert!(topology.shells[0].closed && topology.boundary_edges().is_empty());
        for axis in [0, 2] {
            let (body, [lo, hi]) = admit_disjoint_boolean_shells(
                sewn.clone(), &[[0., 0., 1.], [1., 0.317, 0.173]], Default::default(),
                RootBoundaryVolumeLimits {
                    axis, origin: 1., absolute_error: 0.2,
                    arc_subdivisions: 32, cells: 32768, spans: 131072,
                    ..Default::default()
                },
            ).unwrap();
            assert_eq!(body.topology().bodies.len(), 1);
            assert!(body.topology().bodies[0].inner_shells.is_empty());
            let expected = std::f64::consts::FRAC_PI_2;
            assert!(lo <= expected && expected <= hi && hi - lo <= 0.2, "axis {axis}: [{lo}, {hi}]");
        }
    }

    #[test]
    fn rational_periodic_outer_excludes_the_implicit_band() {
        mod cylinder_fixture {
            use crate as brep_core;
            include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/full_periodic_cylinder.rs"));
        }
        let lower = fixture::wire_at_height(1.);
        let upper = fixture::wire_at_height(1.5);
        let surface = lower.edges()[0].curve().source().first().clone();
        let upper = ss::OriginalSsRootWire::new(upper.edges().iter().rev().map(|edge| {
            ss::OriginalSsRootEdge::new(edge.end().clone(), edge.start().clone()).unwrap()
        }).collect()).unwrap();
        let contour = |wire: ss::OriginalSsRootWire| RootFaceContour {
            supports: vec![0; wire.edges().len()], wire,
        };
        let strip = RootBrep::periodic_face_contours(
            surface.clone(), contour(lower), vec![contour(upper)], 1e-7,
        ).unwrap();
        let cylinder = MixedBrep::from_legacy(&cylinder_fixture::source()).unwrap();
        assert_eq!(cylinder.topology().faces[0].surface, surface);
        let root = MixedBrep::from_root(&strip).unwrap();
        let (combined, _) = cylinder.concatenate(&root).unwrap().into_parts();
        let mut topology = combined.topology().clone();
        let strip = topology.faces.last().unwrap();
        topology.faces[0].holes = std::iter::once(strip.outer).chain(strip.holes.iter().copied()).collect();
        let mut report = RootBoundaryVolumeReport {
            signed_bounds: None, accuracy_proven: false, cells: 0, spans: 0,
            band_queries: 0, winding_queries: 0, seeds: 0, propagations: 0, reason: "",
        };
        let limits = RootBoundaryVolumeLimits::default();
        let mut domain = Domains::from_shell(
            &topology, &[brep_topology::FaceUse { face: 0, reversed: false }],
            Some(1e-8), limits, &mut report,
        ).unwrap().unwrap();
        for u in [[0., 0.125], [3.875, 4.]] {
            for (v, material) in [([0.25, 0.375], true), ([0.5625, 0.6875], false), ([0.875, 0.9375], true)] {
                assert_eq!(domain.classify_box(0, [u, v], limits, &mut report).unwrap(), Some(material));
            }
        }
    }
}

#[cfg(test)]
mod rational_trim_tests {
    use super::*;

    #[test]
    fn root_band_covers_both_sides_of_a_periodic_seam() {
        let band = [[0.875, 1.125], [0.25, 0.75]];
        let tiles = project_root_band(band, [[0., 1.]; 2], [true, false]);
        assert_eq!(tiles, [
            [[0., 0.125], [0.25, 0.75]],
            [[0.875, 1.], [0.25, 0.75]],
        ]);
        assert!(tiles.iter().all(|&tile| rectangle_disjoint(tile, [[0.375, 0.625], [0.25, 0.75]])));
        assert!(!rectangle_disjoint(tiles[0], [[0., 0.125], [0.25, 0.75]]));
    }

    #[test]
    fn rational_flux_honors_active_coedge_intervals() {
        let cuboid = crate::cuboid([0.; 3], [2.; 3]).unwrap();
        let model = MixedBrep::from_legacy(&cuboid).unwrap();
        let mut topology = model.topology().clone();
        for coedge in topology.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
            let MixedPcurve::Rational(curve) = &coedge.pcurve else { unreachable!() };
            let [start, end] = [&curve.control_points[0], &curve.control_points[1]];
            let mut extended = crate::line(
                start.iter().zip(end).map(|(a, b)| 2. * a - b).collect(),
                start.iter().zip(end).map(|(a, b)| 2. * b - a).collect(),
            );
            extended.knots = vec![-1., -1., 2., 2.];
            *coedge = brep_topology::Coedge::new(coedge.edge, coedge.reversed, MixedPcurve::Rational(extended))
                .with_trim(brep_topology::CoedgeTrim {
                    curve_parameter: [0., 1.],
                    pcurve_parameter: [0., 1.],
                    periodic_lift: [[0; 2]; 2],
                }).unwrap();
        }
        let proof = shell_volume(
            &topology, &topology.shells[0].faces, Some(1e-8), Default::default(),
        ).unwrap();
        let [lo, hi] = proof.signed_bounds.unwrap();
        assert!(proof.accuracy_proven && lo <= 8. && 8. <= hi);
    }

    #[test]
    fn rational_flux_projects_a_trim_across_the_periodic_seam() {
        let model = MixedBrep::from_legacy(&crate::cuboid([0.; 3], [1.; 3]).unwrap()).unwrap();
        let mut topology = model.topology().clone();
        topology.faces[0].surface = super::super::super::super::finite_cover_tests::periodic_test_wall();
        let wire = topology.faces[0].outer;
        for coedge in &mut topology.loops[wire].coedges {
            let MixedPcurve::Rational(curve) = &mut coedge.pcurve else { unreachable!() };
            for point in &mut curve.control_points {
                point[0] = 0.75 + 0.5 * point[0];
                point[1] = 0.25 + 0.5 * point[1];
            }
            let lifts = [curve.control_points.first().unwrap(), curve.control_points.last().unwrap()]
                .map(|point| [point[0].floor() as i32, 0]);
            *coedge = coedge.clone().with_trim(brep_topology::CoedgeTrim {
                curve_parameter: [0., 1.],
                pcurve_parameter: [0., 1.],
                periodic_lift: lifts,
            }).unwrap();
        }
        let mut report = RootBoundaryVolumeReport {
            signed_bounds: None, accuracy_proven: false, cells: 0, spans: 0,
            band_queries: 0, winding_queries: 0, seeds: 0, propagations: 0, reason: "",
        };
        let domain = Domains::from_shell(
            &topology, &[brep_topology::FaceUse { face: 0, reversed: false }],
            Some(1e-8), Default::default(), &mut report,
        ).unwrap().unwrap();
        for (u, expected) in [(0.125, true), (0.5, false), (0.875, true)] {
            assert_eq!(
                domain.faces[0].classify_rational([[u, u], [0.5, 0.5]], false).unwrap(),
                Some(expected),
            );
        }
    }
}
