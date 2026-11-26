//! Joint admission for bodies whose interiors are disjoint and whose
//! independently embedded boundaries may touch.
use super::*;
use crate::boolean::operations::intersect_planar_pcurves;
use crate::stepped_prism::{Layer, recognize};

pub struct QualifiedMaterialSet {
    model: Model,
    components: Vec<QualifiedClosedSolid>,
}

impl QualifiedMaterialSet {
    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn components(&self) -> &[QualifiedClosedSolid] {
        &self.components
    }
}

fn unproved(message: &str) -> Error {
    Error::new("BREP_MATERIAL_SET_UNPROVED", message)
}

// An arc's poles propose a plane. A regular solid in a closed half-space
// has its open interior strictly in that half-space, allowing rim contacts.
fn separated_by_rim_plane(a: &Model, b: &Model) -> bool {
    use cad_predicates::Sign::{Positive, Negative, Zero};
    let models = [a,b];
    let poles = models.map(|m| m.faces.iter().flat_map(|f| f.surface.control_points.iter().flatten()).collect::<Vec<_>>());
    if poles.iter().any(|p| p.len() > 4096) { return false; }
    models.iter().flat_map(|m| &m.edges).filter(|e| e.curve.control_points.len() == 3).take(64).any(|e| {
        let c = &e.curve.control_points;
        let mut sides = [None; 2];
        for (i, points) in poles.iter().enumerate() {
            for p in points {
                match crate::shared_boundary::orient(&[&c[0], &c[1], &c[2], p], None) {
                    Some(Zero) => (),
                    Some(sign) if sides[i].is_none_or(|s| s == sign) => sides[i] = Some(sign),
                    _ => return false,
                }
            }
        }
        matches!(sides, [Some(Positive), Some(Negative)] | [Some(Negative), Some(Positive)])
    })
}

/// Certify the volume interiors of a regularized set of individually
/// embedded bodies. Contact does not identify the bodies' topology.
/// Overlapping hulls can be separated by native profiles or by proving
/// that one complete control hull enclosure lies outside the other material.
/// When neither enclosure suffices, a joint boundary and nesting proof
/// can establish separation of the actual trimmed shells.
pub fn qualify_material_set(model: Model, policy: AdmissionPolicy) -> Result<QualifiedMaterialSet> {
    model.validate()?;
    if !(1..=8).contains(&model.bodies.len()) || model.shells.iter().any(|shell| !shell.closed) {
        return Err(unproved("Expected one to eight bodies with closed shells"));
    }
    let mut owned = vec![false; model.shells.len()];
    for body in &model.bodies {
        for id in std::iter::once(body.outer_shell).chain(body.inner_shells.iter().copied()) {
            if std::mem::replace(&mut owned[id], true) {
                return Err(unproved("A shell has more than one owner"));
            }
        }
    }
    if owned.contains(&false) {
        return Err(unproved("A shell has no owning body"));
    }
    let mut components = Vec::with_capacity(model.bodies.len());
    let mut bounds = Vec::with_capacity(model.bodies.len());
    for body in &model.bodies {
        let shell = crate::solid_audit::isolated_body(&model, body)?;
        let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for point in shell
            .faces
            .iter()
            .flat_map(|face| face.surface.control_points.iter().flatten())
        {
            for (range, &coordinate) in hull.iter_mut().zip(point) {
                range[0] = range[0].min(coordinate);
                range[1] = range[1].max(coordinate);
            }
        }
        bounds.push(hull);
        components.push(
            qualify(shell, policy)?
                .into_solid()
                .ok_or_else(|| unproved("A component boundary is not embedded"))?,
        );
    }
    let mut profiles: Vec<Option<Vec<Layer>>> = vec![None; components.len()];
    let mut remaining = 256_usize;
    for a in 0..components.len() {
        for b in a + 1..components.len() {
            if bounds[a]
                .iter()
                .zip(bounds[b])
                .any(|(left, right)| left[1] <= right[0] || right[1] <= left[0])
            {
                continue;
            }
            if separated_by_rim_plane(components[a].model(), components[b].model()) {
                continue;
            }
            for i in [a, b] {
                if profiles[i].is_none() {
                    profiles[i] = recognize(components[i].model()).ok().flatten();
                }
            }
            let [Some(left), Some(right)] = [profiles[a].as_ref(), profiles[b].as_ref()] else {
                if enclosure_is_void(&components[a], bounds[b])
                    || enclosure_is_void(&components[b], bounds[a])
                    || separated_shells(&components[a], &components[b], policy)?
                {
                    continue;
                }
                return Err(unproved(
                    "Overlapping component hulls have no proven material separation",
                ));
            };
            for first in left {
                for second in right {
                    if first.high <= second.low
                        || second.high <= first.low
                        || first.profile.is_empty()
                        || second.profile.is_empty()
                    {
                        continue;
                    }
                    remaining = remaining
                        .checked_sub(1)
                        .ok_or_else(|| unproved("Material set profile pair allowance exhausted"))?;
                    let overlap =
                        intersect_planar_pcurves([&first.profile, &second.profile], 4096)?;
                    if !overlap.is_empty() {
                        return Err(unproved("Component material interiors overlap"));
                    }
                }
            }
        }
    }
    Ok(QualifiedMaterialSet { model, components })
}

