//! Immutable material ownership after continuous boundary, nesting and material
//! orientation proofs. A topology/sampled solid audit cannot construct this type.
use crate::{Error, Model, Result, ray_parity, volume_validity};
use std::sync::Arc;
#[derive(Clone, Copy)]
pub struct AdmissionPolicy {
    pub tolerance_uv: f64,
    pub max_linear_cells: usize,
    pub geometry: volume_validity::Limits,
}
#[derive(Clone)]
pub struct QualifiedClosedSolid {
    model: Arc<Model>,
    geometry: Arc<volume_validity::Report>,
    policy: AdmissionPolicy,
}
pub struct ClosedSolidAdmission {
    model: Arc<Model>,
    geometry: Arc<volume_validity::Report>,
    solid: Option<QualifiedClosedSolid>,
}
impl ClosedSolidAdmission {
    pub fn geometry(&self) -> &volume_validity::Report {
        &self.geometry
    }
    pub fn candidate(&self) -> &Model {
        &self.model
    }
    pub fn solid(&self) -> Option<&QualifiedClosedSolid> {
        self.solid.as_ref()
    }
    pub fn into_solid(self) -> Option<QualifiedClosedSolid> {
        self.solid
    }
}
impl QualifiedClosedSolid {
    pub(crate) fn admission_policy(&self) -> AdmissionPolicy {
        self.policy
    }

    pub fn model(&self) -> &Model {
        &self.model
    }
    /// A whole-chart injectivity proof also applies after changing the face trim.
    /// Quotient and seam proofs are local to the original topology.
    pub fn proves_carrier_injective(&self, surface: &crate::Surface) -> bool {
        self.geometry.boundary.intersections.faces.faces.iter().any(|face| {
            (face.result.as_ref().is_some_and(|r| r.proven)
                || face.linear.as_ref().is_some_and(|r| r.certified))
                && &self.model.faces[face.face].surface == surface
        })
    }

    pub fn geometry(&self) -> &volume_validity::Report {
        &self.geometry
    }
    pub fn reverify(&self) -> Result<()> {
        let fresh = qualify_impl((*self.model).clone(), self.policy, !self.geometry.boundary.proven)?;
        if fresh.solid.is_none() {
            return Err(Error::new(
                "BREP_CLOSED_SOLID_UNPROVED",
                "Closed material geometry could not be re-established",
            ));
        }
        Ok(())
    }
    /// Classify a rational world point by ray parity. For a nonbinary
    /// coordinate, prove the box joining the query to its binary representative
    /// is disjoint from the entire boundary before using that representative.
    pub fn classify_rational_point(
        &self, point: &[num_rational::BigRational; 3], directions: &[[f64; 3]],
        max_cells: usize, max_domain_cells: usize, separation_cells: usize,
    ) -> Result<ray_parity::PointReport> {
        let mut binary = [0.; 3];
        let mut world = [[0.; 2]; 3];
        for (k, q) in point.iter().enumerate() {
            (binary[k], world[k]) = binary_enclosure(q)?;
        }
        if world.iter().any(|[lo, hi]| lo != hi) {
            exclude_surface_box(self.model.faces.iter().map(|f| (&f.surface,
                crate::boolean_robustness::surface_uv_domains(&f.surface))), world, separation_cells,
                || Error::new("BREP_CLOSED_SOLID_UNPROVED", "Material witness separation budget exhausted"),
                || Error::new("BREP_CLOSED_SOLID_UNPROVED", "Material witness separation remains unresolved"))?;
        }
        self.classify_point(binary, directions, max_cells, max_domain_cells)
    }

