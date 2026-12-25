use super::*;

/// A boundary-only triangulation connects boundary samples by chords that
/// are interior to this face. Along a curved authored edge the face across
/// it can pick the same chord between the same two samples, and the two
/// meshes then share an edge that is not authored: four triangles on one 3D
/// edge, no longer a manifold shell. A lens can also share chords across
/// different arcs. Split only interior chords whose ends belong to the
/// same authored edge or another common face. Private UV samples are
/// evaluated on each carrier, keeping the authored seam untouched.
pub(super) fn split_boundary_chords(
    mesh: &mut FaceMesh, edges_of: &[[usize; 2]], face: usize, owners: &BoundaryOwners,
) {
    let incident = |p: usize| owners.at(mesh.shared[p].unwrap(), edges_of[p][0]);
    // A triangular lens has no internal chord. Give it an interior
    // sample if all three corners also occur on a single other face.
    if let &[[a, b, c]] = mesh.triangles.as_slice() {
        if incident(a).iter().any(|&f| f != face
            && incident(b).binary_search(&f).is_ok() && incident(c).binary_search(&f).is_ok()) {
            let m = mesh.uv.len();
            mesh.uv.push(std::array::from_fn(|i| (mesh.uv[a][i] + mesh.uv[b][i] + mesh.uv[c][i]) / 3.));
            mesh.shared.push(None);
            mesh.triangles = vec![[a,b,m], [b,c,m], [c,a,m]];
        }
        return;
    }
    let same_edge = |p: usize, q: usize| edges_of[p].iter().any(|e| edges_of[q].contains(e));
    // A split only introduces edges incident on a private midpoint.
    // Index the original chords once, then process each triangle in
    // chord order. Rebuilding the entire incidence after every split
    // was quadratic for densely sampled convex trims.
    let key = |p: usize, q: usize| [p.min(q), p.max(q)];
    let mut chords = BTreeMap::<[usize; 2], usize>::new();
    for t in &mesh.triangles {
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            if same_edge(p,q) || owners.also_meet(face, incident(p), incident(q)) {
                *chords.entry(key(p,q)).or_default() += 1;
            }
        }
    }
    chords.retain(|_, count| *count == 2);
    if chords.is_empty() { return; }
    for (&[p,q], midpoint) in &mut chords {
        *midpoint = mesh.uv.len();
        mesh.uv.push([
            (mesh.uv[p][0] + mesh.uv[q][0]) / 2.,
            (mesh.uv[p][1] + mesh.uv[q][1]) / 2.,
        ]);
        mesh.shared.push(None);
    }
    let mut result = Vec::with_capacity(mesh.triangles.len() + 2 * chords.len());
    for &[a,b,c] in &mesh.triangles {
        let offset = result.len();
        result.push([a,b,c]);
        let mut edges = [key(a,b),key(b,c),key(c,a)];
        edges.sort_unstable();
        for edge in edges {
            let Some(&m) = chords.get(&edge) else { continue };
            // Exactly one descendant still contains this original edge.
            for t in &mut result[offset..] {
                if let Some(k) = (0..3).find(|&k| key(t[k], t[(k + 1) % 3]) == edge) {
                    let (p,q,x) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                    *t = [p,m,x];
                    result.push([m,q,x]);
                    break;
                }
            }
        }
    }
    mesh.triangles = result;
}

/// All samples of a pole are one point, so a chord from a sample `a` to the pole can run
/// over another sample `m` of the same generator and leave a triangle without area. Turn
/// that chord into `m` and the opposite corner, sample by sample along the pole.
pub(in crate::brep) fn turn_pole_chords(mesh: &mut FaceMesh, points: &[[f64; 3]], is_pole: impl Fn(usize) -> bool) {
    let on_chord = |a: usize, m: usize, tip: usize| {
        let leg = |p: usize, q: usize| -> [f64; 3] { std::array::from_fn(|i| points[q][i] - points[p][i]) };
        let dot = |x: [f64; 3], y: [f64; 3]| (0..3).map(|i| x[i] * y[i]).sum::<f64>();
        let (long, short) = (leg(a, tip), leg(a, m));
        let along = dot(long, short) / dot(long, long);
        let off: [f64; 3] = std::array::from_fn(|i| {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            long[j] * short[k] - long[k] * short[j]
        });
        along > 0. && along < 1. && dot(off, off) <= 1e-18 * dot(long, long).powi(2)
    };
    let area = |uv: &[[f64; 2]], t: [usize; 3]| {
        let [a, b, c] = t.map(|i| uv[i]);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut across = BTreeMap::<[usize; 2], usize>::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        (0..3).for_each(|k| { across.insert([t[k], t[(k + 1) % 3]], i); });
    }
    let mut queue = (0..mesh.triangles.len()).collect::<Vec<_>>();
    let mut waiting = Vec::new();
    let mut moved = false;
    // Each turn moves one chord a sample further along the pole.
    let mut turns = 16 * mesh.triangles.len();
    loop {
        let Some(i) = queue.pop() else {
            // A chord whose neighbour lies on the same generator waits until that one has turned.
            if !std::mem::take(&mut moved) { return; }
            queue.append(&mut waiting);
            continue;
        };
        let t = mesh.triangles[i];
        // The chord `from -> to` joins the far sample to the pole; `m` lies on it.
        let Some([from, to, m]) = (0..3).map(|k| [t[k], t[(k + 1) % 3], t[(k + 2) % 3]]).find(|&[from, to, m]| {
            !is_pole(m) && (is_pole(to) && !is_pole(from) && on_chord(from, m, to)
                || is_pole(from) && !is_pole(to) && on_chord(to, m, from))
        }) else { continue };
        let Some(&j) = across.get(&[to, from]) else { continue };
        let Some(&x) = mesh.triangles[j].iter().find(|&&v| v != from && v != to) else { continue };
        let turned = [[from, x, m], [x, to, m]];
        let sign = area(&mesh.uv, t).signum();
        if turns == 0 { return; }
        if turned.iter().any(|&t| area(&mesh.uv, t) * sign <= 0.) {
            waiting.push(i);
            continue;
        }
        turns -= 1;
        moved = true;
        for (slot, t) in [i, j].into_iter().zip(turned) {
            mesh.triangles[slot] = t;
            (0..3).for_each(|k| { across.insert([t[k], t[(k + 1) % 3]], slot); });
            queue.push(slot);
        }
        across.remove(&[from, to]);
        across.remove(&[to, from]);
    }
}

