use super::arrangement::arrange;
use super::*;
use crate::pause::complete;

pub fn area(r: &[[f64; 2]]) -> f64 {
    let Some(&origin) = r.first() else {
        return 0.;
    };
    (1..r.len().saturating_sub(1))
        .map(|i| cross2(sub2(r[i], origin), sub2(r[i + 1], origin)))
        .sum::<f64>()
        / 2.
}

/// Total Euclidean perimeter of a collection of closed polygon rings.
pub fn perimeter(rings: &Rings) -> f64 {
    let mut total = 0.0;
    for r in rings {
        if r.len() < 2 {
            continue;
        }
        let n = if r.len() > 2 && r.first() == r.last() {
            r.len() - 1
        } else {
            r.len()
        };
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let a = r[i];
            let b = r[(i + 1) % n];
            total += (b[0] - a[0]).hypot(b[1] - a[1]);
        }
    }
    total
}

/// Area-weighted 2D centroid of a collection of closed polygon rings (including holes
/// with opposite winding). Falls back to vertex-average centroid if the signed area
/// vanishes, or returns `None` if `rings` has no finite vertices.
pub fn centroid(rings: &Rings) -> Option<[f64; 2]> {
    let mut area2_sum = 0.0;
    let mut cx_sum = 0.0;
    let mut cy_sum = 0.0;
    let mut vx_sum = 0.0;
    let mut vy_sum = 0.0;
    let mut v_count = 0usize;

    for r in rings {
        let n = if r.len() > 1 && r.first() == r.last() {
            r.len() - 1
        } else {
            r.len()
        };
        for &p in &r[..n] {
            if !p[0].is_finite() || !p[1].is_finite() {
                return None;
            }
            vx_sum += p[0];
            vy_sum += p[1];
            v_count += 1;
        }
        if n < 3 {
            continue;
        }
        let origin = r[0];
        for i in 1..n - 1 {
            let u = sub2(r[i], origin);
            let v = sub2(r[i + 1], origin);
            let cross = cross2(u, v);
            area2_sum += cross;
            cx_sum += cross * (origin[0] + r[i][0] + r[i + 1][0]);
            cy_sum += cross * (origin[1] + r[i][1] + r[i + 1][1]);
        }
    }
    if v_count == 0 {
        return None;
    }
    if area2_sum.abs() > 1e-15 {
        Some([cx_sum / (3.0 * area2_sum), cy_sum / (3.0 * area2_sum)])
    } else {
        Some([vx_sum / v_count as f64, vy_sum / v_count as f64])
    }
}
pub(super) fn winding(p: [f64; 2], rings: &Rings) -> i32 {
    let mut winding = 0;
    for r in rings {
        for i in 0..r.len() {
            let a = r[i];
            let b = r[(i + 1) % r.len()];
            if a[1] <= p[1] && b[1] > p[1] {
                if cross2(sub2(b, a), sub2(p, a)) > 0. {
                    winding += 1;
                }
            } else if a[1] > p[1] && b[1] <= p[1] && cross2(sub2(b, a), sub2(p, a)) < 0. {
                winding -= 1;
            }
        }
    }
    winding
}
pub fn contains_point(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    inside(p, &vec![ring.to_vec()])
}
pub fn inside(p: [f64; 2], rings: &Rings) -> bool {
    inside_with_rule(p, rings, FillRule::NonZero)
}

/// Classify a point against the combined winding of all rings. Points exactly
/// on a boundary are not assigned a separate boundary classification.
pub fn inside_with_rule(p: [f64; 2], rings: &Rings, rule: FillRule) -> bool {
    filled(winding(p, rings), Some(rule))
}

pub(super) fn filled(winding: i32, rule: Option<FillRule>) -> bool {
    match rule {
        Some(FillRule::NonZero) => winding != 0,
        Some(FillRule::EvenOdd) => winding % 2 != 0,
        None => winding > 0, // Existing CAD profile contract: Positive winding.
    }
}