    /// Classify a rational native-UV witness of an authored bounded face.
    /// None denotes a point outside the source face, including its holes.
    pub fn classify_face_witness(
        &self, source: &Model, face: usize, uv: &[num_rational::BigRational; 2],
        directions: &[[f64; 3]], limits: BooleanFaceSeedLimits, tolerance_uv: f64,
    ) -> Result<Option<bool>> {
        use nurbs_core::interval_eval::{Interval, evaluate_surface_interval};
        use nurbs_core::trim_domain::Location;
        let domain = crate::face_domain::FaceDomain::new(source, face, tolerance_uv)?;
        let surface = &source.faces[face].surface;
        let natural = crate::boolean_robustness::surface_uv_domains(surface);
        let bounds = [binary_enclosure(&uv[0])?.1, binary_enclosure(&uv[1])?.1];
        for (axis, [lo, hi]) in natural.into_iter().enumerate() {
            if uv[axis] < num_rational::BigRational::from_float(lo).unwrap()
                || uv[axis] > num_rational::BigRational::from_float(hi).unwrap() {
                if [surface.periodic_u, surface.periodic_v][axis] {
                    return Err(Error::new("BREP_MATERIAL_SEED_UNPROVED", "Face witness needs a lifted periodic chart"));
                }
                return Ok(None);
            }
        }
        let span_count = |knots: &[f64], [lo, hi]: [f64; 2]| {
            knots.windows(2).filter(|k| k[0] < k[1] && k[0] <= hi && lo <= k[1]).count()
        };
        let spans = span_count(&surface.knots_u, bounds[0]).checked_mul(span_count(&surface.knots_v, bounds[1]));
        if spans.is_none_or(|n| n == 0 || n > limits.material.source_spans) {
            return Err(Error::new("BREP_MATERIAL_SEED_UNPROVED", "Face witness span allowance exhausted"));
        }
        match domain.classify(bounds, limits.domain_cells)?.location {
            Location::Outside => return Ok(None),
            Location::Inside => (),
            _ => return Err(Error::new("BREP_MATERIAL_SEED_UNPROVED", "Ambiguous face witness at trim")),
        }
        let [u, v] = bounds;
        let image = evaluate_surface_interval(surface, Interval::new(u[0], u[1])?, Interval::new(v[0], v[1])?)?;
        let world = std::array::from_fn(|k| [image[k].lo, image[k].hi]);
        let material = separation::qualify(self, world, directions, limits.material, 0)?;
        Ok(Some(material.inside))
    }

    /// Classify sectors expressed in two world coordinates on an affine plane.
    /// Pull each witness back to the authored face chart so holes and outer
    /// trims participate in the same material decision as native UV sectors.
    pub fn projected_plane_sector_dispositions(
        &self, source: &QualifiedClosedSolid, face: usize,
        cycles: &crate::profile_certificate::OwnedOriginalCarrierCycles, axes: [usize; 2],
        operation: BooleanMaterialOp, side: BooleanSourceSide, directions: &[[f64; 3]],
        limits: BooleanFaceSeedLimits,
    ) -> Result<Vec<BooleanFaceDisposition>> {
        use num_rational::BigRational as Q;
        let error = || Error::new("BREP_MATERIAL_SEED_UNPROVED", "Projected sectors require an invertible affine plane chart");
        let s = &source.model().faces.get(face).ok_or_else(error)?.surface;
        if axes.iter().any(|&axis| axis >= 3) || axes[0] == axes[1]
            || s.degree_u != 1 || s.degree_v != 1 || s.periodic_u || s.periodic_v
            || s.control_points.len() != 2 || s.control_points.iter().any(|row| row.len() != 2)
            || s.weights.iter().flatten().any(|w| *w != s.weights[0][0])
            || [&s.knots_u, &s.knots_v].iter().any(|k| k.len() != 4 || k[0] != k[1] || k[2] != k[3]) {
            return Err(error());
        }
        let q = |x| Q::from_float(x).ok_or_else(error);
        let origin = &s.control_points[0][0];
        // Only the projection must be affine. The height is evaluated on
        // the original surface by classify_face_witness below; a bilinear
        // saddle with the same XY chart uses exactly the same inverse map.
        let [x,y] = axes;
        let vector = |u: usize, v: usize| -> Result<[Q; 2]> {
            let p = &s.control_points[u][v];
            Ok([q(p[x])? - q(origin[x])?, q(p[y])? - q(origin[y])?])
        };
        let a = vector(1,0)?;
        let b = vector(0,1)?;
        let diagonal = vector(1,1)?;
        let det = &a[0]*&b[1] - &a[1]*&b[0];
        if det == Q::from_integer(0.into()) || (0..2).any(|k| &a[k]+&b[k] != diagonal[k]) {
            return Err(error());
        }
        let knots = [&s.knots_u, &s.knots_v];
        cycles.left_sector_points(Default::default())?.into_iter().map(|point| {
            let dx = &point[0] - q(origin[x])?;
            let dy = &point[1] - q(origin[y])?;
            let mut uv = [(&dx*&b[1] - &dy*&b[0])/&det, (&a[0]*dy - &a[1]*dx)/&det];
            for (t, k) in uv.iter_mut().zip(knots) {
                *t = q(k[1])? + &*t * (q(k[2])? - q(k[1])?);
            }
            let inside = self.classify_face_witness(source.model(), face, &uv, directions,
                limits, source.policy.tolerance_uv)?;
            Ok(inside.map_or(BooleanFaceDisposition::Discard, |other| operation.face_disposition(side, other)))
        }).collect()
    }

