use super::*;

/// A boundary-only triangulation connects boundary samples by chords that
/// are interior to this face. Along a curved authored edge the face across
/// it can pick the same chord between the same two samples, and the two
/// meshes then share an edge that is not authored: four triangles on one 3D
/// edge, no longer a manifold shell. Split every chord between two samples
/// of one authored edge at its midpoint with a private interior vertex;
/// chords lie inside the polygon, so the midpoint does. Samples of a
/// straight edge are collinear and never chorded, so planar faces keep
/// their boundary-only triangulation.
pub(super) fn split_boundary_chords(mesh: &mut FaceMesh, edges_of: &[[usize; 2]]) {
    let same_edge = |p: usize, q: usize| edges_of[p].iter().any(|e| edges_of[q].contains(e));
    loop {
        let mut incidence = BTreeMap::<[usize; 2], Vec<usize>>::new();
        for (index, t) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let (p, q) = (t[k], t[(k + 1) % 3]);
                incidence
                    .entry([p.min(q), p.max(q)])
                    .or_default()
                    .push(index);
            }
        }
        let chord = incidence.iter().find(|([p, q], tris)| {
            tris.len() == 2
                && mesh.shared[*p].is_some()
                && mesh.shared[*q].is_some()
                && same_edge(*p, *q)
        });
        let Some((&[p, q], tris)) = chord else {
            return;
        };
        let (first, second) = (tris[0].min(tris[1]), tris[0].max(tris[1]));
        let m = mesh.uv.len();
        mesh.uv.push([
            (mesh.uv[p][0] + mesh.uv[q][0]) / 2.,
            (mesh.uv[p][1] + mesh.uv[q][1]) / 2.,
        ]);
        mesh.shared.push(None);
        let mut replacement = Vec::with_capacity(4);
        for &index in &[first, second] {
            let t = mesh.triangles[index];
            let x = t.into_iter().find(|&v| v != p && v != q).expect("a triangle sharing edge p-q has a distinct third vertex");
            // Keep the winding: p -> q -> x becomes p -> m -> x, m -> q -> x.
            if (0..3).any(|k| t[k] == p && t[(k + 1) % 3] == q) {
                replacement.push([p, m, x]);
                replacement.push([m, q, x]);
            } else {
                replacement.push([q, m, x]);
                replacement.push([m, p, x]);
            }
        }
        mesh.triangles.swap_remove(second);
        mesh.triangles.swap_remove(first);
        mesh.triangles.extend(replacement);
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
