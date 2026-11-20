//! Root-owned contact cuts and fresh G2/global admission of their replacement.
use super::{EmbeddedPatchLimits, OwnedPatchSet, SewPatch, SewnPatchSet};
use crate::{Model, boundary_embedding, face_cut::ContactRetention};
use nurbs_core::Result;

pub enum ContactPatchFailure {
    Construction(nurbs_core::Error),
    EndRegion(super::ContactEndNormals),
    RadiusAudit(nurbs_core::Error),
    RadiusUnproven(Box<crate::fillet_radius::Report>),
    GlobalAudit(nurbs_core::Error),
    Unproven(Box<boundary_embedding::Report>),
}
impl std::fmt::Debug for ContactPatchFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Construction(e) => f.debug_tuple("Construction").field(e).finish(),
            Self::EndRegion(r) => f.debug_tuple("ExpandContactEndRegion").field(r).finish(),
            Self::RadiusAudit(e) => f.debug_tuple("RadiusAudit").field(e).finish(),
            Self::RadiusUnproven(r) => f.debug_struct("RadiusUnproven")
                .field("decision", &r.decision)
                .field("reason", &r.reason)
                .field("witness", &r.violation_witness).finish(),
            Self::GlobalAudit(e) => f.debug_tuple("GlobalAudit").field(e).finish(),
            Self::Unproven(r) => f.debug_struct("GlobalUnproven")
                .field("exact_lifts", &r.agreement.all_equal)
                .field("injective_faces", &r.intersections.faces.all_faces_injective)
                .field("pairs_classified", &r.intersections.pairs.all_pairs_classified).finish(),
        }
    }
}
impl std::fmt::Display for ContactPatchFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{self:?}") }
}
impl std::error::Error for ContactPatchFailure {}

/// Actual saved body, G2/curvature <=10/mm and fresh whole-boundary embedding.
/// Radius, material nesting/volume and thickness still require separate proofs.
pub struct ContactPatchBody {
    retention: ContactRetention,
    assembly: SewnPatchSet,
    global: boundary_embedding::Report,
    contact_edges: [usize; 2],
    contact_skin_faces: [usize; 2],
    retained_root_edges: [usize; 2],
    root_vertices: [usize; 2],
    contact_radius: Option<crate::fillet_radius::Report>,
}

/// Limits for checking the requested radius against both retained supports.
pub struct ContactRadiusLimits {
    pub sides: [f64; 2],
    pub tolerance_mm: f64,
    pub max_cells: usize,
    pub max_exact: u64,
}

/// One affine center field for a saved replacement face, in world millimeters.
pub struct ContactSkinCenter {
    pub face: usize,
    pub center: [[f64; 4]; 3],
}

impl ContactPatchBody {
    /// Saved contact edges, ordered by the original support-face identities.
    pub fn contact_edges(&self) -> [usize; 2] { self.contact_edges }
    /// Check the originally requested constant radius on the two saved
    /// contact interfaces. Sides refer to the retained charts' unit normals.
    pub fn inspect_requested_radius(
        &self,
        sides: [f64; 2],
        tolerance_mm: f64,
        max_cells: usize,
        max_exact: u64,
    ) -> Result<crate::fillet_radius::Report> {
        inspect_radius(
            &self.retention,
            self.model(),
            self.contact_skin_faces,
            self.contact_edges,
            ContactRadiusLimits { sides, tolerance_mm, max_cells, max_exact },
        )
    }
    pub fn qualified_contact_radius(&self) -> Option<&crate::fillet_radius::Report> {
        self.contact_radius.as_ref()
    }

