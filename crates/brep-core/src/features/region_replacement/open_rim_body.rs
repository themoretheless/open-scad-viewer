//! Rebuild the four incident loops of the reference bracket around the open strip.
use super::{open_rim_g2_strip_with_setbacks, refused};
use crate::{Coedge, Edge, Face, FaceUse, Loop, Model, Vertex};
use nurbs_core::Result;
use nurbs_core::{
    curve::Curve,
    surface::{Axis, Surface},
};

fn line(a: &[f64], b: &[f64]) -> Result<Curve> {
    Curve::from_polyline(vec![a.to_vec(), b.to_vec()])
}

fn planar_trace(surface: &Surface, curve: &Curve) -> Result<Curve> {
    // The end-plane charts in the fixture have orthogonal affine coordinate axes.
    if (surface.degree_u, surface.degree_v) != (1, 1)
        || surface.control_points.len() != 2
        || surface.control_points[0].len() != 2
        || surface
            .weights
            .iter()
            .flatten()
            .any(|w| *w != surface.weights[0][0])
    {
        return Err(refused("Expected an affine end-plane chart"));
    }
    let p = &surface.control_points;
    let u: [f64; 3] = std::array::from_fn(|k| p[1][0][k] - p[0][0][k]);
    let v: [f64; 3] = std::array::from_fn(|k| p[0][1][k] - p[0][0][k]);
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
    let scale = dot(u, u).sqrt() * dot(v, v).sqrt();
    if !scale.is_finite()
        || scale == 0.
        || dot(u, v).abs() > 1e-12 * scale
        || (0..3).any(|k| (p[1][1][k] - p[0][0][k] - u[k] - v[k]).abs() > 1e-9)
    {
        return Err(refused("Expected orthogonal affine end-plane axes"));
    }
    let mut trace = curve.clone();
    for point in &mut trace.control_points {
        let uv =
            [(&p[1][0], &surface.knots_u), (&p[0][1], &surface.knots_v)].map(|(end, knots)| {
                let delta: [f64; 3] = std::array::from_fn(|k| end[k] - p[0][0][k]);
                // A unit axis in the authored chart is just a translation or reflection.
                // The dot-product projection can round an exactly representable trim
                // control and prevent exact agreement with the shared spatial edge.
                let span = knots[2] - knots[1];
                if let Some(axis) = (0..3)
                    .find(|&i| delta[i].abs() == span && (0..3).all(|k| k == i || delta[k] == 0.))
                {
                    return if delta[axis] > 0. {
                        point[axis] + (knots[1] - p[0][0][axis])
                    } else {
                        (knots[1] + p[0][0][axis]) - point[axis]
                    };
                }
                let norm: f64 = delta.iter().map(|d| d * d).sum();
                let t: f64 = (0..3).map(|k| (point[k] - p[0][0][k]) * delta[k]).sum();
                knots[1] + (knots[2] - knots[1]) * t / norm
            });
        *point = uv.to_vec();
    }
    Ok(trace)
}

