//! The inside of a convex body of planes with rounded edges and corners, where the
//! wall is as thick as the rounds or thicker: a body of planes with sharp edges.
use super::super::*;
use super::transitions::flat_normal;
use crate::aag::{Aag, DihedralClass};
use crate::operations::{Plane, model_from_planes};

const WORK: usize = 4_000_000;

/// What lies deeper than `wall` below all faces but the open ones, beyond which it is
/// continued. None for a body of another kind.
pub(super) fn inside(source: &Model, open: &[usize], wall: f64) -> Result<Option<Model>> {
    let near = source.tolerance_mm * 8.;
    if source.shells.len() != 1 || source.shells[0].faces.len() > 256 {
        return Ok(None);
    }
    let mut planes = Vec::new();
    let mut round = Vec::new();
    for use_ in &source.shells[0].faces {
        let Some((normal, offset)) = flat_normal(&source.faces[use_.face]) else {
            round.push(use_.face);
            continue;
        };
        let side = if use_.reversed { -1. } else { 1. };
        let plane = Plane {
            normal: normal.map(|x| side * x),
            offset: side * offset,
        };
        planes.push((use_.face, plane));
    }
    let on = |p: &[f64], plane: &Plane| {
        (0..3).map(|k| p[k] * plane.normal[k]).sum::<f64>() - plane.offset
    };
    // Every plane has the whole body on its inner side.
    let nets = || {
        source
            .faces
            .iter()
            .flat_map(|f| f.surface.control_points.iter().flatten())
    };
    if round.is_empty()
        || round.iter().any(|f| open.contains(f))
        || planes.len() > 64
        || nets().any(|p| planes.iter().any(|(_, plane)| on(p, plane) > near))
    {
        return Ok(None);
    }
    // Round faces bulge and go over into all their neighbours: the body is convex.
    let budget = nurbs_core::foundation::guards::Budget::with_iterations(WORK)?;
    let Ok(joints) = Aag::build(source, &budget) else {
        return Ok(None);
    };
    let is_round = |f: usize| round.contains(&f);
    let smooth = |class: &DihedralClass| *class == DihedralClass::Smooth;
    if joints.edges.iter().any(|edge| {
        let faces: Vec<usize> = edge.uses.iter().map(|u| u.face).collect();
        let bends = faces.iter().any(|f| is_round(*f)) && !smooth(&edge.class);
        // The rim of a round may end at a face under an angle, where the body stays convex.
        bends && edge.class != DihedralClass::Convex
            || smooth(&edge.class) && faces.iter().any(|f| open.contains(f))
    }) {
        return Ok(None);
    }
    for &f in &round {
        let net = &source.faces[f].surface.control_points;
        let sites: Vec<(usize, [f64; 3])> = (net.iter().flatten())
            .filter_map(|p| p.first_chunk::<3>().map(|p| (f, *p)))
            .collect();
        let values = crate::surface_values::surface_values(source, &sites, [0., 0., 1.])?;
        let hollow = -1e-6 / wall;
        if (values.iter()).any(|v| v.curvatures.is_some_and(|k| k[0].min(k[1]) < hollow)) {
            return Ok(None);
        }
    }
    let inner = |beyond: f64| {
        let moved: Vec<Plane> = (planes.iter())
            .map(|(f, plane)| Plane {
                offset: plane.offset + if open.contains(f) { beyond } else { -wall },
                ..*plane
            })
            .collect();
        model_from_planes(&moved, source.tolerance_mm)
    };
    // The planes hold all that is deep enough. They hold nothing else when their corners
    // are deep enough below the round faces as well, since what is deep enough is convex.
    let Ok(deep) = inner(0.) else {
        return Ok(None);
    };
    for corner in &deep.vertices {
        let p = corner.point;
        let sites: Vec<(usize, [f64; 3])> = round.iter().map(|&f| (f, p)).collect();
        let values = crate::surface_values::surface_values(source, &sites, [0., 0., 1.])?;
        // A corner beyond a round is nearest to that one and sees its outer side.
        let nearest = values.iter().min_by(|a, b| a.off.total_cmp(&b.off));
        let below = nearest.is_some_and(|v| {
            v.off >= wall - near && (v.normal).is_none_or(|n| dot3(n, sub3(v.point, p)) > 0.)
        });
        if !below {
            return Ok(None);
        }
    }
    if open.is_empty() {
        return Ok(Some(deep));
    }
    Ok(inner(2. * wall).ok())
}
