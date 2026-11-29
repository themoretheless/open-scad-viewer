use super::*;

/// Extract simple directed boundary loops. Self-touching walks are cut into
/// simple loops at the repeated vertex; the flag says whether the loop passes
/// through a vertex with several outgoing boundary edges (a pinched
/// boundary).
pub(super) fn boundary_loops(triangles: &[[usize; 3]]) -> Vec<(Vec<usize>, bool)> {
    let flat: Vec<usize> = triangles.iter().flatten().copied().collect();
    let uses = mesh_topology::EdgeUses::new(&flat);
    let mut out_edges: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for [a, b] in uses.boundary() {
        out_edges.entry(a).or_default().push(b);
    }
    for targets in out_edges.values_mut() {
        targets.sort_unstable();
    }
    let mut cursor: BTreeMap<usize, usize> = out_edges.keys().map(|&v| (v, 0)).collect();
    let mut loops = Vec::new();
    let starts: Vec<usize> = out_edges.keys().copied().collect();
    for start in starts {
        loop {
            // Walk from `start`; cut a simple cycle whenever a vertex repeats.
            let mut path = vec![start];
            let mut on_path: HashMap<usize, usize> = HashMap::from([(start, 0)]);
            let mut cur = start;
            let mut walked = false;
            loop {
                let c = cursor.get_mut(&cur);
                let Some(n) = c.and_then(|c| {
                    let t = out_edges[&cur].get(*c).copied();
                    *c += 1;
                    t
                }) else {
                    break;
                };
                walked = true;
                if let Some(&pos) = on_path.get(&n) {
                    let cycle: Vec<usize> = path[pos..].to_vec();
                    for v in &cycle[1..] {
                        on_path.remove(v);
                    }
                    path.truncate(pos + 1);
                    let touches = cycle.iter().any(|v| out_edges[v].len() > 1);
                    if cycle.len() >= 3 {
                        loops.push((cycle, touches));
                    }
                } else {
                    on_path.insert(n, path.len());
                    path.push(n);
                }
                cur = n;
            }
            if !walked {
                break;
            }
        }
    }
    loops
}

