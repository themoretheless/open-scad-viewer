//! Intersect a finite extrusion by restricting an enclosing ruled intersection
//! to its original end plane. The cap's complete trim must sew to the cut.
use crate::{Model, Result, Surface, closed_solid as solid};
use num_rational::BigRational as Q;

fn patch_sheet(model: &Model, face: usize) -> Result<Model> {
    Ok(crate::direct_edit::extract_patch(model, &[face].into_iter().collect())?.0)
}

// Positive row weights give a common transverse profile at both ends.
// Replacing the rejected row with the plane trace retains exactly the
// half-strip, even when its width varies along the profile.
fn clip_strip(s: &Surface, axis: usize, level: f64, above: bool) -> Option<Surface> {
    for ruling in 0..2 {
        let sizes = [s.control_points.len(), s.control_points[0].len()];
        let knots = [&s.knots_u, &s.knots_v][ruling];
        if sizes[ruling] != 2
            || [s.degree_u, s.degree_v][ruling] != 1
            || knots[0] != knots[1]
            || knots[2] != knots[3]
        {
            continue;
        }
        for retained in 0..2 {
            let mut cut = s.clone();
            let indices = |i, j| if ruling == 0 { [j, i] } else { [i, j] };
            let ok = (0..sizes[1 - ruling]).all(|i| {
                let [u, v] = indices(i, retained);
                let [x, y] = indices(i, 1 - retained);
                let (p, q) = (&s.control_points[u][v], &s.control_points[x][y]);
                if s.weights[u][v] != s.weights[x][y]
                    || s.weights[u][v] <= 0.
                    || (0..3).any(|k| k != axis && p[k] != q[k])
                    || if above {
                        p[axis] < level || q[axis] > level
                    } else {
                        p[axis] > level || q[axis] < level
                    }
                {
                    return false;
                }
                cut.control_points[x][y][axis] = level;
                true
            });
            if ok {
                return Some(cut);
            }
        }
    }
    None
}

struct EnclosingCut {
    enclosed: Model,
    cap: usize,
    axis: usize,
    level: f64,
    above: bool,
}