    /// Evaluate the requested Boolean disposition at each native-chart sector
    /// witness. Extending a decision to its region requires complete SS coverage.
    pub fn face_sector_dispositions(
        &self, source: &QualifiedClosedSolid, face: usize,
        cycles: &crate::profile_certificate::OwnedOriginalCarrierCycles,
        operation: BooleanMaterialOp, side: BooleanSourceSide, directions: &[[f64; 3]],
        limits: BooleanFaceSeedLimits,
    ) -> Result<Vec<BooleanFaceDisposition>> {
        cycles.left_sector_points(Default::default())?.iter().map(|point| {
            let inside = self.classify_face_witness(source.model(), face, point, directions,
                limits, source.policy.tolerance_uv)?;
            Ok(inside.map_or(BooleanFaceDisposition::Discard, |other|
                operation.face_disposition(side, other)))
        }).collect()
    }

    /// The owned closed embedded material boundary establishes the precondition
    /// which a standalone parity report deliberately leaves to its caller.
    pub fn classify_point(
        &self,
        point: [f64; 3],
        directions: &[[f64; 3]],
        max_cells: usize,
        max_domain_cells: usize,
    ) -> Result<ray_parity::PointReport> {
        ray_parity::classify_point(
            &self.model,
            point,
            directions,
            self.policy.tolerance_uv,
            max_cells,
            max_domain_cells,
        )
    }
}
fn binary_enclosure(q: &num_rational::BigRational) -> Result<(f64, [f64; 2])> {
    use num_rational::BigRational;
    use num_traits::ToPrimitive;
    let x = q.to_f64().filter(|v| v.is_finite()).ok_or_else(||
        Error::new("BREP_INVALID_INPUT", "Material query exceeds finite binary coordinates"))?;
    let rounded = BigRational::from_float(x).unwrap();
    let bounds = match rounded.cmp(q) {
        std::cmp::Ordering::Equal => [x, x],
        std::cmp::Ordering::Less => [x, x.next_up()],
        std::cmp::Ordering::Greater => [x.next_down(), x],
    };
    let [lo, hi] = bounds;
    if !BigRational::from_float(lo).is_some_and(|l| l <= *q)
        || !BigRational::from_float(hi).is_some_and(|h| *q <= h) {
        return Err(Error::new("BREP_INVALID_INPUT", "Material query has no finite enclosure"));
    }
    Ok((x, bounds))
}

/// Bound every support away from a closed world-space box. Using the entire
/// support also covers any subset retained by the face trim.
pub(crate) fn exclude_surface_box<'a>(
    surfaces: impl IntoIterator<Item = (&'a crate::Surface, [[f64; 2]; 2])>,
    world: [[f64; 2]; 3], max_cells: usize,
    exhausted: impl Fn() -> Error, unresolved: impl Fn() -> Error,
) -> Result<()> {
    use nurbs_core::interval_eval::{Interval, evaluate_surface_interval};
    let mut remaining = max_cells;
    for (surface, domain) in surfaces {
        let mut pending = vec![domain];
        while let Some(mut cell) = pending.pop() {
            remaining = remaining.checked_sub(1)
                .ok_or_else(&exhausted)?;
            let [[u0, u1], [v0, v1]] = cell;
            let enclosure = evaluate_surface_interval(
                surface, Interval::new(u0, u1)?, Interval::new(v0, v1)?,
            )?;
            if enclosure.iter().zip(world).any(|(v, [lo, hi])| v.hi < lo || hi < v.lo) {
                continue;
            }
            let axis = usize::from(v1 - v0 > u1 - u0);
            let [lo, hi] = cell[axis];
            let mid = lo * 0.5 + hi * 0.5;
            if !(lo < mid && mid < hi) {
                return Err(unresolved());
            }
            let mut upper = cell;
            cell[axis][1] = mid;
            upper[axis][0] = mid;
            pending.extend([upper, cell]);
        }
    }
    Ok(())
}
pub fn qualify(model: Model, policy: AdmissionPolicy) -> Result<ClosedSolidAdmission> {
    qualify_impl(model,policy,false)
}

