//! Subdivision helpers shared by the surface/surface candidate loop.
use super::*;

pub(super) type PlaneCarrier = ([f64; 3], f64, [f64; 3], [f64; 3]);
pub(super) type SeedRefinement = ([f64; 2], [f64; 2], [f64; 3], ContactClass);
pub(super) type SurfaceCellPending = (
    [f64; 4],
    [f64; 4],
    Option<std::rc::Rc<SsiGrid>>,
    Option<std::rc::Rc<SsiGrid>>,
    usize,
);

pub(super) fn affine_plane(surface: &Surface) -> Result<Option<PlaneCarrier>> {
    // Any positive-weight coplanar chart is an affine plane carrier, not only deg 1×1.
    let o = point3(&surface.control_points[0][0])?;
    let mut u_dir = None;
    let mut v_dir = None;
    for row in &surface.control_points {
        for corner in row {
            let p = point3(corner)?;
            let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
            if norm3(d) <= 1e-15 {
                continue;
            }
            if u_dir.is_none() {
                u_dir = Some(d);
                continue;
            }
            let Some(u) = u_dir else {
                continue;
            };
            let c = cross3(u, d);
            if norm3(c) > 1e-12 {
                v_dir = Some(d);
                break;
            }
        }
        if v_dir.is_some() {
            break;
        }
    }
    let (Some(u_dir), Some(v_dir)) = (u_dir, v_dir) else {
        return Ok(None);
    };
    let n = cross3(u_dir, v_dir);
    let nn = norm3(n);
    if !nn.is_finite() || nn <= 0. {
        return Ok(None);
    }
    let normal = n.map(|x| x / nn);
    let offset = dot3(normal, o);
    for row in &surface.control_points {
        for corner in row {
            let p = point3(corner)?;
            if (dot3(normal, p) - offset).abs() > 1e-9 {
                return Ok(None);
            }
        }
    }
    Ok(Some((normal, offset, u_dir, v_dir)))
}

pub(super) fn invert_uv(
    origin: [f64; 3],
    u_dir: [f64; 3],
    v_dir: [f64; 3],
    domain: [[f64; 2]; 2],
    point: [f64; 3],
) -> Result<[f64; 2]> {
    let d = [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ];
    let guu = dot3(u_dir, u_dir);
    let guv = dot3(u_dir, v_dir);
    let gvv = dot3(v_dir, v_dir);
    let det = guu * gvv - guv * guv;
    check(det.abs() > 0., "Degenerate planar frame")?;
    let ru = dot3(d, u_dir);
    let rv = dot3(d, v_dir);
    let su = (gvv * ru - guv * rv) / det;
    let sv = (-guv * ru + guu * rv) / det;
    Ok([
        domain[0][0] + su * (domain[0][1] - domain[0][0]),
        domain[1][0] + sv * (domain[1][1] - domain[1][0]),
    ])
}

pub(super) fn surface_domain(surface: &Surface) -> [[f64; 2]; 2] {
    [
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.knots_u.len() - surface.degree_u - 1],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.knots_v.len() - surface.degree_v - 1],
        ],
    ]
}

pub(super) fn ss_contact(
    first: &Surface,
    second: &Surface,
    uv: [f64; 2],
    st: [f64; 2],
    floor: f64,
) -> Result<ContactClass> {
    // A small normal cross product proves neither odd nor even material
    // behavior. Without signed side intervals this remains higher-order and
    // is reported unresolved by the terminal-cell admission below.
    Ok(
        crate::intersection::surface_contact_class::classify_surface_contact(
            first,
            uv,
            second,
            st,
            floor,
            TRANSVERSE_SINE,
            None,
        )?
        .class,
    )
}

