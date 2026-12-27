use super::*;

/// Re-pairs the edges meeting at a touching point so that every occurrence
/// owns exactly one material wedge: rays sorted CCW must alternate outgoing,
/// incoming; each outgoing ray is joined to the next incoming ray. A
/// non-alternating fan means the rings overlap at that point. An occurrence
/// keeps its outgoing edge, so rings that already turn within one wedge stay
/// as they are.
pub(super) fn relink_pinch(poly: &mut Poly, members: &[u32]) -> Result<()> {
    let q = poly.p(members[0]);
    // (target or source vertex, outgoing, occurrence)
    let mut rays: Vec<(u32, bool, u32)> = members
        .iter()
        .flat_map(|&v| {
            [
                (poly.next[v as usize], true, v),
                (poly.prev[v as usize], false, v),
            ]
        })
        .collect();
    let half = |w: P| {
        let d = sub(w, q);
        if d[1] > 0. || (d[1] == 0. && d[0] > 0.) {
            0
        } else {
            1
        }
    };
    let pos = &poly.pos;
    rays.sort_by(|x, y| {
        let (a, b) = (pos[x.0 as usize], pos[y.0 as usize]);
        half(a)
            .cmp(&half(b))
            .then_with(|| match orient_exact(q, a, b) {
                1 => std::cmp::Ordering::Less,
                -1 => std::cmp::Ordering::Greater,
                _ => x.cmp(y),
            })
    });
    let first_out = rays
        .iter()
        .position(|r| r.1)
        .ok_or_else(|| error("Profile rings overlap"))?;
    rays.rotate_left(first_out);
    for pair in rays.chunks(2) {
        check(
            pair[0].1 && !pair[1].1,
            "Profile rings overlap at a shared vertex",
        )?;
        let (target, _, v) = pair[0];
        let source = pair[1].0;
        poly.next[v as usize] = target;
        poly.prev[target as usize] = v;
        poly.prev[v as usize] = source;
        poly.next[source as usize] = v;
    }
    Ok(())
}

/// Every boundary edge is used once in its direction, every other edge is
/// used once in each direction (compared by coordinates across pinches).
pub(super) fn check_conforming(poly: &Poly, triangles: &[[u32; 3]]) -> Result<()> {
    let mut uses: FxHashMap<([u64; 2], [u64; 2]), u8> = FxHashMap::default();
    for t in triangles {
        for k in 0..3 {
            let e = (key(poly.p(t[k])), key(poly.p(t[(k + 1) % 3])));
            let count = uses.entry(e).or_default();
            *count += 1;
            check(*count == 1, "Profile triangulation overlaps itself")?;
        }
    }
    for v in 0..poly.pos.len() as u32 {
        let e = (key(poly.p(v)), key(poly.p(poly.next[v as usize])));
        check(
            uses.remove(&e).is_some(),
            "Profile triangulation lost a boundary edge",
        )?;
    }
    for &(a, b) in uses.keys() {
        check(
            uses.contains_key(&(b, a)),
            "Profile triangulation lost a face",
        )?;
    }
    Ok(())
}

/// Refuses crossings, overlapping edges and vertices inside other edges.
pub(super) fn validate_edges(poly: &Poly, work: &mut Work) -> Result<()> {
    let n = poly.pos.len() as u32;
    let mut edges: Vec<(f64, f64, u32)> = (0..n)
        .map(|i| {
            let (a, b) = (poly.p(i), poly.p(poly.next[i as usize]));
            (a[0].min(b[0]), a[0].max(b[0]), i)
        })
        .collect();
    edges.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.2.cmp(&y.2)));
    let mut active: Vec<(f64, u32)> = Vec::new();
    let strictly_inside = |a: P, b: P, c: P| {
        c != a
            && c != b
            && orient_exact(a, b, c) == 0
            && (c[0] - a[0]) * (c[0] - b[0]) <= 0.
            && (c[1] - a[1]) * (c[1] - b[1]) <= 0.
    };
    for &(min_x, max_x, i) in &edges {
        active.retain(|&(end, _)| end >= min_x);
        let (a, b) = (poly.p(i), poly.p(poly.next[i as usize]));
        let (ylo, yhi) = (a[1].min(b[1]), a[1].max(b[1]));
        work.charge(active.len() + 1)?;
        for &(_, j) in &active {
            let (c, d) = (poly.p(j), poly.p(poly.next[j as usize]));
            if c[1].max(d[1]) < ylo || c[1].min(d[1]) > yhi {
                continue;
            }
            check(
                !((a == c && b == d) || (a == d && b == c)),
                "Profile has overlapping edges",
            )?;
            if strictly_inside(a, b, c)
                || strictly_inside(a, b, d)
                || strictly_inside(c, d, a)
                || strictly_inside(c, d, b)
            {
                return Err(error("Profile has touching or overlapping edges"));
            }
            let (o1, o2) = (orient_exact(a, b, c), orient_exact(a, b, d));
            let (o3, o4) = (orient_exact(c, d, a), orient_exact(c, d, b));
            check(
                !(o1 * o2 < 0 && o3 * o4 < 0),
                "Profile boundary self-intersects",
            )?;
        }
        active.push((max_x, i));
    }
    Ok(())
}

fn winding(poly: &Poly, start: u32, end: u32, q: P) -> i32 {
    let mut w = 0;
    for i in start..end {
        let (a, b) = (poly.p(i), poly.p(poly.next[i as usize]));
        if a[1] <= q[1] {
            if b[1] > q[1] && orient_exact(a, b, q) > 0 {
                w += 1;
            }
        } else if b[1] <= q[1] && orient_exact(a, b, q) < 0 {
            w -= 1;
        }
    }
    w
}

/// Every hole must lie inside the outer ring and outside every other hole.
pub(super) fn validate_containment(
    poly: &Poly,
    ring_start: &[u32],
    clustered: &[bool],
    work: &mut Work,
) -> Result<()> {
    let rings = ring_start.len() - 1;
    // Bounding boxes reject most pairs before a winding test.
    let boxes: Vec<[f64; 4]> = (0..rings)
        .map(|r| {
            (ring_start[r]..ring_start[r + 1]).fold(
                [f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY],
                |b, i| {
                    let p = poly.p(i);
                    [
                        b[0].min(p[0]),
                        b[1].min(p[1]),
                        b[2].max(p[0]),
                        b[3].max(p[1]),
                    ]
                },
            )
        })
        .collect();
    for hole in 1..rings {
        // Any vertex not shared with another ring decides containment, because
        // boundaries neither cross nor overlap.
        let Some(sample) =
            (ring_start[hole]..ring_start[hole + 1]).find(|&i| !clustered[i as usize])
        else {
            continue;
        };
        let q = poly.p(sample);
        for other in 0..rings {
            if other == hole {
                continue;
            }
            let b = boxes[other];
            let in_box = q[0] >= b[0] && q[0] <= b[2] && q[1] >= b[1] && q[1] <= b[3];
            if !in_box {
                check(other != 0, "Profile hole lies outside the outer ring")?;
                continue;
            }
            work.charge((ring_start[other + 1] - ring_start[other]) as usize)?;
            let w = winding(poly, ring_start[other], ring_start[other + 1], q);
            if other == 0 {
                check(w != 0, "Profile hole lies outside the outer ring")?;
            } else {
                check(w == 0, "Profile holes are nested")?;
            }
        }
    }
    Ok(())
}