/// Newell vector of a loop (twice the vector area).
fn newell(positions: &[f64], loop_vs: &[usize]) -> [f64; 3] {
    let mut n = [0.0f64; 3];
    for i in 0..loop_vs.len() {
        let p = &positions[loop_vs[i] * 3..loop_vs[i] * 3 + 3];
        let j = loop_vs[(i + 1) % loop_vs.len()];
        let q = &positions[j * 3..j * 3 + 3];
        n[0] += (p[1] - q[1]) * (p[2] + q[2]);
        n[1] += (p[2] - q[2]) * (p[0] + q[0]);
        n[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    n
}

/// Whether a loop is within the hole-filling limits.
fn within_limits(positions: &[f64], loop_vs: &[usize], limits: &HoleFillLimits) -> bool {
    if limits
        .max_loop_vertices
        .is_some_and(|max| loop_vs.len() > max)
    {
        return false;
    }
    let n = newell(positions, loop_vs);
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if limits.max_area.is_some_and(|max| !(len / 2.0).partial_cmp(&max).is_some_and(|order| order.is_le())) {
        return false;
    }
    if let Some(max) = limits.max_plane_deviation {
        if len.is_nan() || len <= 0.0 {
            return false;
        }
        let k = loop_vs.len() as f64;
        let mut c = [0.0f64; 3];
        for &v in loop_vs {
            for (a, ca) in c.iter_mut().enumerate() {
                *ca += positions[v * 3 + a] / k;
            }
        }
        let deviation = loop_vs
            .iter()
            .map(|&v| {
                (0..3)
                    .map(|a| (positions[v * 3 + a] - c[a]) * n[a] / len)
                    .sum::<f64>()
                    .abs()
            })
            .fold(0.0f64, f64::max);
        if !deviation.partial_cmp(&max).is_some_and(|order| order.is_le()) {
            return false;
        }
    }
    true
}

/// Triangulate boundary loops and append the fill triangles. With
/// `stitch_pass`, only loops cut out of self-touching walks are filled;
/// otherwise only loops that never touch a pinched boundary vertex. Loops
/// beyond [`HoleFillLimits`] are refused; fills whose diagonals already
/// exist in the mesh are skipped.
pub(super) fn fill_boundary_loops(
    positions: &[f64],
    mesh: &mut Tris,
    options: &RepairOptions,
    stitch_pass: bool,
    budget: &mut Budget,
    report: &mut RepairReport,
) {
    if !budget.charge(mesh.tris.len() as u64) {
        return;
    }
    let loops: Vec<Vec<usize>> = boundary_loops(&mesh.tris)
        .into_iter()
        .filter(|(_, touches)| *touches == stitch_pass)
        .map(|(l, _)| l)
        .collect();
    if loops.is_empty() {
        return;
    }
    if stitch_pass {
        report.stitched_loops += loops.len();
    }
    // Hole loops wind opposite to the exterior contour on a consistently
    // oriented surface. Filling the exterior contour would double-cover the
    // sheet (and clash with interior diagonals), so with several loops only
    // the ones wound against the largest-area loop are filled. A single
    // loop is always filled: it is the hole by definition.
    let areas: Vec<f64> = loops
        .iter()
        .map(|l| loop_signed_area(positions, l))
        .collect();
    let exterior = areas
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map(|(i, _)| i)
        .expect("loops is non-empty here");
    let mut edges: HashSet<EdgeKey> = mesh
        .tris
        .iter()
        .flat_map(|t| (0..3).map(move |i| edge_key(t[i], t[(i + 1) % 3])))
        .collect();
    for (li, loop_vs) in loops.iter().enumerate() {
        if loops.len() > 1 && (li == exterior || areas[li] * areas[exterior] > 0.0) {
            continue; // exterior contour, or another sheet's outside
        }
        if !within_limits(positions, loop_vs, &options.hole_limits) {
            report.refused_holes += 1;
            continue;
        }
        let Some(tris) = triangulate_loop(positions, loop_vs, budget) else {
            if !budget.ok() {
                return;
            }
            continue;
        };
        // A diagonal that already exists would become a 3-use edge.
        let boundary: HashSet<EdgeKey> = (0..loop_vs.len())
            .map(|k| edge_key(loop_vs[k], loop_vs[(k + 1) % loop_vs.len()]))
            .collect();
        let clash = tris.iter().any(|t| {
            (0..3).any(|e| {
                let key = edge_key(loop_vs[t[e]], loop_vs[t[(e + 1) % 3]]);
                !boundary.contains(&key) && edges.contains(&key)
            })
        });
        if clash {
            continue;
        }
        if !budget.take_fill(tris.len()) {
            return;
        }
        // Orient fill triangles so boundary edges are traversed against the
        // surface direction (ear clipping yields a consistently wound strip,
        // so one probe orients them all).
        let boundary_dir: HashSet<(usize, usize)> = (0..loop_vs.len())
            .map(|k| (loop_vs[k], loop_vs[(k + 1) % loop_vs.len()]))
            .collect();
        let needs_flip = tris.iter().any(|t| {
            (0..3).any(|e| boundary_dir.contains(&(loop_vs[t[e]], loop_vs[t[(e + 1) % 3]])))
        });
        report.filled_holes += 1;
        report.filled_triangles += tris.len();
        for mut t in tris {
            if needs_flip {
                t.swap(1, 2);
            }
            let tri = [loop_vs[t[0]], loop_vs[t[1]], loop_vs[t[2]]];
            for i in 0..3 {
                edges.insert(edge_key(tri[i], tri[(i + 1) % 3]));
            }
            mesh.tris.push(tri);
            mesh.source.push(None);
        }
    }
}

/// Signed projected loop area along its dominant normal axis (half the
/// Newell normal component). Sign distinguishes hole loops from the
/// exterior contour on a consistently oriented surface.
fn loop_signed_area(positions: &[f64], loop_vs: &[usize]) -> f64 {
    let n = newell(positions, loop_vs);
    n[dominant_axis(n)] / 2.0
}

fn dominant_axis(n: [f64; 3]) -> usize {
    if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
        0
    } else if n[1].abs() >= n[2].abs() {
        1
    } else {
        2
    }
}

/// Triangulate a simple 3D loop, returning triangle indices into `loop_vs`
/// with the same winding as the polygon orientation on its best-fit plane.
/// `None` when the loop is degenerate (zero-area or unclippable) or the work
/// budget ran out (ear clipping is O(n²) per loop, so large loops are
/// refused by budget rather than stalling).
fn triangulate_loop(
    positions: &[f64],
    loop_vs: &[usize],
    budget: &mut Budget,
) -> Option<Vec<[usize; 3]>> {
    let n = newell(positions, loop_vs);
    let len2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
    if !len2.is_finite() || len2 <= 1e-24 {
        return None;
    }
    // Project onto the plane perpendicular to the dominant axis.
    let axis = dominant_axis(n);
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let pts: Vec<(f64, f64)> = loop_vs
        .iter()
        .map(|&i| (positions[i * 3 + u], positions[i * 3 + v]))
        .collect();
    let signed_area: f64 = (0..pts.len())
        .map(|i| {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % pts.len()];
            x0 * y1 - x1 * y0
        })
        .sum::<f64>()
        / 2.0;
    if signed_area.abs() <= 1e-24 || !signed_area.is_finite() {
        return None;
    }
    // Ear clipping on a CCW-normalised index list.
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    if signed_area < 0.0 {
        idx.reverse();
    }
    let cross = |a: usize, b: usize, c: usize| -> f64 {
        (pts[b].0 - pts[a].0) * (pts[c].1 - pts[a].1)
            - (pts[b].1 - pts[a].1) * (pts[c].0 - pts[a].0)
    };
    let inside = |p: usize, a: usize, b: usize, c: usize| -> bool {
        cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
    };
    let mut out = Vec::with_capacity(idx.len() - 2);
    while idx.len() > 3 {
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            if !budget.charge(m as u64) {
                return None;
            }
            let (a, b, c) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            if cross(a, b, c) <= 0.0 {
                continue; // reflex vertex
            }
            if idx
                .iter()
                .any(|&p| p != a && p != b && p != c && inside(p, a, b, c))
            {
                continue;
            }
            out.push([a, b, c]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            return None; // numerically unclippable; left for residual
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    Some(out)
}
