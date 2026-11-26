//! Recover the original Cartesian cap chart from a legacy unit-chart extrusion.
use super::*;

pub(crate) fn recover(model: &Model) -> Result<Option<Model>> {
    if recognize(model)?.is_none() {
        return Ok(None);
    }
    let mut recovered = model.clone();
    let mut changed = false;
    for (face_id, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        let Some(z) = planar_cap_z(s) else { continue };
        let p = &s.control_points;
        let bounds = [[p[0][0][0], p[0][0][1]], [p[1][1][0], p[1][1][1]]];
        if s != &cap_surface(bounds, z) || (0..2).any(|k| bounds[0][k] >= bounds[1][k]) {
            continue;
        }
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for (i, c) in model.loops[wire].coedges.iter().enumerate() {
                if c.reversed || c.trim().is_some() {
                    return Ok(None);
                }
                let mut xy = model.edges[c.edge].curve.clone();
                for p in &mut xy.control_points {
                    if p.pop() != Some(z) {
                        return Ok(None);
                    }
                }
                if c.pcurve != cap_pcurve(&xy, bounds) {
                    return Ok(None);
                }
                recovered.loops[wire].coedges[i].pcurve = xy;
            }
        }
        let cap = &mut recovered.faces[face_id].surface;
        let [[x0, y0], [x1, y1]] = bounds;
        cap.knots_u = vec![x0, x0, x1, x1];
        cap.knots_v = vec![y0, y0, y1, y1];
        changed |= cap != s;
    }
    Ok(changed.then_some(recovered))
}
