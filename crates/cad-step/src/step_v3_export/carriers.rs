//! Emit and reuse B-rep carriers in the original traversal order.
use super::*;

pub(super) struct Carriers {
    pub vertex_entities: Vec<usize>,
    pub loop_face: Vec<usize>,
    pub surfaces: Vec<usize>,
    pub curves3: Vec<usize>,
}
pub(super) fn write(w: &mut Writer, model: &Model, ap242_composition: bool, apart: bool) -> Carriers {
    let mut vertex_entities = Vec::new();
    for v in &model.vertices {
        let p = w.point(&v.point);
        vertex_entities.push(w.emit(format!("VERTEX_POINT('',#{p})")));
    }
    // At a shared pole several UV intervals map to one spatial vertex.
    // Give each incident face its own carrier for unambiguous PCURVE selection.
    let mut pole_uses = vec![0usize; model.edges.len()];
    for coedge in model.loops.iter().flat_map(|wire| &wire.coedges) {
        if model.edges[coedge.edge].degenerate {
            pole_uses[coedge.edge] += 1;
        }
    }
    // Loop -> first owning face, matching the historical per-coedge scan in
    // O(loops) instead of O(faces) per coedge.
    let mut loop_face = vec![usize::MAX; model.loops.len()];
    for (fi, face) in model.faces.iter().enumerate() {
        if face.outer < model.loops.len() && loop_face[face.outer] == usize::MAX {
            loop_face[face.outer] = fi;
        }
        for &hole in &face.holes {
            if hole < model.loops.len() && loop_face[hole] == usize::MAX {
                loop_face[hole] = fi;
            }
        }
    }
    // Two PCURVEs of one edge on one surface read as a seam, and a reader then moves the trim
    // by a whole turn. Neighbours on one surface, such as two halves of a cone, get one each.
    let mut edge_faces = vec![Vec::new(); if apart { model.edges.len() } else { 0 }];
    if apart {
        for (wire, &face) in model.loops.iter().zip(&loop_face) {
            wire.coedges.iter().for_each(|coedge| edge_faces[coedge.edge].push(face));
        }
    }
    let mut surface_cache: std::collections::HashMap<u64, Vec<(usize, &Surface)>> =
        std::collections::HashMap::new();
    let mut surfaces = Vec::new();
    for (index, face) in model.faces.iter().enumerate() {
        if ap242_composition
            && std::iter::once(&face.outer)
                .chain(&face.holes)
                .flat_map(|&wire| &model.loops[wire].coedges)
                .any(|coedge| pole_uses[coedge.edge] > 2)
        {
            surfaces.push(emit_surface_v5(w, &face.surface));
            continue;
        }
        let key = surface_fingerprint(&face.surface);
        let beside = |id: usize| {
            apart
                && std::iter::once(&face.outer)
                    .chain(&face.holes)
                    .flat_map(|&wire| &model.loops[wire].coedges)
                    .flat_map(|coedge| &edge_faces[coedge.edge])
                    .any(|&other| other < index && surfaces[other] == id)
        };
        let id = surface_cache
            .get(&key)
            .and_then(|bucket| {
                bucket
                    .iter()
                    .find(|(id, surface)| !beside(*id) && surface_structurally_equal(surface, &face.surface))
                    .map(|&(id, _)| id)
            })
            .unwrap_or_else(|| {
                let id = if ap242_composition {
                    emit_surface_v5(w, &face.surface)
                } else {
                    emit_surface(w, &face.surface)
                };
                surface_cache
                    .entry(key)
                    .or_default()
                    .push((id, &face.surface));
                id
            });
        surfaces.push(id);
    }
    let mut curve_cache: std::collections::HashMap<u64, Vec<(usize, &Curve)>> =
        std::collections::HashMap::new();
    let curves3: Vec<_> = model
        .edges
        .iter()
        .map(|e| {
            if ap242_composition {
                return emit_curve_v5(w, &e.curve);
            }
            let key = curve_fingerprint(&e.curve);
            curve_cache
                .get(&key)
                .and_then(|bucket| {
                    bucket
                        .iter()
                        .find(|(_, curve)| curve_structurally_equal(curve, &e.curve))
                        .map(|&(id, _)| id)
                })
                .unwrap_or_else(|| {
                    let id = emit_curve(w, &e.curve);
                    curve_cache.entry(key).or_default().push((id, &e.curve));
                    id
                })
        })
        .collect();
    Carriers {
        vertex_entities,
        loop_face,
        surfaces,
        curves3,
    }
}