fn prepare(source: &Model, other: &Model) -> Result<Option<EnclosingCut>> {
    if source.faces.len() != 3
        || source.bodies.len() != 1
        || source.shells.len() != 1
        || source.faces.iter().any(|f| !f.holes.is_empty())
    {
        return Ok(None);
    }
    let Some(wall) = source
        .faces
        .iter()
        .position(|f| f.surface.periodic_u ^ f.surface.periodic_v)
    else {
        return Ok(None);
    };
    let s = &source.faces[wall].surface;
    if crate::face_domain::FaceDomain::new(source, wall, 1e-8)?.literal_rectangle()
        != Some(crate::boolean_robustness::surface_uv_domains(s))
    {
        return Ok(None);
    }
    let ruling = usize::from(s.periodic_u);
    let sizes = [s.control_points.len(), s.control_points[0].len()];
    if sizes[ruling] != 2 || [s.degree_u, s.degree_v][ruling] != 1 {
        return Ok(None);
    }
    let pair = |i| {
        if ruling == 1 {
            [[i, 0], [i, 1]]
        } else {
            [[0, i], [1, i]]
        }
    };
    let [[u, v], [x, y]] = pair(0);
    let Some(axis) = (0..3).find(|&k| s.control_points[u][v][k] != s.control_points[x][y][k])
    else {
        return Ok(None);
    };
    let levels = [s.control_points[u][v][axis], s.control_points[x][y][axis]];
    if !(0..sizes[1 - ruling]).all(|i| {
        let [[u, v], [x, y]] = pair(i);
        let (a, b) = (&s.control_points[u][v], &s.control_points[x][y]);
        s.weights[u][v] == s.weights[x][y]
            && a[axis] == levels[0]
            && b[axis] == levels[1]
            && (0..3).all(|k| k == axis || a[k] == b[k])
    }) {
        return Ok(None);
    }
    let [lo, hi] = crate::boolean_support::bounds(other);
    let hits = levels.map(|z| lo[axis] <= z && z <= hi[axis]);
    if hits[0] == hits[1] {
        return Ok(None);
    }
    let end = usize::from(hits[1]);
    let (level, far) = (levels[end], levels[1 - end]);
    let caps = levels.map(|z| {
        source
            .faces
            .iter()
            .enumerate()
            .find(|(i, f)| {
                *i != wall
                    && f.surface
                        .control_points
                        .iter()
                        .flatten()
                        .all(|p| p[axis] == z)
            })
            .map(|(i, _)| i)
    });
    let (Some(cap), Some(_)) = (caps[end], caps[1 - end]) else {
        return Ok(None);
    };
    let policy = solid::enclosed_boolean_policy();
    if solid::qualify(source.clone(), policy)?
        .into_solid()
        .is_none()
    {
        return Ok(None);
    }
    // Dilation about the far cap recovers the same extrusion on the retained
    // side. Verify that the transformed end coordinate is exactly stored.
    let above = far > level;
    let mut scale = 2.;
    let offset = loop {
        let translation = (1. - scale) * far;
        let extended_level = scale * level + translation;
        if !extended_level.is_finite() || !translation.is_finite() {
            return Ok(None);
        }
        if (above && extended_level < lo[axis]) || (!above && extended_level > hi[axis]) {
            let qscale = Q::from_float(scale).unwrap();
            let qfar = Q::from_float(far).unwrap();
            let qtranslation = Q::from_float(translation).unwrap();
            if &qscale * &qfar + &qtranslation != qfar
                || qscale * Q::from_float(level).unwrap() + qtranslation
                    != Q::from_float(extended_level).unwrap()
                || scale * far + translation != far {
                return Ok(None);
            }
            break translation;
        }
        scale *= 2.;
    };
    let mut transform = [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    transform[axis][axis] = scale;
    transform[axis][3] = offset;
    let extended = crate::transform::affine(source, transform)?;
    let Some(enclosed) = super::ruled_intersection::boolean(&extended, other, "intersection")?
    else {
        return Ok(None);
    };
    Ok(Some(EnclosingCut {
        enclosed,
        cap,
        axis,
        level,
        above,
    }))
}

/// Retain exact algebraic trim vertices when they cannot be represented
/// by binary64 control points on all incident edges simultaneously.
pub fn intersect_with_algebraic_cap(
    a: &Model,
    b: &Model,
    tolerance: f64,
    max_cells: usize,
) -> Result<Option<solid::PlaneCutBoundary>> {
    for (source, other) in [(a, b), (b, a)] {
        let Some(cut) = prepare(source, other)? else {
            continue;
        };
        let Some(body) =
            solid::qualify(cut.enclosed, solid::enclosed_boolean_policy())?.into_solid()
        else {
            continue;
        };
        if let Some(boundary) = body.ruled_plane_cut_boundary(
            &source.faces[cut.cap].surface,
            cut.above,
            tolerance,
            max_cells,
        )? {
            return Ok(Some(boundary));
        }
    }
    Ok(None)
}

pub(super) fn intersect(source: &Model, other: &Model) -> Result<Option<Model>> {
    let Some(EnclosingCut {
        enclosed,
        cap,
        axis,
        level,
        above,
    }) = prepare(source, other)?
    else {
        return Ok(None);
    };
    let policy = solid::enclosed_boolean_policy();
    let mut patches = Vec::new();
    for usage in &enclosed.shells[0].faces {
        let f = usage.face;
        let s = &enclosed.faces[f].surface;
        let mut points = s.control_points.iter().flatten();
        if points.clone().all(|p| {
            if above {
                p[axis] <= level
            } else {
                p[axis] >= level
            }
        }) {
            continue;
        }
        if points.all(|p| {
            if above {
                p[axis] >= level
            } else {
                p[axis] <= level
            }
        }) {
            patches.push(patch_sheet(&enclosed, f)?);
        } else {
            if crate::face_domain::FaceDomain::new(&enclosed, f, policy.tolerance_uv)?
                .literal_rectangle()
                != Some(crate::boolean_robustness::surface_uv_domains(s))
            {
                return Ok(None);
            }
            let Some(cut) = clip_strip(s, axis, level, above) else {
                return Ok(None);
            };
            let mut sheet = crate::feature_ops::freeform::sheet(&cut, enclosed.tolerance_mm)?;
            sheet.shells[0].faces[0].reversed = usage.reversed;
            patches.push(sheet);
        }
    }
    patches.push(patch_sheet(source, cap)?);
    let repair = solid::ShellRepairPolicy {
        establish_forest: policy,
        establish_orientation: policy,
        readmit: policy,
    };
    let body = crate::ss_face_membership::assemble_exact_patch_solid(&patches, 4096, repair)?;
    let mut result = body.model().clone();
    result.inherit_topology_ids(&[source, other]);
    Ok(Some(result))
}
