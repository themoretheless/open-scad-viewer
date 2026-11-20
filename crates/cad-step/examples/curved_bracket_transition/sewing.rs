//! Rebuild the four incident loops of the reference bracket around the open strip.
use brep_core::{Coedge, Edge, Face, FaceUse, Loop, Model, Vertex};
use nurbs_core::{
    curve::Curve,
    surface::{Axis, Surface},
};

fn line(a: &[f64], b: &[f64]) -> Curve {
    Curve::from_polyline(vec![a.to_vec(), b.to_vec()]).unwrap()
}

fn planar_trace(surface: &Surface, curve: &Curve) -> Curve {
    // The end-plane charts in the fixture have orthogonal affine coordinate axes.
    assert_eq!((surface.degree_u, surface.degree_v), (1, 1));
    let p = &surface.control_points;
    let mut trace = curve.clone();
    for point in &mut trace.control_points {
        let uv =
            [(&p[1][0], &surface.knots_u), (&p[0][1], &surface.knots_v)].map(|(end, knots)| {
                let delta: [f64; 3] = std::array::from_fn(|k| end[k] - p[0][0][k]);
                let norm: f64 = delta.iter().map(|d| d * d).sum();
                let t: f64 = (0..3).map(|k| (point[k] - p[0][0][k]) * delta[k]).sum();
                knots[1] + (knots[2] - knots[1]) * t / norm
            });
        *point = uv.to_vec();
    }
    trace
}

pub fn sew(
    source: &Model,
    rim: usize,
    strip: &Surface,
    frame: &brep_core::region_replacement::OpenRimFrame,
) -> Model {
    let [wall, cap] = frame.supports.map(|s| s.face);
    let mut m = source.clone();
    let old = source.edges[rim].vertices;
    let wall_curve = strip.iso(Axis::U, 0.).unwrap();
    let cap_curve = strip.iso(Axis::U, 1.).unwrap();
    let mut cap_vertices = [0; 2];
    for i in 0..2 {
        let point = |c: &Curve| c.evaluate(c.domain()[i]).unwrap().point.try_into().unwrap();
        m.0.vertices[old[i]].point = point(&wall_curve);
        cap_vertices[i] = m.0.vertices.len();
        m.0.vertices.push(Vertex {
            point: point(&cap_curve),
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
        assert_eq!(original.curve.control_points.len(), 2);
        let side = old
            .iter()
            .position(|v| *v == original.vertices[end])
            .unwrap();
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
            .unwrap();
        let fraction = (new_point[axis] - a[axis]) / (b[axis] - a[axis]);
        assert!(fraction > 0. && fraction < 1.);
        for k in 0..3 {
            assert!((new_point[k] - (a[k] + fraction * (b[k] - a[k]))).abs() < 1e-8);
        }
        e.curve.control_points[end] = new_point.to_vec();
        for wire in &mut m.0.loops {
            for co in wire.coedges.iter_mut().filter(|c| c.edge == ei) {
                let pc = &mut co.pcurve.control_points;
                assert_eq!(pc.len(), 2);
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
            .unwrap();
        if face == cap {
            co.edge = cap_rim;
        }
        for p in &mut co.pcurve.control_points {
            for (v, d) in p
                .iter_mut()
                .zip(frame.supports[usize::from(face == cap)].uv_per_mm)
            {
                *v += d;
            }
        }
    }
    let mut ends = [0; 2];
    for side in 0..2 {
        let curve = strip.iso(Axis::V, side as f64).unwrap();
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
                let pc = planar_trace(&face.surface, &curve);
                loop_.insert(
                    j + 1,
                    Coedge::new(
                        ends[side],
                        reversed,
                        if reversed { pc.reverse().unwrap() } else { pc },
                    ),
                );
                assert!(!inserted);
                inserted = true;
                break;
            }
        }
        assert!(inserted);
    }
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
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
            .map(|(i, (e, r))| Coedge::new(e, r, line(&uv[i], &uv[(i + 1) % 4])))
            .collect(),
    });
    let face = m.0.faces.len();
    m.0.faces.push(Face {
        surface: strip.clone(),
        outer,
        holes: vec![],
    });
    m.0.shells[0].faces.push(FaceUse {
        face,
        reversed: true,
    });
    m.inherit_topology_ids(&[source]);
    m.validate().unwrap();
    m
}
