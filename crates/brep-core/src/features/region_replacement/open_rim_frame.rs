//! Setback directions at both ends of an open edge on a closed shell.
use super::refused;
use crate::Model;
use nurbs_core::Result;

#[derive(Clone, Copy, Debug)]
pub struct RimSupport {
    pub face: usize,
    pub direction: [f64; 3],
    /// Parametric displacement per millimetre along the end edge.
    pub uv_per_mm: [f64; 2],
}

#[derive(Debug)]
pub struct OpenRimFrame {
    pub supports: [RimSupport; 2],
    pub end_faces: [usize; 2],
}

pub fn open_rim_frame(model: &Model, rim: usize, setback: f64) -> Result<OpenRimFrame> {
    model.validate()?;
    let edge = model
        .edges
        .get(rim)
        .ok_or_else(|| refused("Missing selected edge"))?;
    if edge.vertices[0] == edge.vertices[1]
        || edge.degenerate
        || !setback.is_finite()
        || setback <= 0.
    {
        return Err(refused("Expected an open edge and a positive setback"));
    }
    let mut supports = [None; 2];
    let mut owner = None;
    let mut ends = [Vec::new(), Vec::new()];
    for (face_id, face) in model.faces.iter().enumerate() {
        if face
            .holes
            .iter()
            .any(|&l| model.loops[l].coedges.iter().any(|c| c.edge == rim))
        {
            return Err(refused("Selected edge belongs to an inner loop"));
        }
        let wire = &model.loops[face.outer].coedges;
        let Some(slot) = wire.iter().position(|c| c.edge == rim) else {
            continue;
        };
        if wire.len() < 3
            || wire.iter().filter(|c| c.edge == rim).count() != 1
            || wire[slot].trim().is_some()
        {
            return Err(refused("Expected a single full outer-boundary edge use"));
        }
        let mut side = None::<RimSupport>;
        for adj_slot in [
            (slot + wire.len() - 1) % wire.len(),
            (slot + 1) % wire.len(),
        ] {
            let co = &wire[adj_slot];
            let adjacent = &model.edges[co.edge];
            if adjacent.curve.degree != 1
                || adjacent.curve.control_points.len() != 2
                || co.trim().is_some()
                || co.pcurve.degree != 1
                || co.pcurve.control_points.len() != 2
            {
                return Err(refused(
                    "Expected straight end edges with linear parameter traces",
                ));
            }
            let endpoint = adjacent
                .vertices
                .iter()
                .position(|v| edge.vertices.contains(v))
                .ok_or_else(|| refused("Missing common end vertex"))?;
            let vertex = adjacent.vertices[endpoint];
            let end = usize::from(vertex == edge.vertices[1]);
            let a = model.vertices[vertex].point;
            let b = model.vertices[adjacent.vertices[1 - endpoint]].point;
            let delta: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            let length = delta[0].hypot(delta[1]).hypot(delta[2]);
            if length <= setback || !length.is_finite() {
                return Err(refused("Setback reaches adjacent vertex"));
            }
            let j = endpoint ^ usize::from(co.reversed);
            let uv = &co.pcurve.control_points;
            let candidate = RimSupport {
                face: face_id,
                direction: delta.map(|x| x / length),
                uv_per_mm: std::array::from_fn(|i| (uv[1 - j][i] - uv[j][i]) / length),
            };
            if let Some(first) = side {
                if (0..3).any(|i| (first.direction[i] - candidate.direction[i]).abs() > 1e-10)
                    || (0..2).any(|i| (first.uv_per_mm[i] - candidate.uv_per_mm[i]).abs() > 1e-10)
                {
                    return Err(refused("End setbacks disagree across the selected edge"));
                }
            }
            side.get_or_insert(candidate);
            ends[end].push(co.edge);
        }
        let mut uses = model
            .shells
            .iter()
            .enumerate()
            .flat_map(|(shell_id, shell)| {
                shell
                    .faces
                    .iter()
                    .filter(move |f| f.face == face_id)
                    .map(move |f| (shell_id, shell.closed, f.reversed))
            });
        let (shell, true, reversed) = uses.next().ok_or_else(|| refused("Missing shell use"))?
        else {
            return Err(refused("Expected a closed shell"));
        };
        if uses.next().is_some() || owner.replace(shell).is_some_and(|s| s != shell) {
            return Err(refused("Expected one common shell"));
        }
        let index = usize::from(!(wire[slot].reversed ^ reversed));
        if supports[index]
            .replace(side.ok_or_else(|| refused("Missing end support"))?)
            .is_some()
        {
            return Err(refused("Conflicting rim orientations"));
        }
    }
    let [Some(first), Some(second)] = supports else {
        return Err(refused("Expected two incident supports"));
    };
    let supports = [first, second];
    let mut end_faces = [0; 2];
    for (i, pair) in ends.iter().enumerate() {
        if pair.len() != 2 || pair[0] == pair[1] {
            return Err(refused("Ambiguous rim end"));
        }
        let mut faces = model.faces.iter().enumerate().filter(|(f, face)| {
            !supports.iter().any(|s| s.face == *f)
                && pair
                    .iter()
                    .all(|e| model.loops[face.outer].coedges.iter().any(|c| c.edge == *e))
        });
        end_faces[i] = faces
            .next()
            .ok_or_else(|| refused("Missing common end face"))?
            .0;
        if faces.next().is_some() {
            return Err(refused("Ambiguous end face"));
        }
    }
    if end_faces[0] == end_faces[1] {
        return Err(refused("Expected distinct end faces"));
    }
    Ok(OpenRimFrame {
        supports,
        end_faces,
    })
}

