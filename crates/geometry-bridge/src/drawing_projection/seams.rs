//! Edges between faces that continue each other smoothly: quarters of a cylinder, a fillet and its plane.
//! They divide the surface but not the shape, so a drawing shows them only where they outline the body.
use super::thread_marks::{Point, cross, dot, toward};
use brep_core::Model;

/// Interior places of an edge. The first and last keep away from poles, where a normal may vanish.
const SAMPLES: [f64; 5] = [0.07, 0.29, 0.5, 0.73, 0.91];
/// Sine of the angle between normals that still counts as smooth, and of the one that counts as edge-on.
const SMOOTH: f64 = 1e-4;

/// Which edges of the model to leave out of a view. An edge that cannot be judged stays in the drawing.
pub(super) fn inner(model: &Model, view: &str) -> Vec<bool> {
    let mut uses = vec![vec![]; model.edges.len()];
    for (index, face) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for (at, coedge) in model.loops[wire].coedges.iter().enumerate() {
                uses[coedge.edge].push((index, wire, at));
            }
        }
    }
    let mut flipped = vec![false; model.faces.len()];
    for face in model.shells.iter().flat_map(|shell| &shell.faces) {
        flipped[face.face] = face.reversed;
    }
    let toward = toward(view);
    let hidden = |edge: usize| -> Option<bool> {
        let [a, b] = uses[edge][..] else { return Some(false) };
        if model.edges[edge].degenerate {
            return Some(false);
        }
        let mut outline = true;
        for part in SAMPLES {
            let [n, m] = [a, b].map(|own| normal(model, own, part, flipped[own.0]));
            let (n, m) = (n?, m?);
            let turn = cross(n, m);
            if dot(n, m) <= 0. || dot(turn, turn).sqrt() > SMOOTH {
                return Some(false);
            }
            outline &= dot(n, toward).abs() <= SMOOTH;
        }
        Some(!outline)
    };
    (0..model.edges.len()).map(|edge| hidden(edge).unwrap_or(false)).collect()
}

/// Outward normal of a face at a part of its edge, if the face really passes through the edge there.
fn normal(model: &Model, (face, wire, at): (usize, usize, usize), part: f64, flipped: bool) -> Option<Point> {
    let coedge = &model.loops[wire].coedges[at];
    let curve = &model.edges[coedge.edge].curve;
    let (own, flat) = match coedge.trim() {
        Some(trim) => (trim.curve_parameter, trim.pcurve_parameter),
        None => {
            let [a, b] = curve.domain();
            (if coedge.reversed { [b, a] } else { [a, b] }, coedge.pcurve.domain())
        }
    };
    // `part` runs along the edge, not along this use of it, so that both faces are asked at one place.
    let part = if own[0] > own[1] { 1. - part } else { part };
    let mix = |[a, b]: [f64; 2]| a + (b - a) * part;
    let uv = coedge.pcurve.evaluate(mix(flat)).ok()?.point;
    let at = model.faces[face].surface.evaluate(uv[0], uv[1]).ok()?;
    let expected = curve.evaluate(mix(own)).ok()?.point;
    let gap = (0..3).map(|k| (at.point[k] - expected[k]).powi(2)).sum::<f64>().sqrt();
    if gap > model.tolerance_mm.max(1e-6) * 10. {
        return None;
    }
    let n = at.unit_normal()?;
    Some(if flipped { n.map(|x| -x) } else { n })
}