    /// Bound radial error on every replacement face against its supplied
    /// center field and the original requested radius. Center correspondence
    /// with the contact balls must be established separately.
    pub fn inspect_requested_skin_radius(
        &self,
        centers: &[ContactSkinCenter],
        tolerance_mm: f64,
        max_coefficients: usize,
    ) -> Result<nurbs_core::skin_radius::Report> {
        let model = self.model();
        if centers.len() != self.patch_faces().len()
            || !tolerance_mm.is_finite()
            || tolerance_mm <= 0.
            || tolerance_mm > model.tolerance_mm
            || !(1..=2_000_000).contains(&max_coefficients)
        {
            return Err(nurbs_core::Error::new(
                "BREP_CONTACT_SKIN_RADIUS_INPUT",
                "Need a center field for every replacement face and bounded model tolerance and work",
            ));
        }
        let mut by_face = std::collections::BTreeMap::new();
        for entry in centers {
            if by_face.insert(entry.face, entry.center).is_some()
                || entry.center.iter().flatten().any(|value| !value.is_finite())
            {
                return Err(nurbs_core::Error::new(
                    "BREP_CONTACT_SKIN_RADIUS_INPUT",
                    "Each replacement face needs a distinct finite center field",
                ));
            }
        }
        if self.patch_faces().iter().any(|face| !by_face.contains_key(face)) {
            return Err(nurbs_core::Error::new(
                "BREP_CONTACT_SKIN_RADIUS_INPUT",
                "A center field does not belong to a replacement face",
            ));
        }
        let radius = [0., 0., 0., self.retention.roots().requested_radius_mm()];
        let mut result = nurbs_core::skin_radius::Report {
            radial_error_upper_mm: Some(0.),
            within_tolerance: true,
            coefficient_work: 0,
        };
        for face in self.patch_faces() {
            let remaining = max_coefficients - result.coefficient_work;
            if remaining == 0 {
                result.radial_error_upper_mm = None;
                result.within_tolerance = false;
                break;
            }
            let report = nurbs_core::skin_radius::inspect_affine_field(
                &model.faces[*face].surface, by_face[face], radius, tolerance_mm, remaining,
            )?;
            result.coefficient_work += report.coefficient_work;
            result.within_tolerance &= report.within_tolerance;
            result.radial_error_upper_mm = result
                .radial_error_upper_mm
                .zip(report.radial_error_upper_mm)
                .map(|(a, b)| a.max(b));
        }
        Ok(result)
    }
    /// Saved outer fragments in the original 3D edge's parameter order.
    pub fn retained_root_edges(&self) -> [usize; 2] {
        self.retained_root_edges
    }
    /// Saved vertices at the two ends of the replaced source interval.
    pub fn root_vertices(&self) -> [usize; 2] {
        self.root_vertices
    }
    pub fn model(&self) -> &Model { self.assembly.model() }
    pub fn retention(&self) -> &ContactRetention { &self.retention }
    pub fn patch_faces(&self) -> &[usize] { self.assembly.patch_faces() }
    pub fn seams(&self) -> &crate::sweep_smoothness::geometric::Report { self.assembly.seams() }
    pub fn fields(&self) -> &[crate::face_curvature::Report] { self.assembly.fields() }
    pub fn closure(&self) -> &crate::watertight::QualifiedReport { self.assembly.closure() }
    pub fn global(&self) -> &boundary_embedding::Report { &self.global }
}

fn inspect_radius(
    retention: &ContactRetention,
    model: &Model,
    skin_faces: [usize; 2],
    edges: [usize; 2],
    limits: ContactRadiusLimits,
) -> Result<crate::fillet_radius::Report> {
    let roots = retention.roots();
    let [a, b] = roots.contacts().each_ref().map(|contact| contact.curve.domain());
    crate::fillet_radius::inspect_model_skins(
        model, skin_faces, edges,
        [a[0].min(b[0]), a[1].max(b[1])],
        crate::fillet_radius::RadiusCheck {
            law: &nurbs_core::offset::fillet_surfaces::RadiusLaw::Constant(roots.requested_radius_mm()),
            sides: limits.sides,
            tolerance_mm: limits.tolerance_mm,
            max_cells: limits.max_cells,
            max_exact: limits.max_exact,
        },
    )
}
/// Consume the privately bound material plan. Only its selected discarded
/// sectors may be replaced; all original retained surfaces remain unchanged.
/// Construction and global work limits apply to these fresh admission stages;
/// root/face-planning ledgers remain separately available through retention.
/// No trusted geometry flags or caller-provided G2/global reports are accepted.
pub fn sew_contact_g2_patch_set<F>(
    retention: ContactRetention, key: &str, tolerance_uv: f64,
    limits: EmbeddedPatchLimits, construct: F,
) -> std::result::Result<ContactPatchBody, ContactPatchFailure>
where F: FnOnce(&ContactRetention) -> Result<OwnedPatchSet> {
    sew_contact_patch(retention, key, tolerance_uv, limits, None, construct)
}