pub(crate) fn separated_shells(
    left: &QualifiedClosedSolid,
    right: &QualifiedClosedSolid,
    policy: AdmissionPolicy,
) -> Result<bool> {
    let models = [left.model(), right.model()];
    if crate::boolean_support::control_hulls_separated(models) {
        return Ok(true);
    }
    let pair = crate::boolean_support::concatenate_bodies(left.model(), right.model())?;
    Ok(qualify(pair, policy)?.solid().is_some())
}

fn enclosure_is_void(solid: &QualifiedClosedSolid, bounds: [[f64; 2]; 3]) -> bool {
    enclosure_material(solid, bounds) == Some(false)
}

fn enclosure_material(solid: &QualifiedClosedSolid, bounds: [[f64; 2]; 3]) -> Option<bool> {
    // The box contains the full bounded component. Boundary exclusion
    // makes its parity constant, including when it lies inside a cavity.
    super::separation::qualify(
        solid,
        bounds,
        &[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0.317, 0.173]],
        Default::default(),
        100_000,
    )
    .ok()
    .map(|proof| proof.inside)
}

/// A strict void certificate permits disjoint Boolean algebra without
/// imprinting or creating new boundary faces.
pub(crate) fn separated_by_cavity(container: &Model, insert: &Model) -> bool {
    container
        .bodies
        .iter()
        .any(|body| !body.inner_shells.is_empty())
        && classify_enclosed_operand(container, insert) == Some(false)
}

pub(crate) fn classify_enclosed_operand(container: &Model, insert: &Model) -> Option<bool> {
    if container.faces.len() > 64 || insert.faces.is_empty() {
        return None;
    }
    let [min, max] = crate::boolean_support::bounds(insert);
    let [outer_min, outer_max] = crate::boolean_support::bounds(container);
    if (0..3).any(|axis| min[axis] <= outer_min[axis] || max[axis] >= outer_max[axis]) {
        return None;
    }
    qualify(container.clone(), enclosed_boolean_policy())
        .ok()
        .and_then(ClosedSolidAdmission::into_solid)
        .and_then(|solid| {
            enclosure_material(&solid, std::array::from_fn(|axis| [min[axis], max[axis]]))
        })
}

pub(crate) fn enclosed_boolean_policy() -> AdmissionPolicy {
    AdmissionPolicy {
        tolerance_uv: 1e-8,
        max_linear_cells: 100_000,
        geometry: volume_validity::Limits {
            boundary: crate::boundary_embedding::Limits {
                exact_work: 1_000_000,
                trim_pairs: 1_000,
                trim_cells: 10_000,
                trim_domain_cells: 100_000,
                spans: 100,
                contacts: crate::face_contacts::Limits {
                    pairs: 2_100,
                    cells: 50_000,
                    domain_cells: 200_000,
                    cells_per_pair: 128,
                    domain_cells_per_pair: 2_000,
                },
            },
            nesting_pairs: 100,
            nesting_cells: 20_000,
            nesting_domain_cells: 100_000,
            orientation_cells: 20_000,
            orientation_domain_cells: 100_000,
            orientation_spans: 100,
        },
    }
}