pub(super) fn repair_collinear_triangles(mesh: &mut FaceMesh, points: &[[f64; 3]]) {
    let normal = |a: usize, b: usize, c: usize| represented_triangle_cross(points[a], points[b], points[c]);
    let Some(n) = mesh.triangles.iter().filter_map(|t| normal(t[0], t[1], t[2])).find(|n| *n != [0; 3]) else { return; };
    let axis = (0..3).max_by_key(|&i| n[i].unsigned_abs()).unwrap();
    let area = |a, b, c| normal(a, b, c).map(|n| n[axis].signum());
    loop {
        let mut replacement = None;
        'search: for (i, t) in mesh.triangles.iter().enumerate() {
            if normal(t[0], t[1], t[2]) != Some([0; 3]) { continue; }
            for k in 0..3 {
                let [a, b, c] = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]];
                let [pa, pb, pc] = [points[a], points[b], points[c]];
                let Some(j) = (0..3).find(|&j| pa[j] != pb[j]) else { continue; };
                if a == b || a == c || b == c || !(pa[j].min(pb[j]) < pc[j] && pc[j] < pa[j].max(pb[j])) { continue; }
                let neighbors: Vec<_> = mesh.triangles.iter().enumerate().filter(|(_, q)| q.contains(&a) && q.contains(&b)).collect();
                if neighbors.len() != 2 { continue; }
                let Some((j, q)) = neighbors.into_iter().find(|(j, _)| *j != i) else { continue; };
                let Some(&d) = q.iter().find(|&&v| v != a && v != b) else { continue; };
                let forward = (0..3).any(|l| q[l] == a && q[(l + 1) % 3] == b);
                let (u, v) = if forward { (a, b) } else { (b, a) };
                let Some(sign) = area(q[0], q[1], q[2]) else { continue; };
                let (first, second) = ([u, c, d], [c, v, d]);
                if sign == 0 || area(first[0], first[1], first[2]) != Some(sign) || area(second[0], second[1], second[2]) != Some(sign) { continue; }
                replacement = Some((i, j, first, second));
                break 'search;
            }
        }
        let Some((i, j, first, second)) = replacement else { return; };
        mesh.triangles[i] = first;
        mesh.triangles[j] = second;
    }
}

fn represented_triangle_cross(a: [f64;3], b: [f64;3], c: [f64;3]) -> Option<[i128;3]> {
    let points=[a,b,c]; let mut parts=[[(0i128,0i32);3];3]; let mut exponent=i32::MAX;
    for i in 0..3 {for j in 0..3 {
        let x=points[i][j]; if !x.is_finite() {return None;}
        let bits=x.to_bits(); let field=((bits>>52)&2047) as i32;
        let mut mantissa=bits&((1u64<<52)-1);
        let mut e=if field==0 {-1074} else {mantissa|=1u64<<52;field-1075};
        if mantissa!=0 {let shift=mantissa.trailing_zeros();mantissa>>=shift;e+=shift as i32;exponent=exponent.min(e);}
        let signed=if bits>>63==0 {mantissa as i128} else {-(mantissa as i128)};
        parts[i][j]=(signed,e);
    }}
    if exponent==i32::MAX {return Some([0;3]);}
    let mut p=[[0i128;3];3];
    for i in 0..3 {for j in 0..3 {let (m,e)=parts[i][j];if m==0 {continue;}
        let shift=u32::try_from(e-exponent).ok()?;if shift>126 {return None;}
        p[i][j]=m.checked_mul(1i128.checked_shl(shift)?)?;
    }}
    let mut ab=[0i128;3];let mut ac=[0i128;3];
    for j in 0..3 {ab[j]=p[1][j].checked_sub(p[0][j])?;ac[j]=p[2][j].checked_sub(p[0][j])?;}
    Some([
        ab[1].checked_mul(ac[2])?.checked_sub(ab[2].checked_mul(ac[1])?)?,
        ab[2].checked_mul(ac[0])?.checked_sub(ab[0].checked_mul(ac[2])?)?,
        ab[0].checked_mul(ac[1])?.checked_sub(ab[1].checked_mul(ac[0])?)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_over_a_sample_of_the_same_generator_turns_away() {
        // The chart of a cone: samples 0, 1 of one generator, the pole 2, 3 and a far sample 4.
        let mut mesh = FaceMesh {
            uv: vec![[0., 0.], [0., 1.], [0., 2.], [1., 2.], [2., 0.]],
            shared: vec![None; 5],
            triangles: vec![[0, 3, 1], [1, 3, 2], [0, 4, 3]],
        };
        let tip = [0., 0., 2.];
        let points = [[2., 0., 0.], [1., 0., 1.], tip, tip, [0., 2., 0.]];
        turn_pole_chords(&mut mesh, &points, |i| i == 2 || i == 3);
        assert_eq!(mesh.triangles, vec![[0, 4, 1], [1, 3, 2], [4, 3, 1]]);
    }
}
