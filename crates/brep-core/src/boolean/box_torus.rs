//! A canonical torus clipped by box planes through complete meridian and
//! equator seams. The cut graph is a subgraph of the source torus itself.
//! In particular a meridian plane has *two* disks, and the equator bounds
//! an annulus. Never replace these cycles by a sampled or faceted section.
use super::box_sphere_boolean::box_face::{BoxFace, CanonicalBox, recognize_box};
use super::imprint_assembly::{Assembler, ChartVertices, EKey, VKey, face_reversed, unsupported};
use crate::Model;
use crate::intersections::{CanonicalTorus, recognize_torus};
use crate::uv_regions::{Piece, normalized, pcurve_point};
use nurbs_core::Result;

#[cfg(test)]
mod tests;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn xyz(p: &[f64]) -> [f64; 3] {
    [p[0], p[1], p[2]]
}

struct Cut {
    inside: Vec<bool>,
    /// Per planar face, indices of the original 3D torus arcs.
    arcs: Vec<Vec<usize>>,
    /// A box edge split is identified by its torus vertex, not by proximity
    /// between two independently traced endpoints.
    splits: Vec<(usize, usize, f64)>,
    band: f64,
}

impl Cut {
    /// Box-edge fractions of the torus vertices where two box planes meet.
    fn box_edge_splits(
        b: &CanonicalBox<'_>,
        t: &Model,
        at: &[Vec<usize>],
        band: f64,
    ) -> Option<Vec<(usize, usize, f64)>> {
        let mut splits = Vec::new();
        for (v, faces) in at.iter().enumerate() {
            if faces.is_empty() {
                continue;
            }
            if faces.len() != 2 {
                return None;
            }
            if faces[0] == faces[1] {
                continue;
            }
            let mut edges = b
                .edge_faces
                .iter()
                .enumerate()
                .filter(|(_, pair)| pair.contains(&faces[0]) && pair.contains(&faces[1]));
            let edge = edges.next()?.0;
            if edges.next().is_some() {
                return None;
            }
            let curve = &b.model.edges[edge].curve;
            if curve.degree != 1
                || curve.control_points.len() != 2
                || curve.weights[0] != curve.weights[1]
            {
                return None;
            }
            let a = xyz(&curve.control_points[0]);
            let dir = sub(xyz(&curve.control_points[1]), a);
            let rel = sub(t.vertices[v].point, a);
            let fraction = dot(rel, dir) / dot(dir, dir);
            if !(1e-7..1. - 1e-7).contains(&fraction)
                || norm(sub(rel, dir.map(|x| x * fraction))) > band
            {
                return None;
            }
            let [u0, u1] = curve.domain();
            splits.push((v, edge, u0 + (u1 - u0) * fraction));
        }
        Some(splits)
    }
    fn discover(b: &CanonicalBox<'_>, t: &Model, ring: &CanonicalTorus) -> Option<Self> {
        let scale = b
            .faces
            .iter()
            .map(|f| norm(f.origin) + f.u_len + f.v_len)
            .fold(norm(ring.center) + ring.major + ring.minor, f64::max);
        let band = 256. * f64::EPSILON * scale;
        let tol = b.model.tolerance_mm.max(t.tolerance_mm);
        if !band.is_finite()
            || band > tol / 32.
            || b.error > band
            || ring.error > band
            || ring.minor.min(ring.major - ring.minor) < 128. * tol
        {
            return None;
        }
        let mut inside = vec![true; t.faces.len()];
        let mut active = Vec::new();
        for (plane_id, f) in b.faces.iter().enumerate() {
            let distance = |p| dot(f.outward, sub(p, f.origin));
            let mut inactive = true;
            let mut divides = false;
            for (patch, face) in t.faces.iter().enumerate() {
                // Positive rational Bernstein bases are strictly positive on
                // the open patch. A straddling control net does not qualify.
                let mut min = f64::INFINITY;
                let mut max = f64::NEG_INFINITY;
                for p in face.surface.control_points.iter().flatten() {
                    let d = distance(xyz(p));
                    min = min.min(d);
                    max = max.max(d);
                }
                inactive &= max < -8. * tol;
                if max <= band && min < -8. * tol {
                    continue;
                }
                if min >= -band && max > 8. * tol {
                    inside[patch] = false;
                    divides = true;
                } else {
                    return None;
                }
            }
            if inactive {
                continue;
            }
            if !divides || distance(ring.center).abs() > band {
                return None;
            }
            // Exclude near contact with a tilted face even at very different
            // box and tube scales.
            if ![ring.axis, ring.frame[0], ring.frame[1]]
                .into_iter()
                .any(|n| {
                    norm(sub(f.outward, n)).min(norm(sub(f.outward, n.map(|x| -x))))
                        <= 1024. * f64::EPSILON
                })
            {
                return None;
            }
            active.push(plane_id);
        }
        if active.is_empty()
            || active.len() > 3
            || !inside.contains(&true)
            || !inside.contains(&false)
        {
            return None;
        }
        let mut uses = vec![[0usize; 2]; t.edges.len()];
        for (i, f) in t.faces.iter().enumerate() {
            if !f.holes.is_empty() {
                return None;
            }
            for c in &t.loops[f.outer].coedges {
                uses[c.edge][usize::from(inside[i])] += 1;
            }
        }
        let mut arcs = vec![Vec::new(); b.faces.len()];
        let mut at = vec![Vec::new(); t.vertices.len()];
        for (id, (edge, count)) in t.edges.iter().zip(uses).enumerate() {
            if count[0] + count[1] != 2 {
                return None;
            }
            if count != [1, 1] {
                continue;
            }
            let mut found = None;
            for &i in &active {
                let f = &b.faces[i];
                if edge
                    .curve
                    .control_points
                    .iter()
                    .all(|p| dot(f.outward, sub(xyz(p), f.origin)).abs() <= band)
                {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(i);
                }
            }
            let i = found?;
            if edge.degenerate || edge.curve.degree != 2 || edge.curve.control_points.len() != 3 {
                return None;
            }
            arcs[i].push(id);
            for v in edge.vertices {
                at[v].push(i);
            }
        }
        if active.iter().any(|&i| arcs[i].is_empty()) {
            return None;
        }
        let splits = Self::box_edge_splits(b, t, &at, band)?;
        Some(Self {
            inside,
            arcs,
            splits,
            band,
        })
    }

