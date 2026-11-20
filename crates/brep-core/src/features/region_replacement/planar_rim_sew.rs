//! Assemble the horizontal outer-rim candidate on a copy of its source body.
use super::{prepare_planar_rim_trim, refused};
use crate::{Coedge, Edge, Face, FaceUse, Loop, Model, Vertex};
use nurbs_core::{
    Result,
    curve::Curve,
    surface::{Axis, Surface},
};

fn push<T>(items: &mut Vec<T>, value: T) -> usize {
    let id = items.len();
    items.push(value);
    id
}
fn side(edge: usize, reversed: bool, a: [f64; 2], b: [f64; 2]) -> Result<Coedge> {
    Ok(Coedge::new(
        edge,
        reversed,
        Curve::from_polyline(vec![a.to_vec(), b.to_vec()])?,
    ))
}
fn station(model: &mut Model, strip: &Surface, source_vertex: Option<usize>) -> Result<usize> {
    let u = strip.knots_u[0];
    let curve = strip.iso(Axis::U, u)?;
    let point = |p: &Vec<f64>| -> Result<[f64; 3]> {
        p.as_slice()
            .try_into()
            .map_err(|_| refused("Expected a spatial rim point"))
    };
    let base = point(&curve.control_points[0])?;
    let lower = if let Some(id) = source_vertex {
        if model.vertices[id].point != base {
            return Err(refused(
                "Rim strip does not start on the retained wall vertex",
            ));
        }
        id
    } else {
        push(&mut model.vertices, Vertex { point: base })
    };
    let upper = push(
        &mut model.vertices,
        Vertex {
            point: point(curve.control_points.last().unwrap())?,
        },
    );
    Ok(push(
        &mut model.edges,
        Edge {
            vertices: [lower, upper],
            curve,
            degenerate: false,
        },
    ))
}

pub fn sew_planar_rim_candidate(
    source: &Model,
    edges: &[usize],
    radius: f64,
    tolerance: f64,
    cells: usize,
) -> Result<Model> {
    let trim = prepare_planar_rim_trim(source, edges, radius, tolerance, cells)?;
    let mut model = source.clone();
    let shells: Vec<_> = model
        .shells
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.closed
                && s.faces
                    .iter()
                    .any(|f| f.face == trim.cap_face && !f.reversed)
        })
        .map(|(i, _)| i)
        .collect();
    let &[shell] = shells.as_slice() else {
        return Err(refused("Expected one closed shell with a forward cap"));
    };
    let mut stations = Vec::new();
    for wall in &trim.walls {
        let v = source.edges[wall.source_edge].vertices[0];
        let old = source.vertices[v].point;
        let mut retained = old;
        retained[2] -= radius;
        model.vertices[v].point = retained;
        let mut vertical = 0;
        for edge in &mut model.edges {
            if edge.curve.degree != 1 || !edge.vertices.contains(&v) {
                continue;
            }
            let i = usize::from(edge.vertices[1] == v);
            if edge.curve.control_points.len() != 2
                || edge.curve.control_points[i] != old
                || edge.curve.control_points[1 - i][..2] != old[..2]
                || edge.curve.control_points[1 - i][2] >= retained[2]
            {
                return Err(refused("Unexpected edge at a rim vertex"));
            }
            edge.curve.control_points[i] = retained.to_vec();
            vertical += 1;
        }
        if vertical != 1 {
            return Err(refused(
                "Expected one retained vertical edge at the rim vertex",
            ));
        }
        for (j, strip) in wall.strips.iter().enumerate() {
            stations.push(station(&mut model, strip, (j == 0).then_some(v))?);
        }
    }
    let mut cursor = 0;
    let mut outer = Vec::new();
    for wall in trim.walls {
        let wire = model.faces[wall.source_face].outer;
        let slot = model.loops[wire]
            .coedges
            .iter()
            .position(|c| c.edge == wall.source_edge && c.reversed)
            .ok_or_else(|| refused("Missing retained wall use"))?;
        model.faces[wall.source_face].surface = wall.retained_wall;
        let mut lower_uses = Vec::new();
        for (j, (surface, uv)) in wall.strips.into_iter().zip(wall.cap_pcurves).enumerate() {
            let left = stations[cursor];
            cursor += 1;
            let right = stations[cursor % stations.len()];
            let [a, b] = [surface.knots_u[0], *surface.knots_u.last().unwrap()];
            let bounds = |index: usize| {
                [
                    model.edges[left].vertices[index],
                    model.edges[right].vertices[index],
                ]
            };
            let upper_edge = Edge {
                curve: surface.iso(Axis::V, 1.)?,
                vertices: bounds(1),
                degenerate: false,
            };
            let lower_edge = Edge {
                curve: surface.iso(Axis::V, 0.)?,
                vertices: bounds(0),
                degenerate: false,
            };
            let lower = if j == 0 {
                model.edges[wall.source_edge] = lower_edge;
                wall.source_edge
            } else {
                push(&mut model.edges, lower_edge)
            };
            let upper = push(&mut model.edges, upper_edge);
            lower_uses.push(side(lower, true, [b, 1.], [a, 1.])?);
            outer.push(Coedge::new(upper, false, uv));
            let coedges = vec![
                side(lower, false, [a, 0.], [b, 0.])?,
                side(right, false, [b, 0.], [b, 1.])?,
                side(upper, true, [b, 1.], [a, 1.])?,
                side(left, true, [a, 1.], [a, 0.])?,
            ];
            let outer = push(&mut model.loops, Loop { coedges });
            let face = push(
                &mut model.faces,
                Face {
                    surface,
                    outer,
                    holes: vec![],
                },
            );
            model.shells[shell].faces.push(FaceUse {
                face,
                reversed: false,
            });
        }
        model.loops[wire]
            .coedges
            .splice(slot..=slot, lower_uses.into_iter().rev());
    }
    let wire = model.faces[trim.cap_face].outer;
    model.loops[wire].coedges = outer;
    model.rebuild_topology_ids();
    model.inherit_topology_ids(&[source]);
    model.validate()?;
    Ok(model)
}
