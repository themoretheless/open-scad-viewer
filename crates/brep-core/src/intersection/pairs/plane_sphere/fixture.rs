use super::*;

/// Builds the canonical planar patch operand: a one-face open model with an
/// exact bilinear affine surface over the unit square, unit-square boundary
/// trims and four corner vertices (the cuboid face construction, freestanding).
pub(crate) fn plane_patch(origin: [f64; 3], u: [f64; 3], v: [f64; 3]) -> Model {
    use crate::{Coedge, Edge, Face, FaceUse, Loop, Shell, TopologyIds, Vertex};
    let add = |a: [f64; 3], b: [f64; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let corners = [
        origin,
        add(origin, u),
        add(add(origin, u), v),
        add(origin, v),
    ];
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let mut edges = Vec::new();
    let mut coedges = Vec::new();
    for i in 0..4 {
        let j = (i + 1) % 4;
        edges.push(Edge {
            degenerate: false,
            vertices: [i, j],
            curve: super::super::test_utils::line(corners[i].to_vec(), corners[j].to_vec()),
        });
        coedges.push(Coedge::new(
            i,
            false,
            super::super::test_utils::line(uv[i].to_vec(), uv[j].to_vec()),
        ));
    }
    let mut model = Model(
        brep_topology::Model {
            vertices: corners.map(|point| Vertex { point }).to_vec(),
            edges,
            loops: vec![Loop { coedges }],
            faces: vec![Face {
                surface: nurbs_core::surface::Surface {
                    degree_u: 1,
                    degree_v: 1,
                    knots_u: vec![0., 0., 1., 1.],
                    knots_v: vec![0., 0., 1., 1.],
                    control_points: vec![
                        vec![corners[0].to_vec(), corners[3].to_vec()],
                        vec![corners[1].to_vec(), corners[2].to_vec()],
                    ],
                    weights: vec![vec![1., 1.], vec![1., 1.]],
                    periodic_u: false,
                    periodic_v: false,
                },
                outer: 0,
                holes: vec![],
            }],
            shells: vec![Shell {
                faces: vec![FaceUse {
                    face: 0,
                    reversed: false,
                }],
                closed: false,
            }],
            // A freestanding open patch: bodies require closed shells.
            bodies: vec![],
            tolerance_mm: 1e-7,
        },
        TopologyIds::default(),
    );
    model.rebuild_topology_ids();
    model.validate().unwrap();
    model
}
