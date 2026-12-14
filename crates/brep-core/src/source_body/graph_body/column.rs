use super::*;
use nurbs_core::{
    curve::Curve,
    surface::{Axis, Surface},
};
fn boundaries(s: &Surface) -> Result<[crate::circular_blend::CircularBlendBoundary; 4]> {
    let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
    let v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
    let p = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
    let edge = |i: usize| -> Result<_> {
        let a = p[i];
        let b = p[(i + 1) % 4];
        let (axis, fixed, lo, hi) = if a[0] == b[0] {
            (Axis::U, a[0], a[1], b[1])
        } else {
            (Axis::V, a[1], a[0], b[0])
        };
        let curve = s.iso(axis, fixed)?;
        Ok(crate::circular_blend::CircularBlendBoundary {
            curve: if lo > hi { curve.reverse()? } else { curve },
            pcurve: Curve::from_polyline(vec![a.to_vec(), b.to_vec()])?,
            collapsed_pole: None,
        })
    };
    Ok([edge(0)?, edge(1)?, edge(2)?, edge(3)?])
}
pub(crate) fn column_at_floor(top: Surface, floor: f64, tolerance: f64) -> Result<Model> {
    column_at_coordinate(top, 2, floor, false, tolerance)
}

pub(crate) fn column_at_coordinate(
    top: Surface,
    axis: usize,
    floor: f64,
    reversed: bool,
    tolerance: f64,
) -> Result<Model> {
    let mut bottom = top.clone();
    for p in bottom.control_points.iter_mut().flatten() {
        p[axis] = floor;
    }
    let bottom = nurbs_core::surface_edit::reverse(&bottom, Axis::V)?;
    let mut surfaces = vec![top.clone(), bottom];
    for edge in boundaries(&top)? {
        let high = edge.curve;
        let controls = high
            .control_points
            .iter()
            .map(|p| {
                let mut low = p.clone();
                low[axis] = floor;
                let mut middle = p.clone();
                middle[axis] = (middle[axis] + floor) * 0.5;
                vec![low, middle, p.clone()]
            })
            .collect();
        surfaces.push(Surface {
            degree_u: high.degree,
            degree_v: 2,
            knots_u: high.knots.clone(),
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points: controls,
            weights: high.weights.iter().map(|&w| vec![w; 3]).collect(),
            periodic_u: false,
            periodic_v: false,
        });
    }
    let sheets = surfaces
        .into_iter()
        .map(|s| {
            let wire = boundaries(&s)?;
            Ok((
                crate::circular_blend::open_face(s, wire, tolerance)?,
                reversed,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut model = crate::circular_blend::assemble_support_sheets(sheets)?;
    model.0.shells[0].closed = true;
    model.0.bodies.push(crate::Body {
        outer_shell: 0,
        inner_shells: vec![],
    });
    model.rebuild_topology_ids();
    model.validate()?;
    Ok(model)
}