pub fn hull2(mut p: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let mut h = Vec::with_capacity(p.len() + 1);
    for &v in &p {
        while h.len() >= 2
            && cross2(
                sub2(h[h.len() - 1], h[h.len() - 2]),
                sub2(v, h[h.len() - 1]),
            ) <= 0.
        {
            h.pop();
        }
        h.push(v)
    }
    let lower = h.len();
    for &v in p.iter().rev().skip(1) {
        while h.len() > lower
            && cross2(
                sub2(h[h.len() - 1], h[h.len() - 2]),
                sub2(v, h[h.len() - 1]),
            ) <= 0.
        {
            h.pop();
        }
        h.push(v)
    }
    h.pop();
    h
}

/// Certify a strictly convex contour by matching its complete cyclic vertex
/// order to the convex hull. Same-sign turns alone would accept a pentagram.
/// Coordinates must already be validated by the caller.
pub(crate) fn convex_boundary(ring: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
    let ring = if ring.len() > 1 && ring.first() == ring.last() {
        &ring[..ring.len() - 1]
    } else {
        ring
    };
    if ring.len() < 3 {
        return None;
    }
    let hull = hull2(ring.to_vec());
    if hull.len() != ring.len() {
        return None;
    }
    let start = hull.iter().position(|p| *p == ring[0])?;
    let n = hull.len();
    if (0..n).all(|i| ring[i] == hull[(start + i) % n])
        || (0..n).all(|i| ring[i] == hull[(start + n - i) % n])
    {
        Some(hull)
    } else {
        None
    }
}

/// Validate the numeric domain before predicates or convex shortcuts. Local
/// squared lengths, cross products and their area sums must fit binary64. This
/// accepts the complete finite f32 coordinate range used by UI path importers;
/// the limit depends on representable arithmetic, not document units.
pub(crate) fn coordinate_metrics<'a>(
    points: impl Iterator<Item = &'a [f64; 2]>,
) -> Result<(f64, f64)> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    let mut scale = 0_f64;
    let mut count = 0_usize;
    for point in points {
        check(
            point.iter().all(|v| v.is_finite()),
            "Invalid planar coordinate",
        )?;
        count += 1;
        for k in 0..2 {
            min[k] = min[k].min(point[k]);
            max[k] = max[k].max(point[k]);
            scale = scale.max(point[k].abs());
        }
    }
    if count == 0 {
        return Ok((0., 0.));
    }
    let extent = (max[0] - min[0]).max(max[1] - min[1]);
    let squared = extent * extent;
    check(
        extent == 0. || (squared > 0. && (squared * 8. * count as f64).is_finite()),
        "Planar extent exceeds binary64 numeric range",
    )?;
    Ok((scale, extent))
}
/// Split an arrangement at intersections, classify its two sides and retain only
/// the result boundary. Both crossing and collinear overlapping segments split.
pub fn planar(a: &Rings, b: &Rings, op: &str) -> Result<Rings> {
    complete(arrange(a, b, op, [None; 2]))
}

/// Folds `op` over normalized regions in order. Regions wind once around their inside, so one
/// arrangement of all of them answers a union, and one of the first against the rest a
/// difference; repeating it for every region would walk the growing outline each time.
pub fn planar_many(regions: &[&Rings], op: &str) -> Result<Rings> {
    complete(planar_many_in_steps(regions, op))
}

/// [`planar_many`] that hands control back between its stages.
pub async fn planar_many_in_steps(regions: &[&Rings], op: &str) -> Result<Rings> {
    let Some((first, rest)) = regions.split_first() else {
        return Ok(vec![]);
    };
    if rest.is_empty() {
        return Ok((*first).clone());
    }
    if rest.len() > 1 && matches!(op, "union" | "difference") {
        let joined: Rings = rest.iter().flat_map(|r| r.iter().cloned()).collect();
        if let Ok(result) = arrange(first, &joined, op, [None; 2]).await {
            return Ok(result);
        }
        // Regions too large for one arrangement can still pass by halves, whose inner edges are gone.
        let at = if op == "union" { regions.len() / 2 } else { 1 };
        let left = Box::pin(planar_many_in_steps(&regions[..at], "union")).await?;
        let right = Box::pin(planar_many_in_steps(&regions[at..], "union")).await?;
        return arrange(&left, &right, op, [None; 2]).await;
    }
    let mut result = (*first).clone();
    for region in rest {
        result = arrange(&result, region, op, [None; 2]).await?;
    }
    Ok(result)
}