/// Admit a saved prism with legacy normalized cap curves after reproducing
/// their construction and rechecking the recovered Cartesian charts.
pub fn qualify_with_legacy_prism_caps(model: Model, policy: AdmissionPolicy) -> Result<ClosedSolidAdmission> {
    let initial = qualify(model, policy)?;
    if initial.solid().is_some() { return Ok(initial); }
    if let Some(recovered) = crate::prism::recover_legacy_caps(initial.candidate())? {
        let checked = qualify(recovered, policy)?;
        if checked.solid().is_some() { return Ok(checked); }
    }
    Ok(initial)
}

/// Boolean output may have separately owned cavity and exterior shells that
/// touch at isolated vertices. Require the full contact and material proofs.
pub(crate) fn qualify_boolean_operand(model: Model, policy: AdmissionPolicy) -> Result<ClosedSolidAdmission> {
    qualify_impl(model,policy,true)
}

fn qualify_impl(model: Model, policy: AdmissionPolicy, boolean: bool) -> Result<ClosedSolidAdmission> {
    if model.bodies.is_empty() || model.shells.is_empty() || model.shells.iter().any(|s| !s.closed)
    {
        return Err(Error::new(
            "BREP_CLOSED_SOLID_UNPROVED",
            "Material ownership requires nonempty closed body shells",
        ));
    }
    let model = Arc::new(model);
    let geometry = volume_validity::inspect_with_linear(
        &model,
        policy.tolerance_uv,
        policy.geometry,
        policy.max_linear_cells,
    )?;
    let geometry = Arc::new(if boolean {
        volume_validity::complete_boolean_contacts(&model,policy.tolerance_uv,policy.geometry,geometry)?
    } else { geometry });
    let solid = geometry.proven.then(|| QualifiedClosedSolid {
        model: model.clone(),
        geometry: geometry.clone(),
        policy,
    });
    Ok(ClosedSolidAdmission {
        model,
        geometry,
        solid,
    })
}
#[cfg(feature = "codec")]
mod healing;
#[cfg(feature = "codec")]
pub use healing::{
    GeometricHealing, GeometricHealingStatus, heal_and_qualify, heal_and_rebuild_shells,
    sew_gaps_and_rebuild_shells,
};
mod shell_repair;
pub use shell_repair::{ShellRepair, ShellRepairPolicy, rebuild_even_odd_shells};
mod material_seed;
pub use material_seed::{
    QualifiedSurfaceMaterialSeed, SurfaceMaterialLimits, qualify_surface_material_seed,
};
mod boolean_material;
pub use boolean_material::{
    BooleanFace, BooleanFaceDisposition, BooleanFaceSeedLimits, BooleanMaterialOp, BooleanSourceSide,
    QualifiedBooleanFaceSeed, qualify_boolean_face_seed,
};
mod volume;
pub use volume::{VolumeLimits, VolumeReport};
mod material_box;
pub(crate) use material_box::open_boundary_material;
mod separation;
mod material_set;
pub(crate) use material_set::{classify_enclosed_operand, enclosed_boolean_policy, separated_by_cavity, separated_shells};
pub use material_set::{QualifiedMaterialSet, qualify_material_set};
pub use material_box::{
    QualifiedSurfaceMaterialBox, SurfaceMaterialBoxLimits, qualify_surface_material_cover, qualify_surface_material_box,
};
mod boolean_box;
pub use boolean_box::{BooleanFaceBoxLimits, QualifiedBooleanFaceBox, qualify_boolean_face_box};

mod plane_section;
pub use plane_section::{PlaneLineEndpoint,SectionLinePort,SectionLineNetwork,RetainedSectionTrace,SectionTraceVertex,SectionWireEdge,SectionCapWires, PlaneCutBoundary, PlaneCutEdge, PlaneCutPcurve, PlaneCutVertex, PlaneSectionArc, PlaneSectionCycle, PlaneSectionPort};
