//! Intersection bounded by the middle strips of two complete extrusion walls.
use crate::{Model, Result, closed_solid as solid};
use num_rational::BigRational as Q;
use nurbs_core::ss_intersection as ss;

fn full_wall(model: &Model, other: &Model) -> Result<Option<usize>> {
    if model.bodies.len() != 1
        || model.shells.len() != 1
        || model.faces.len() != 3
        || model.faces.iter().any(|face| !face.holes.is_empty())
    {
        return Ok(None);
    }
    let [lo, hi] = crate::boolean_support::bounds(other);
    let mut wall = None;
    for (i, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        if s.periodic_u != s.periodic_v {
            if wall.replace(i).is_some() {
                return Ok(None);
            }
            if crate::face_domain::FaceDomain::new(model, i, 1e-8)?.literal_rectangle()
                != Some(crate::boolean_robustness::surface_uv_domains(s))
            {
                return Ok(None);
            }
        } else if !(0..3).any(|k| {
            s.control_points.iter().flatten().all(|p| p[k] < lo[k])
                || s.control_points.iter().flatten().all(|p| p[k] > hi[k])
        }) {
            return Ok(None);
        }
    }
    Ok(wall)
}

fn midpoint(poles: &[[Q; 3]]) -> [Q; 2] {
    let mut row = poles.to_vec();
    while row.len() > 1 {
        row = row
            .windows(2)
            .map(|p| std::array::from_fn(|k| (&p[0][k] + &p[1][k]) / Q::from_integer(2.into())))
            .collect();
    }
    [&row[0][0] / &row[0][2], &row[0][1] / &row[0][2]]
}

pub(super) fn boolean(a: &Model, b: &Model, operation: &str) -> Result<Option<Model>> {
    let (Some(ai), Some(bi)) = (full_wall(a, b)?, full_wall(b, a)?) else {
        return Ok(None);
    };
    if operation == "xor" {
        let (Some(left), Some(right)) = (boolean(a,b,"difference")?, boolean(b,a,"difference")?) else {
            return Ok(None);
        };
        let mut model = crate::boolean_support::concatenate_bodies(&left, &right)?;
        solid::qualify_material_set(model.clone(), solid::enclosed_boolean_policy())?;
        model.inherit_topology_ids(&[a,b]);
        return Ok(Some(model));
    }
    let models = [a, b];
    let ids = [ai, bi];
    let sources = ss::FiberSources::new(&a.faces[ai].surface, &b.faces[bi].surface)?;
    let policy = solid::enclosed_boolean_policy();
    let Some(owner) = ss::qualify_ruled_sections(&sources, 10_000)? else {
        return Ok(None);
    };
    let [left, right] = owner.sections() else {
        return Ok(None);
    };
    let mut patches = Vec::new();
    for side in 0..2 {
        let Some(other) = solid::qualify(models[1 - side].clone(), policy)?.into_solid() else {
            return Ok(None);
        };
        let Some(strips) = owner.between_section_patches(side)? else {
            return Ok(None);
        };
        let Some(wall_use) = models[side].shells[0].faces.iter().find(|f| f.face == ids[side]) else {
            return Ok(None);
        };
        let wall_sheet = |patch: &nurbs_core::surface::Surface, reverse: bool| -> Result<Model> {
            let mut sheet = crate::feature_ops::freeform::sheet(patch, a.tolerance_mm.max(b.tolerance_mm))?;
            sheet.shells[0].faces[0].reversed = wall_use.reversed ^ reverse;
            Ok(sheet)
        };
        let exterior = operation == "union" || (operation == "difference" && side == 0);
        for (first, patch) in left.iter().zip(strips) {
            let Some(second) = right
                .iter()
                .find(|s| s.domains[side] == first.domains[side])
            else {
                return Ok(None);
            };
            let (u, v) = (midpoint(&first.uv[side]), midpoint(&second.uv[side]));
            let witness = std::array::from_fn(|k| (&u[k] + &v[k]) / Q::from_integer(2.into()));
            // Each connected open strip has no other intersections. Both
            // exterior bands reach a cap strictly outside the other hull.
            let inside = other.classify_face_witness(
                models[side],
                ids[side],
                &witness,
                &[[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]],
                Default::default(),
                policy.tolerance_uv,
            )?;
            if inside != Some(true) {
                return Ok(None);
            }
            if !exterior {
                patches.push(wall_sheet(&patch, operation == "difference")?);
            }
        }
        if exterior {
            let Some(strips) = owner.outside_section_patches(side)? else {
                return Ok(None);
            };
            for patch in strips.into_iter().flatten() {
                patches.push(wall_sheet(&patch, false)?);
            }
            for cap in (0..models[side].faces.len()).filter(|&i| i != ids[side]) {
                patches.push(
                    crate::direct_edit::extract_patch(models[side], &[cap].into_iter().collect())?
                        .0,
                );
            }
        }
    }
    let repair = solid::ShellRepairPolicy {
        establish_forest: policy,
        establish_orientation: policy,
        readmit: policy,
    };
    let mut result = if operation == "difference" {
        crate::ss_face_membership::assemble_exact_patch_components(&patches, 4096, repair)?
    } else {
        crate::ss_face_membership::assemble_exact_patch_solid(&patches, 4096, repair)?.model().clone()
    };
    result.inherit_topology_ids(&[a, b]);
    Ok(Some(result))
}