pub fn nonzero(r: &Rings) -> Result<Rings> {
    normalize(r, FillRule::NonZero)
}

/// Resolve crossings, overlapping contours and winding into oriented region
/// boundaries. Filled material lies to the left: outer rings are CCW and holes
/// are CW. A winding cancellation is a valid empty result.
pub fn normalize(rings: &Rings, rule: FillRule) -> Result<Rings> {
    planar_with_rules(rings, &vec![], "union", rule, rule)
}

/// Boolean two compound paths with independently specified fill rules.
/// Unlike [`planar`], clockwise outer contours are valid for both rules.
pub fn planar_with_rules(
    a: &Rings,
    b: &Rings,
    op: &str,
    rule_a: FillRule,
    rule_b: FillRule,
) -> Result<Rings> {
    check(
        matches!(
            op,
            "union" | "intersection" | "difference" | "xor" | "exclude"
        ),
        "Unknown planar boolean operation",
    )?;
    complete(arrange(a, b, op, [Some(rule_a), Some(rule_b)]))
}

pub fn offset(rings: &Rings, distance: f64, round: bool, segments: usize) -> Result<Rings> {
    offset_join(
        rings,
        distance,
        if round { "Round" } else { "Miter" },
        segments,
    )
}

/// Computes the minimum-area 2D oriented bounding box `(corners_ccw, area)` enclosing all
/// finite vertices in `rings` by evaluating bounding rectangles aligned with the edges of
/// the 2D convex hull (rotating calipers / edge-aligned min-area box).
///
/// Returns `None` if `rings` contains no finite vertices or if any coordinate is non-finite.
pub fn oriented_bounding_box_2d(rings: &Rings) -> Option<([Point; 4], f64)> {
    let mut pts = Vec::new();
    for r in rings {
        for &p in r {
            if !p[0].is_finite() || !p[1].is_finite() {
                return None;
            }
            pts.push(p);
        }
    }
    if pts.is_empty() {
        return None;
    }
    let hull = hull2(pts);
    if hull.is_empty() {
        return None;
    }
    if hull.len() == 1 {
        let p = hull[0];
        return Some(([p, p, p, p], 0.0));
    }
    if hull.len() == 2 {
        let a = hull[0];
        let b = hull[1];
        return Some(([a, b, b, a], 0.0));
    }

    let mut best_area = f64::INFINITY;
    let mut best_corners = [[0.0; 2]; 4];
    let n = hull.len();
    for i in 0..n {
        let p0 = hull[i];
        let p1 = hull[(i + 1) % n];
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len = dx.hypot(dy);
        if len <= 1e-15 {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let vx = -uy;
        let vy = ux;

        let mut min_u = f64::INFINITY;
        let mut max_u = f64::NEG_INFINITY;
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for &p in &hull {
            let rx = p[0] - p0[0];
            let ry = p[1] - p0[1];
            let u = rx * ux + ry * uy;
            let v = rx * vx + ry * vy;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        let w = (max_u - min_u).max(0.0);
        let h = (max_v - min_v).max(0.0);
        let box_area = w * h;
        if box_area < best_area {
            best_area = box_area;
            let pt = |u: f64, v: f64| -> [f64; 2] {
                [p0[0] + u * ux + v * vx, p0[1] + u * uy + v * vy]
            };
            best_corners = [
                pt(min_u, min_v),
                pt(max_u, min_v),
                pt(max_u, max_v),
                pt(min_u, max_v),
            ];
        }
    }
    if !best_area.is_finite() {
        return None;
    }
    Some((best_corners, best_area))
}