pub(super) fn refine_seed(
    first: &Surface,
    second: &Surface,
    uv: [f64; 2],
    st: [f64; 2],
    uv_box: [f64; 4],
    st_box: [f64; 4],
    floor: f64,
) -> Result<Option<SeedRefinement>> {
    let (mut u, mut v, mut s, mut t) = (uv[0], uv[1], st[0], st[1]);
    // Unified guard backing the fixed 16-step Newton polish (item 1065).
    let mut guard = Budget::with_iterations(16)?.guard("ssi_seed_newton");
    for _ in 0..16 {
        guard.tick()?;
        let ja = first.evaluate(u, v)?;
        let jb = second.evaluate(s, t)?;
        let Some((dua, dva)) = ja.first_derivatives() else {
            return Ok(None);
        };
        let Some((dub, dvb)) = jb.first_derivatives() else {
            return Ok(None);
        };
        let r = [
            ja.point[0] - jb.point[0],
            ja.point[1] - jb.point[1],
            ja.point[2] - jb.point[2],
        ];
        // Underdetermined 3×4 least-squares system. Choose the best-conditioned
        // independent triple instead of assuming (du,dv,ds) is independent;
        // that assumption fails even for two perpendicular planes.
        let cols = [dua, dva, dub.map(|x| -x), dvb.map(|x| -x)];
        let mut use_cols = [0_usize, 1, 2];
        let mut ata = [[0.; 3]; 3];
        let mut det = 0_f64;
        for omitted in 0..4 {
            let candidate: Vec<usize> = (0..4).filter(|index| *index != omitted).collect();
            let mut gram = [[0.; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                    gram[i][j] = dot3(cols[candidate[i]], cols[candidate[j]]);
                }
            }
            let candidate_det = gram[0][0] * (gram[1][1] * gram[2][2] - gram[1][2] * gram[2][1])
                - gram[0][1] * (gram[1][0] * gram[2][2] - gram[1][2] * gram[2][0])
                + gram[0][2] * (gram[1][0] * gram[2][1] - gram[1][1] * gram[2][0]);
            if candidate_det.abs() > det.abs() {
                det = candidate_det;
                ata = gram;
                use_cols = [candidate[0], candidate[1], candidate[2]];
            }
        }
        if !det.is_finite() || det.abs() <= 64. * f64::EPSILON {
            return Ok(None);
        }
        let atb: [f64; 3] = std::array::from_fn(|i| dot3(cols[use_cols[i]], r));
        let mut delta = [0.; 3];
        for col in 0..3 {
            let mut m = ata;
            for row in 0..3 {
                m[row][col] = atb[row];
            }
            let d = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
            delta[col] = d / det;
        }
        let mut step = [0.; 4];
        for i in 0..3 {
            step[use_cols[i]] = delta[i];
        }
        u -= step[0];
        v -= step[1];
        s -= step[2];
        t -= step[3];
        if !(uv_box[0] <= u
            && u <= uv_box[1]
            && uv_box[2] <= v
            && v <= uv_box[3]
            && st_box[0] <= s
            && s <= st_box[1]
            && st_box[2] <= t
            && t <= st_box[3])
        {
            return Ok(None);
        }
        if delta.iter().copied().fold(0_f64, f64::max) <= floor {
            break;
        }
    }
    let ja = first.evaluate(u, v)?;
    let jb = second.evaluate(s, t)?;
    let pa = point3(&ja.point)?;
    let pb = point3(&jb.point)?;
    let residual = distance(&pa, &pb);
    if residual > floor {
        return Ok(None);
    }
    let contact = ss_contact(first, second, [u, v], [s, t], floor)?;
    let point = std::array::from_fn(|i| (pa[i] + pb[i]) * 0.5);
    // Result control point must be finite before it enters a branch (1093).
    require_finite_point(&point, "ssi refined point")?;
    Ok(Some(([u, v], [s, t], point, contact)))
}

pub(super) fn near_seed(existing: &[([f64; 2], [f64; 2])], uv: [f64; 2], st: [f64; 2], floor: f64) -> bool {
    existing.iter().any(|(a, b)| {
        (a[0] - uv[0]).abs() <= floor * 8.
            && (a[1] - uv[1]).abs() <= floor * 8.
            && (b[0] - st[0]).abs() <= floor * 8.
            && (b[1] - st[1]).abs() <= floor * 8.
    })
}