/// Admit a G2 body only if the actual saved contact interfaces also satisfy
/// the original radius law. This gate precedes the global embedding audit.
pub fn sew_radius_qualified_contact_g2_patch_set<F>(
    retention: ContactRetention, key: &str, tolerance_uv: f64,
    limits: EmbeddedPatchLimits, radius: ContactRadiusLimits, construct: F,
) -> std::result::Result<ContactPatchBody, ContactPatchFailure>
where F: FnOnce(&ContactRetention) -> Result<OwnedPatchSet> {
    sew_contact_patch(retention, key, tolerance_uv, limits, Some(radius), construct)
}

fn sew_contact_patch<F>(
    retention: ContactRetention, key: &str, tolerance_uv: f64,
    limits: EmbeddedPatchLimits, radius: Option<ContactRadiusLimits>, construct: F,
) -> std::result::Result<ContactPatchBody, ContactPatchFailure>
where F: FnOnce(&ContactRetention) -> Result<OwnedPatchSet> {
    // Reconstruct root ownership and every cut before using their saved roles.
    retention.reverify().map_err(ContactPatchFailure::Construction)?;
    let ends = super::inspect_contact_end_normals(&retention)
        .map_err(ContactPatchFailure::Construction)?;
    if ends.needs_expansion() { return Err(ContactPatchFailure::EndRegion(ends)); }
    let plan = retention.plan();
    let selected = plan.regions.iter().flat_map(|r| r.discard_faces.iter().copied()).collect::<Vec<_>>();
    let authored = construct(&retention).map_err(ContactPatchFailure::Construction)?;
    let patches = authored.patches.iter().map(|p| SewPatch {
        surface: &p.surface, loops: &p.loops, reversed: p.reversed,
    }).collect::<Vec<_>>();
    let mut assembly = super::sew_g2_patch_set(
        &plan.model,
        super::PatchReplacement {
            selected: &selected,
            new_vertices: &authored.vertices,
            new_edges: &authored.edges,
            patches: &patches,
        },
        key,
        tolerance_uv,
        limits.construction,
    ).map_err(ContactPatchFailure::Construction)?;
    // Map every retained descendant through the actual replacement, never a
    // count or caller identity claim. Check literal source coefficients again.
    for region in &plan.regions {
        for &face in &region.retained_faces {
            let Some(saved) = assembly.source_faces()[face] else {
                return Err(ContactPatchFailure::Construction(super::refused("A planned retained contact support was removed")));
            };
            if assembly.model().faces[saved].surface != plan.model.faces[face].surface {
                return Err(ContactPatchFailure::Construction(super::refused("Saved retained contact support coefficients changed")));
            }
        }
    }
    // Bind complete original contacts through both cuts and actual sewing maps.
    // Cut request order is not the original support order.
    let mut contact_edges = [0; 2];
    let mut contact_skin_faces = [0; 2];
    for side in 0..2 {
        let original_face = retention.roots().branch().contacts[side].face;
        let regions = plan.regions.iter().filter(|r|
            retention.roots().model().1.faces[r.source_face] == original_face
        ).collect::<Vec<_>>();
        if regions.len() != 1 {
            return Err(ContactPatchFailure::Construction(super::refused("Contact support lost its unique original face role")));
        }
        let candidates = regions[0].cut_edges.iter().copied().filter(|&e|
            plan.model.edges[e].curve == retention.roots().contacts()[side].curve
        ).collect::<Vec<_>>();
        if candidates.len() != 1 {
            return Err(ContactPatchFailure::Construction(super::refused("Complete original contact has no unique cut edge")));
        }
        let saved = assembly.source_edges()[candidates[0]].ok_or_else(||
            ContactPatchFailure::Construction(super::refused("Sewing removed an original contact edge")))?;
        if assembly.model().edges[saved].curve != retention.roots().contacts()[side].curve {
            return Err(ContactPatchFailure::Construction(super::refused("Sewing changed the original contact curve")));
        }
        let mut hits = Vec::new();
        for (face, f) in assembly.model().faces.iter().enumerate() {
            for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for c in &assembly.model().loops[w].coedges {
                    if c.edge == saved { hits.push(face); }
                }
            }
        }
        let skins = hits.iter().copied().filter(|f| assembly.patch_faces().contains(f)).collect::<Vec<_>>();
        if hits.len() != 2 || skins.len() != 1
            || !regions[0].retained_faces.iter().any(|&f|
                assembly.source_faces()[f].is_some_and(|mapped| hits.contains(&mapped))) {
            return Err(ContactPatchFailure::Construction(super::refused("Saved contact does not join its retained support to one replacement face")));
        }
        contact_edges[side] = saved;
        contact_skin_faces[side] = skins[0];
    }
    if contact_edges[0] == contact_edges[1] {
        return Err(ContactPatchFailure::Construction(super::refused("Distinct contact sides collapsed to one edge")));
    }
    let source_fragments = retention.roots().partition().edges();
    let original_tails = [source_fragments[0], source_fragments[2]];
    let mut retained_root_edges = [0; 2];
    let mut root_vertices = [0; 2];
    let saved = assembly.model();
    let root_failure = || {
        ContactPatchFailure::Construction(super::refused(
            "Sewing changed a retained source-edge fragment or its root endpoint",
        ))
    };
    for (side, original) in original_tails.into_iter().enumerate() {
        let edge = assembly.source_edges()[original].ok_or_else(root_failure)?;
        let [a, b] = plan.model.edges[original].vertices;
        let vertices = [
            assembly.source_vertices()[a].ok_or_else(root_failure)?,
            assembly.source_vertices()[b].ok_or_else(root_failure)?,
        ];
        if saved.edges[edge].vertices != vertices
            || saved.edges[edge].curve != plan.model.edges[original].curve
            || saved.1.edges[edge] != plan.model.1.edges[original]
            || [a, b].into_iter().zip(vertices).any(|(old, new)| {
                saved.vertices[new] != plan.model.vertices[old]
                    || saved.1.vertices[new] != plan.model.1.vertices[old]
            })
        {
            return Err(root_failure());
        }
        retained_root_edges[side] = edge;
        root_vertices[side] = vertices[1 - side];
    }
    let contact_radius = if let Some(limits) = radius {
        let report = inspect_radius(&retention, saved, contact_skin_faces, contact_edges, limits)
            .map_err(ContactPatchFailure::RadiusAudit)?;
        if report.decision != crate::fillet_radius::Decision::WithinTolerance {
            return Err(ContactPatchFailure::RadiusUnproven(Box::new(report)));
        }
        Some(report)
    } else {
        None
    };
    let global = boundary_embedding::inspect_with_linear(assembly.model(), tolerance_uv,
        limits.global, limits.linear_cells).map_err(ContactPatchFailure::GlobalAudit)?;
    if !global.proven { return Err(ContactPatchFailure::Unproven(Box::new(global))); }
    assembly.rebase_change_set(retention.roots().partition().source());
    Ok(ContactPatchBody {
        retention, assembly, global, contact_edges, contact_skin_faces, retained_root_edges, root_vertices, contact_radius,
    })
}