    fn planar_arcs(
        &self,
        face: &BoxFace,
        id: usize,
        t: &Model,
        torus_index: usize,
        chart: &mut ChartVertices,
        pieces: &mut Vec<Piece<EKey>>,
    ) -> Result<()> {
        for &e in &self.arcs[id] {
            let edge = &t.edges[e];
            let mut pc = normalized(edge.curve.clone());
            for p in &mut pc.control_points {
                let actual = xyz(p);
                let uv = face.uv_of(actual).map(|v| v.clamp(0., 1.));
                if norm(sub(actual, face.point_at(uv))) > 4. * self.band {
                    return Err(unsupported("Torus seam is outside the finite box face"));
                }
                *p = uv.to_vec();
            }
            let mut ends = [0; 2];
            for (end, cp) in [0, pc.control_points.len() - 1].into_iter().enumerate() {
                let key = VKey::Orig(torus_index, edge.vertices[end]);
                let uv = [pc.control_points[cp][0], pc.control_points[cp][1]];
                ends[end] = chart.index(key, uv);
                pc.control_points[cp] = chart.uvs[ends[end]].to_vec();
            }
            pieces.push(Piece {
                v: ends,
                key: EKey::Orig(torus_index, e),
                pcurve: pc,
                reversed: false,
            });
        }
        Ok(())
    }

    fn assemble(
        &self,
        mut asm: Assembler<'_>,
        box_index: usize,
        b: &CanonicalBox<'_>,
        ring: &CanonicalTorus,
    ) -> Result<Model> {
        let torus_index = 1 - box_index;
        let t = asm.src[torus_index];
        for &(v, edge, parameter) in &self.splits {
            let id = asm.special(t.vertices[v].point);
            asm.specials[id].orig = Some((torus_index, v));
            asm.attach_edge(id, box_index, edge, parameter);
        }
        for (i, &inside) in self.inside.iter().enumerate() {
            if inside == asm.want_inside[torus_index] {
                asm.emit_whole(torus_index, i, face_reversed(t, i))?;
            }
        }
        for (i, f) in b.faces.iter().enumerate() {
            let reversed = face_reversed(b.model, i);
            let want = asm.want_inside[box_index];
            if self.arcs[i].is_empty() {
                if !want {
                    asm.emit_whole(box_index, i, reversed)?;
                }
                continue;
            }
            let mut chart = ChartVertices::default();
            let mut pieces = Vec::new();
            for (a, z, pc, key, rev) in asm.boundary_pieces(box_index, i)? {
                let start = chart.index(asm.chart_key(a), pcurve_point(&pc, 0.)?);
                let end = chart.index(asm.chart_key(z), pcurve_point(&pc, 1.)?);
                pieces.push(Piece {
                    v: [start, end],
                    key,
                    pcurve: pc,
                    reversed: rev,
                });
            }
            self.planar_arcs(f, i, t, torus_index, &mut chart, &mut pieces)?;
            let keep = |p| {
                let v = sub(p, ring.center);
                let z = dot(v, ring.axis);
                let r = norm(sub(v, ring.axis.map(|x| x * z)));
                let gap = (r - ring.major).hypot(z) - ring.minor;
                if !gap.is_finite() || gap.abs() <= 16. * self.band {
                    return Err(unsupported(
                        "Torus seam region has no separated material witness",
                    ));
                }
                Ok((gap < 0.) == want)
            };
            asm.emit_chart(box_index, i, reversed, pieces, chart.len(), &keep)?;
        }
        let result = asm.finish(t.tolerance_mm.max(b.model.tolerance_mm))?;
        result.validate_continuous(100_000)?;
        Ok(result)
    }
}

pub(super) fn boolean(a: &Model, b: &Model, op: &str) -> Result<Option<Model>> {
    let (i, cuboid, torus) = match (a.faces.len(), b.faces.len()) {
        (6, 16) => (0, a, b),
        (16, 6) => (1, b, a),
        _ => return Ok(None),
    };
    let Some(bx) = recognize_box(cuboid)? else {
        return Ok(None);
    };
    let Some(ring) = recognize_torus(torus)? else {
        return Ok(None);
    };
    let Some(cut) = Cut::discover(&bx, torus, &ring) else {
        return Ok(None);
    };
    if op == "xor" {
        let first = cut.assemble(Assembler::new(a, b, "difference")?, i, &bx, &ring)?;
        let second = cut.assemble(Assembler::new(b, a, "difference")?, 1 - i, &bx, &ring)?;
        return crate::boolean_support::concatenate_bodies(&first, &second).map(Some);
    }
    cut.assemble(Assembler::new(a, b, op)?, i, &bx, &ring)
        .map(Some)
}