/// Sew a qualified open-rim strip on linear end edges with orthogonal planar ends.
pub fn sew_open_rim_g2(source: &Model, rim: usize, setbacks: [f64; 2]) -> Result<(Model, Surface)> {
    let (frame, strip) = open_rim_g2_strip_with_setbacks(source, rim, setbacks)?;
    let [wall, cap] = frame.supports.map(|s| s.face);
    let mut m = source.clone();
    let old = source.edges[rim].vertices;
    let wall_curve = strip.iso(Axis::U, 0.)?;
    let cap_curve = strip.iso(Axis::U, 1.)?;
    let mut cap_vertices = [0; 2];
    for i in 0..2 {
        let point = |c: &Curve| -> Result<[f64; 3]> {
            c.evaluate(c.domain()[i])?
                .point
                .try_into()
                .map_err(|_| refused("Expected a spatial rail"))
        };
        m.0.vertices[old[i]].point = point(&wall_curve)?;
        cap_vertices[i] = m.0.vertices.len();
        m.0.vertices.push(Vertex {
            point: point(&cap_curve)?,
        });
    }
    m.0.edges[rim].curve = wall_curve;
    let cap_rim = m.0.edges.len();
    m.0.edges.push(Edge {
        vertices: cap_vertices,
        curve: cap_curve,
        degenerate: false,
    });
    let cap_wire = source.faces[cap].outer;
    for (ei, original) in source.edges.iter().enumerate() {
        if ei == rim {
            continue;
        }
        let Some(end) = original.vertices.iter().position(|v| old.contains(v)) else {
            continue;
        };
        if original.curve.control_points.len() != 2
            || original.curve.weights[0] != original.curve.weights[1]
        {
            return Err(refused("Expected an affine incident edge"));
        }
        let side = old
            .iter()
            .position(|v| *v == original.vertices[end])
            .ok_or_else(|| refused("Missing incident setback vertex"))?;
        let is_cap = source.loops[cap_wire].coedges.iter().any(|c| c.edge == ei);
        let e = &mut m.0.edges[ei];
        if is_cap {
            e.vertices[end] = cap_vertices[side];
        }
        let new_point = m.0.vertices[e.vertices[end]].point;
        let a = source.vertices[original.vertices[end]].point;
        let b = source.vertices[original.vertices[1 - end]].point;
        let axis = (0..3)
            .max_by(|&i, &j| (a[i] - b[i]).abs().total_cmp(&(a[j] - b[j]).abs()))
            .ok_or_else(|| refused("Missing incident edge axis"))?;
        let fraction = (new_point[axis] - a[axis]) / (b[axis] - a[axis]);
        if !(fraction > 0. && fraction < 1.) {
            return Err(refused("Setback falls outside the incident edge"));
        }
        for k in 0..3 {
            if (new_point[k] - (a[k] + fraction * (b[k] - a[k]))).abs() >= 1e-8 {
                return Err(refused("Setback leaves the incident edge"));
            }
        }
        e.curve.control_points[end] = new_point.to_vec();
        for wire in &mut m.0.loops {
            for co in wire.coedges.iter_mut().filter(|c| c.edge == ei) {
                let pc = &mut co.pcurve.control_points;
                if pc.len() != 2 || co.pcurve.weights[0] != co.pcurve.weights[1] {
                    return Err(refused("Expected an affine incident trim"));
                }
                let j = end ^ usize::from(co.reversed);
                for k in 0..2 {
                    pc[j][k] += fraction * (pc[1 - j][k] - pc[j][k]);
                }
            }
        }
    }
    for face in [wall, cap] {
        let wire = m.0.faces[face].outer;
        let co = m.0.loops[wire]
            .coedges
            .iter_mut()
            .find(|c| c.edge == rim)
            .ok_or_else(|| refused("Missing rim coedge"))?;
        if face == cap {
            co.edge = cap_rim;
        }
        if setbacks[0] != setbacks[1] && co.pcurve.control_points.len() != 2 {
            return Err(refused("Taper requires a linear rim trace"));
        }
        for (i, p) in co.pcurve.control_points.iter_mut().enumerate() {
            let distance = if setbacks[0] == setbacks[1] {
                setbacks[0]
            } else {
                setbacks[i ^ usize::from(co.reversed)]
            };
            for (v, d) in p
                .iter_mut()
                .zip(frame.supports[usize::from(face == cap)].uv_per_mm)
            {
                *v += distance * d;
            }
        }
    }
    let [start, end] = source.edges[rim].curve.domain();
    let mut ends = [0; 2];
    for side in 0..2 {
        let curve = strip.iso(Axis::V, [start, end][side])?;
        ends[side] = m.0.edges.len();
        m.0.edges.push(Edge {
            vertices: [old[side], cap_vertices[side]],
            curve: curve.clone(),
            degenerate: false,
        });
        let mut inserted = false;
        for (fi, face) in m.0.faces.iter().enumerate() {
            if fi != frame.end_faces[side] {
                continue;
            }
            let loop_ = &mut m.0.loops[face.outer].coedges;
            for j in 0..loop_.len() {
                let prev = &loop_[j];
                let next = &loop_[(j + 1) % loop_.len()];
                let from = m.0.edges[prev.edge].vertices[usize::from(!prev.reversed)];
                let to = m.0.edges[next.edge].vertices[usize::from(next.reversed)];
                if ![
                    [old[side], cap_vertices[side]],
                    [cap_vertices[side], old[side]],
                ]
                .contains(&[from, to])
                {
                    continue;
                }
                let reversed = from == cap_vertices[side];
                let pc = planar_trace(&face.surface, &curve)?;
                loop_.insert(
                    j + 1,
                    Coedge::new(
                        ends[side],
                        reversed,
                        if reversed { pc.reverse()? } else { pc },
                    ),
                );
                inserted = true;
                break;
            }
        }
        if !inserted {
            return Err(refused("Missing end-loop transition"));
        }
    }
    let uv = [[0., start], [1., start], [1., end], [0., end]];
    let sides = [
        (ends[0], false),
        (cap_rim, false),
        (ends[1], true),
        (rim, true),
    ];
    let outer = m.0.loops.len();
    m.0.loops.push(Loop {
        coedges: sides
            .into_iter()
            .enumerate()
            .map(|(i, (e, r))| Ok(Coedge::new(e, r, line(&uv[i], &uv[(i + 1) % 4])?)))
            .collect::<Result<_>>()?,
    });
    let face = m.0.faces.len();
    m.0.faces.push(Face {
        surface: strip.clone(),
        outer,
        holes: vec![],
    });
    m.0.shells[frame.shell].faces.push(FaceUse {
        face,
        reversed: true,
    });
    m.inherit_topology_ids(&[source]);
    m.validate()?;
    let closure = crate::watertight::inspect_with_exact(&m, 100_000, 1_000_000)?;
    let trims = crate::face_domain::audit_trim_regions(&m, 1e-8, 10_000, 100_000, 100_000)?;
    let field = super::inspect_runout_panels(
        std::slice::from_ref(&strip),
        1e-7,
        1e-8,
        super::ContactQualificationLimits::default(),
    )?;
    if closure.closure.status != crate::watertight::Closure::WithinTolerance
        || !trims.all_valid
        || !field.complete
        || !field.within_tolerance
    {
        return Err(refused(
            "Unqualified closure, trim region or transition field",
        ));
    }
    Ok((m, strip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_end_chart_preserves_spatial_controls_under_axis_permutation() {
        let plane = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 30., 30.],
            knots_v: vec![5., 5., 51., 51.],
            weights: vec![vec![1.; 2]; 2],
            control_points: vec![
                vec![vec![6., 0., 0.], vec![52., 0., 0.]],
                vec![vec![6., 30., 0.], vec![52., 30., 0.]],
            ],
            periodic_u: false,
            periodic_v: false,
        };
        let curve = line(&[6., 0.39471659530431524, 0.], &[7., 1., 0.]).unwrap();
        let trace = planar_trace(&plane, &curve).unwrap();
        for (uv, xyz) in trace.control_points.iter().zip(curve.control_points) {
            assert_eq!([uv[1] + 1., uv[0]], [xyz[0], xyz[1]]);
        }
    }
}
