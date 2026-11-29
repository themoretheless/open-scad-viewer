#[cfg(feature = "native")]
use crate::orbit_projection::OrbitProjection;
use nurbs_geometry::curve::Curve;
use polygon_core::Mesh;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Edge {
    pub index: usize,
    pub id: String,
    pub a: usize,
    pub b: usize,
    pub points: Vec<[f64; 3]>,
}

pub fn edges(id: &str, mesh: &Mesh, brep: Option<&Value>) -> Result<Vec<Edge>, String> {
    if let Some(model) = brep {
        let edges = model["edges"].as_array().ok_or("Missing B-rep edges")?;
        return edges
            .iter()
            .enumerate()
            .map(|(index, edge)| {
                let [a, b]: [usize; 2] =
                    serde_json::from_value(edge["vertices"].clone()).map_err(|e| e.to_string())?;
                let curve: Curve =
                    value_codec::from_str(&edge["curve"].to_string()).map_err(|e| e.to_string())?;
                let points = if curve.degree == 1 {
                    serde_json::from_value(edge["curve"]["controlPoints"].clone())
                        .map_err(|e| e.to_string())?
                } else {
                    curve
                        .sample_uniform(24, true)
                        .map_err(|e| e.message)?
                        .into_iter()
                        .map(|p| p.try_into().map_err(|_| "Expected a 3D B-rep edge"))
                        .collect::<Result<_, _>>()?
                };
                let id = model["topologyIds"]["edges"][index]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{id}:edge:{index}"));
                Ok(Edge {
                    index,
                    id,
                    a,
                    b,
                    points,
                })
            })
            .collect();
    }
    let points = mesh.positions.as_chunks::<3>().0;
    let topology = mesh_topology::planar::topology(mesh.view()).map_err(|e| e.message)?;
    Ok(topology
        .edges
        .into_iter()
        .enumerate()
        .map(|(index, e)| Edge {
            index,
            id: format!("{id}:mesh-edge:{index}"),
            a: e.a,
            b: e.b,
            points: vec![points[e.a], points[e.b]],
        })
        .collect())
}

/// Follow degree-two vertices from the selected edges, stopping at junctions.
pub fn connected_chain(edges: &[[usize; 2]], seeds: &[usize]) -> Vec<usize> {
    use std::collections::HashMap;
    let mut incident = HashMap::<usize, Vec<usize>>::new();
    for (i, vertices) in edges.iter().enumerate() {
        for &v in vertices {
            incident.entry(v).or_default().push(i);
        }
    }
    let mut visited = vec![false; edges.len()];
    let mut pending: Vec<_> = seeds.iter().copied().filter(|&i| i < edges.len()).collect();
    while let Some(i) = pending.pop() {
        if std::mem::replace(&mut visited[i], true) {
            continue;
        }
        for v in edges[i] {
            if let [a, b] = incident[&v].as_slice() {
                pending.push(if *a == i { *b } else { *a });
            }
        }
    }
    visited
        .into_iter()
        .enumerate()
        .filter_map(|(i, selected)| selected.then_some(i))
        .collect()
}

#[cfg(feature = "native")]
pub fn nearest(edges: &[Edge], camera: [f64; 3], p: [f64; 2], radius: f64) -> Option<usize> {
    let projection = OrbitProjection::new(camera[0], camera[1]);
    edges
        .iter()
        .flat_map(|edge| {
            edge.points.windows(2).filter_map(move |pair| {
                let a = projection.point(pair[0]);
                let b = projection.point(pair[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx * dx + dy * dy;
                let t = if len > 1e-16 {
                    (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len).clamp(0., 1.)
                } else if a[2] >= b[2] {
                    0.
                } else {
                    1.
                };
                let distance = (a[0] + dx * t - p[0]).hypot(a[1] + dy * t - p[1]);
                (distance <= radius).then_some((distance, a[2] + (b[2] - a[2]) * t, edge.index))
            })
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)))
        .map(|hit| hit.2)
}
