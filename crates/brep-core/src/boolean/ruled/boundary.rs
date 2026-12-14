//! The 12 curves and 24 pcurves of the reference hexahedron. Store every
//! multispan edge on its increasing native clock. In particular reversing the
//! poles alone is wrong on an asymmetric knot vector. Only the face-local
//! use and its UV line run in the opposite direction.
use crate::{
    Body, Coedge, Edge, Face, FaceUse, Loop, Model, Shell, TopologyIds, Vertex, line,
    rounded_patch_network::boundary, shell_thickness::side,
};
use nurbs_core::{curve::Curve, surface::Surface};

// Index by the positive perimeter order in the cap chart.
const ENDS: [[usize; 2]; 4] = [[0, 1], [1, 2], [3, 2], [0, 3]];

fn rim(surface: &Surface, k: usize) -> Curve {
    let (mut curve, _) = boundary(surface, k);
    if k >= 2 {
        curve.control_points.reverse();
        curve.weights.reverse();
    }
    curve
}

fn add_face(m: &mut Model, surface: Surface, uses: [(usize, bool); 4], reversed: bool) {
    let [u0, u1] = [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ];
    let [v0, v1] = [
        surface.knots_v[surface.degree_v],
        surface.knots_v[surface.control_points[0].len()],
    ];
    let ends = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    let coedges = uses
        .into_iter()
        .enumerate()
        .map(|(k, (edge, reverse))| {
            Coedge::new(
                edge,
                reverse,
                line(ends[k].to_vec(), ends[(k + 1) % 4].to_vec()),
            )
        })
        .collect();
    let idx = m.faces.len();
    m.loops.push(Loop { coedges });
    m.faces.push(Face {
        surface,
        outer: idx,
        holes: vec![],
    });
    m.shells[0].faces.push(FaceUse {
        face: idx,
        reversed,
    });
}

/// Both caps were admitted on one positive, continuous and clamped basis.
/// The side has identical weights at both ends of every ruling. Therefore
/// its t parameter is the same affine clock as in the volume proof.
pub(super) fn cell(a: &Surface, b: &Surface, orientation: i8, tolerance_mm: f64) -> Model {
    let mut m = Model(
        brep_topology::Model {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![Shell {
                faces: vec![],
                closed: true,
            }],
            bodies: vec![Body {
                outer_shell: 0,
                inner_shells: vec![],
            }],
            tolerance_mm,
        },
        TopologyIds::default(),
    );
    let reverse = orientation < 0;
    for (i, s) in [a, b].into_iter().enumerate() {
        let nu = s.control_points.len() - 1;
        let nv = s.control_points[0].len() - 1;
        for [x, y] in [[0, 0], [nu, 0], [nu, nv], [0, nv]] {
            let p = &s.control_points[x][y];
            m.vertices.push(Vertex {
                point: [p[0], p[1], p[2]],
            });
        }
        for (k, ends) in ENDS.iter().enumerate() {
            m.edges.push(Edge {
                vertices: ends.map(|v| v + 4 * i),
                curve: rim(s, k),
                degenerate: false,
            });
        }
        add_face(
            &mut m,
            s.clone(),
            std::array::from_fn(|k| (4 * i + k, k >= 2)),
            reverse ^ (i == 0),
        );
    }
    for k in 0..4 {
        let curve = line(
            m.vertices[k].point.to_vec(),
            m.vertices[k + 4].point.to_vec(),
        );
        m.edges.push(Edge {
            vertices: [k, k + 4],
            curve,
            degenerate: false,
        });
    }
    for (k, &[start, end]) in ENDS.iter().enumerate() {
        let surface = side(&m.edges[k].curve, &m.edges[4 + k].curve);
        let uses = [
            (k, false),
            (8 + end, false),
            (4 + k, true),
            (8 + start, true),
        ];
        add_face(&mut m, surface, uses, reverse ^ (k >= 2));
    }
    m
}
