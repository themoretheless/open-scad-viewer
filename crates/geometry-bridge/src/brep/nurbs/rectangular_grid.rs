//! Build a tensor grid only when opposite sides have compatible sample
//! locations. A split side with three edges of lengths 1,2,1 and n samples
//! each has 3n intervals, but its first edge ends at 1/4, not 1/3. Rounding
//! UV to an integer slot would silently discard shared boundary vertices.
use super::*;

type Point = (f64, usize);
struct Axis {
    knots: Vec<f64>,
    sides: [Vec<usize>; 2],
}

fn axis(
    model: &brep_core::Model,
    face: &brep_core::Face,
    registry: &EdgeSamplingRegistry,
    d: usize,
    bounds: [[f64; 2]; 2],
    segments: usize,
) -> Result<Option<Axis>> {
    let [lo, hi] = bounds[d];
    let mut sides: [Vec<Point>; 2] = Default::default();
    let mut poles = [None; 2];
    for c in &model.loops[face.outer].coedges {
        let p = &c.pcurve.control_points;
        let constant = p[0][1 - d];
        if constant != p[1][1 - d] {
            continue;
        }
        let side = usize::from(constant == bounds[1 - d][1]);
        if bounds[1 - d][side] != constant {
            return Ok(None);
        }
        let eval = model.coedge_uv_sampler(c)?;
        let (a, b) = (eval(0.)?[d], eval(1.)?[d]);
        let (first, last) = (a.min(b), a.max(b));
        if first < lo || last > hi || last <= first {
            return Ok(None);
        }
        let edge = &model.edges[c.edge];
        if edge.degenerate {
            if first != lo || last != hi || poles[side].replace(edge.vertices[0]).is_some() {
                return Ok(None);
            }
            continue;
        }
        let n = registry.divisions(c);
        for i in 0..=n {
            let t = if i == n {
                last
            } else {
                let (j, divisions) = registry.grid_sample(c, i);
                first + (last - first) * j as f64 / divisions as f64
            };
            if !t.is_finite() {
                return Ok(None);
            }
            sides[side].push((t, registry.position(c, if a < b { i } else { n - i })?));
        }
    }
    for (side, pole) in sides.iter_mut().zip(poles) {
        if pole.is_some() {
            if !side.is_empty() {
                return Ok(None);
            }
            continue;
        }
        side.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Only adjacent pieces meeting at the very same authored vertex may
        // contribute twice. Distinct vertices at an equal UV never coalesce.
        side.dedup();
        if side.first().map(|p| p.0) != Some(lo)
            || side.last().map(|p| p.0) != Some(hi)
            || side.windows(2).any(|w| w[0].0 >= w[1].0)
        {
            return Ok(None);
        }
    }
    // A full sphere (STEP VERTEX_LOOP) has no regular latitude from
    // which to borrow the longitude grid. These samples are entirely
    // interior except for two rows mapped to the two actual pole vertices.
    // Keep knots exact even when the chart uses unequal angular spans.
    if let [Some(a), Some(b)] = poles {
        if a == b {
            return Ok(None);
        }
        let source = if d == 0 {
            &face.surface.knots_u
        } else {
            &face.surface.knots_v
        };
        let mut breaks = vec![lo];
        breaks.extend(source.iter().copied().filter(|&x| x > lo && x < hi));
        breaks.dedup();
        breaks.push(hi);
        // A closed revolution has four quarter turns. Keep the angular
        // resolution of its four source charts after a grid merge. There
        // is no nondegenerate edge from which to read that schedule.
        let n = (segments * 4).div_ceil(breaks.len() - 1);
        let mut knots = vec![lo];
        for span in breaks.windows(2) {
            for i in 1..n {
                knots.push(span[0] + (span[1] - span[0]) * i as f64 / n as f64);
            }
            knots.push(span[1]);
        }
        if knots.windows(2).any(|w| w[0] >= w[1]) {
            return Err(input("Unresolvable spacing in a two-pole chart"));
        }
        return Ok(Some(Axis {
            sides: [vec![a; knots.len()], vec![b; knots.len()]],
            knots,
        }));
    }
    let knots: Vec<_> = sides[usize::from(poles[0].is_some())]
        .iter()
        .map(|p| p.0)
        .collect();
    if knots.len() < 2 {
        return Ok(None);
    }
    let mut indices: [Vec<usize>; 2] = Default::default();
    for (i, side) in sides.into_iter().enumerate() {
        if let Some(pole) = poles[i] {
            indices[i] = vec![pole; knots.len()];
            continue;
        }
        // Incompatible sides are triangulated from their exact boundary
        // polygons in preview mode. A rectangular certificate needs a grid.
        if side.len() != knots.len() || side.iter().zip(&knots).any(|(p, t)| p.0 != *t) {
            return Ok(None);
        }
        indices[i] = side.into_iter().map(|(_, id)| id).collect();
    }
    Ok(Some(Axis {
        knots,
        sides: indices,
    }))
}

pub(in crate::brep) fn rectangular_face(
    model: &brep_core::Model,
    face: &brep_core::Face,
    segments: usize,
    registry: &EdgeSamplingRegistry,
) -> Result<Option<FaceMesh>> {
    let Some([u0, u1, v0, v1]) = rectangular_trim_domain(model, face)? else {
        return Ok(None);
    };
    let bounds = [[u0, u1], [v0, v1]];
    let Some(u) = axis(model, face, registry, 0, bounds, segments)? else {
        return Ok(None);
    };
    let Some(v) = axis(model, face, registry, 1, bounds, segments)? else {
        return Ok(None);
    };
    let (w, h) = (u.knots.len(), v.knots.len());
    let count = w.saturating_mul(h);
    if count > 480_000 {
        return Err(input("B-rep rectangular grid exceeds 480000 positions"));
    }
    let poles: Vec<_> = model.loops[face.outer]
        .coedges
        .iter()
        .filter_map(|c| {
            let e = &model.edges[c.edge];
            e.degenerate.then_some(e.vertices[0])
        })
        .collect();
    let mut out = FaceMesh {
        uv: Vec::with_capacity(count),
        shared: Vec::with_capacity(count),
        triangles: vec![],
    };
    for (j, &y) in v.knots.iter().enumerate() {
        for (i, &x) in u.knots.iter().enumerate() {
            let a = (j == 0 || j == h - 1).then(|| u.sides[usize::from(j > 0)][i]);
            let b = (i == 0 || i == w - 1).then(|| v.sides[usize::from(i > 0)][j]);
            if a.is_some() && b.is_some() && a != b {
                return Ok(None);
            }
            out.uv.push([x, y]);
            out.shared.push(a.or(b));
        }
    }
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let a = y * w + x;
            for triangle in [[a, a + 1, a + w + 1], [a, a + w + 1, a + w]] {
                let repeated = (0..3).find_map(|i| {
                    let first = out.shared[triangle[i]];
                    first.filter(|_| first == out.shared[triangle[(i + 1) % 3]])
                });
                if let Some(vertex) = repeated {
                    if !poles.contains(&vertex) {
                        return Err(input(
                            "Sampling resolution collapses a nondegenerate boundary",
                        ));
                    }
                    continue;
                }
                out.triangles.push(triangle);
            }
        }
    }
    Ok(Some(out))
}