pub(super) fn initial_pending(
    first: &Surface,
    second: &Surface,
) -> Result<std::collections::VecDeque<SurfaceCellPending>> {
let cells_a = surface_spans(first)?;
let cells_b = surface_spans(second)?;
check(
    cells_a.len().saturating_mul(cells_b.len()) <= MAX_SPANS,
    "Surface span-pair resource exceeded",
)?;

// Each initial cell is one complete original span. Materialize its
// homogeneous Bernstein hull once (`trim`) and share it across every
// cross-surface cell pair instead of re-trimming per pair on first visit.
let nets_a = cells_a
    .iter()
    .map(|&uv| Ok(std::rc::Rc::new(SsiGrid::from_surface(&first.trim(uv)?))))
    .collect::<Result<Vec<_>>>()?;
let nets_b = cells_b
    .iter()
    .map(|&st| Ok(std::rc::Rc::new(SsiGrid::from_surface(&second.trim(st)?))))
    .collect::<Result<Vec<_>>>()?;
let pending: std::collections::VecDeque<SurfaceCellPending> = cells_a
    .iter()
    .copied()
    .zip(&nets_a)
    .flat_map(|(a, net_a)| {
        cells_b
            .iter()
            .copied()
            .zip(&nets_b)
            .map(move |(b, net_b)| (a, b, Some(net_a.clone()), Some(net_b.clone()), 0_usize))
    })
    .collect();
    Ok(pending)
}

/// Split the largest parameter axis of one pending box and enqueue both halves.
pub(super) fn split_cell(
    pending: &mut std::collections::VecDeque<SurfaceCellPending>,
    uv: [f64; 4],
    st: [f64; 4],
    depth: usize,
    ha: std::rc::Rc<SsiGrid>,
    hb: std::rc::Rc<SsiGrid>,
) {
    // Split the largest of the four axes.
    let widths = [uv[1] - uv[0], uv[3] - uv[2], st[1] - st[0], st[3] - st[2]];
    let axis = widths
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    match axis {
        0 => {
            let mid = (uv[0] + uv[1]) * 0.5;
            let other = std::rc::Rc::clone(&hb);
            let (l, r) = into_grid(ha).split_u();
            pending.push_back((
                [uv[0], mid, uv[2], uv[3]],
                st,
                Some(std::rc::Rc::new(l)),
                Some(other),
                depth + 1,
            ));
            pending.push_back((
                [mid, uv[1], uv[2], uv[3]],
                st,
                Some(std::rc::Rc::new(r)),
                Some(hb),
                depth + 1,
            ));
        }
        1 => {
            let mid = (uv[2] + uv[3]) * 0.5;
            let other = std::rc::Rc::clone(&hb);
            let (l, r) = into_grid(ha).split_v();
            pending.push_back((
                [uv[0], uv[1], uv[2], mid],
                st,
                Some(std::rc::Rc::new(l)),
                Some(other),
                depth + 1,
            ));
            pending.push_back((
                [uv[0], uv[1], mid, uv[3]],
                st,
                Some(std::rc::Rc::new(r)),
                Some(hb),
                depth + 1,
            ));
        }
        2 => {
            let mid = (st[0] + st[1]) * 0.5;
            let other = std::rc::Rc::clone(&ha);
            let (l, r) = into_grid(hb).split_u();
            pending.push_back((
                uv,
                [st[0], mid, st[2], st[3]],
                Some(other),
                Some(std::rc::Rc::new(l)),
                depth + 1,
            ));
            pending.push_back((
                uv,
                [mid, st[1], st[2], st[3]],
                Some(ha),
                Some(std::rc::Rc::new(r)),
                depth + 1,
            ));
        }
        _ => {
            let mid = (st[2] + st[3]) * 0.5;
            let other = std::rc::Rc::clone(&ha);
            let (l, r) = into_grid(hb).split_v();
            pending.push_back((
                uv,
                [st[0], st[1], st[2], mid],
                Some(other),
                Some(std::rc::Rc::new(l)),
                depth + 1,
            ));
            pending.push_back((
                uv,
                [st[0], st[1], mid, st[3]],
                Some(ha),
                Some(std::rc::Rc::new(r)),
                depth + 1,
            ));
        }
    }
}