/// A preview strip with whole-length contact proofs against both source faces.
/// Does not certify trimming, curvature magnitude or solid embedding.
pub fn open_rim_g2_strip(
    model: &Model,
    rim: usize,
    setback: f64,
) -> Result<(OpenRimFrame, nurbs_core::surface::Surface)> {
    use nurbs_core::{
        curve::Curve,
        surface::Axis,
        surface_g2_pcurves::{G2PcurveTolerance, PcurveSeam, inspect_owned},
        surface_join::Decision,
    };
    let frame = open_rim_frame(model, rim, setback)?;
    let edge = &model.edges[rim].curve;
    let strip = super::propose_nurbs_edge_transition(
        edge,
        &vec![setback; edge.control_points.len()],
        frame.supports.map(|s| s.direction),
        0.214,
    )?
    .blend;
    let [a, b] = edge.domain();
    for (side, support) in frame.supports.iter().enumerate() {
        let face = &model.faces[support.face];
        let co = model.loops[face.outer]
            .coedges
            .iter()
            .find(|c| c.edge == rim)
            .ok_or_else(|| refused("Missing source edge use"))?;
        let mut trace = if co.reversed {
            co.pcurve.reverse()?
        } else {
            co.pcurve.clone()
        };
        for point in &mut trace.control_points {
            for (v, delta) in point.iter_mut().zip(support.uv_per_mm) {
                *v += setback * delta;
            }
        }
        let u = side as f64;
        let boundary = strip.iso(Axis::U, u)?;
        let linear = Curve::from_polyline(vec![vec![u, a], vec![u, b]])?;
        let proof = inspect_owned(
            PcurveSeam {
                curve: &boundary,
                pcurves: [&linear, &trace],
                surfaces: [&strip, &face.surface],
                reversed: [false; 2],
            },
            G2PcurveTolerance {
                position: 1e-7,
                normal: 1e-5,
                curvature: 1e-4,
            },
            100_000,
            1_000_000,
        )?;
        if !proof.report.positions.proven
            || proof.report.geometric.decision != Decision::WithinTolerance
        {
            return Err(refused(
                "Could not verify G2 contact along the selected edge",
            ));
        }
    }
    Ok((frame, strip))
}
