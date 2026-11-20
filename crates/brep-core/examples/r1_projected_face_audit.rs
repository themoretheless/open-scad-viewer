//! Replay the XY injectivity inequalities for the saved experimental R1 strip.
use num_rational::BigRational as Q;
use num_traits::{One, Signed, Zero};
use value_codec::Value;

type Check<T> = Result<T, Box<dyn std::error::Error>>;
type Point = [Q; 4]; // X, Y, W for projection, followed by homogeneous Z
type Range = [Q; 2];

fn rational(v: &Value) -> Check<Q> {
    let text = v.as_str().ok_or("expected rational string")?;
    let (a, b) = text.split_once('/').unwrap_or((text, "1"));
    let den = b.parse::<num_bigint::BigInt>()?;
    if den <= 0.into() {
        return Err("invalid denominator".into());
    }
    Ok(Q::new(a.parse()?, den))
}

fn bounds(rows: &[Vec<Point>]) -> [Range; 3] {
    std::array::from_fn(|i| {
        let it = rows.iter().flatten().map(|p| &p[i]);
        [it.clone().min().unwrap().clone(), it.max().unwrap().clone()]
    })
}
fn mul(a: &Range, b: &Range) -> Range {
    let values = a.iter().flat_map(|x| b.iter().map(move |y| x * y));
    [values.clone().min().unwrap(), values.max().unwrap()]
}
fn sub(a: Range, b: Range) -> Range {
    [&a[0] - &b[1], &a[1] - &b[0]]
}
fn difference(a: &Point, b: &Point, scale: &Q) -> Point {
    std::array::from_fn(|i| (&b[i] - &a[i]) * scale)
}
struct ProjectedFace {
    spans: usize,
    start: Vec<Point>,
    end: Vec<Point>,
    floor_clearance: Range,
}

fn same_spatial_boundary(a: &[Point], b: &[Point]) -> bool {
    // A common positive projective scale preserves every rational Bernstein value.
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| (0..4).all(|i| &p[i] * &b[0][2] == &q[i] * &a[0][2]))
}

// Taylor coefficients through second order in the inward transverse parameter.
type Jet = [Q; 3];
fn integer(n: i32) -> Q {
    Q::from_integer(n.into())
}
fn constant(x: Q) -> Jet {
    [x, Q::zero(), Q::zero()]
}
fn interpolate(a: &Jet, b: &Jet, t: &Jet) -> Jet {
    std::array::from_fn(|i| &a[i] + (0..=i).map(|j| &t[j] * (&b[i - j] - &a[i - j])).sum::<Q>())
}
fn apply_rim_height(row: &mut [Point], supports: &[brep_core::Face]) -> Check<()> {
    if row.len() != 7 || row.iter().any(|p| p[2] != row[0][2]) || supports.len() < 2 {
        return Err("expected uniform transverse weights on a sextic boundary".into());
    }
    let w = &row[0][2];
    let mut correction: [Q; 6] = std::array::from_fn(|_| Q::zero());
    for (side, face) in supports[..2].iter().enumerate() {
        let s = &face.surface;
        if (s.degree_u, s.degree_v) != (8, 1)
            || s.knots_u != [vec![-1.; 9], vec![3.; 9]].concat()
            || s.knots_v != [0., 0., 1., 1.]
            || s.periodic_u
            || s.periodic_v
            || s.control_points.len() != 9
        {
            return Err("unsupported rim graph".into());
        }
        let index = |i: usize| if side == 0 { i } else { 6 - i };
        let jet = |d: usize| {
            let [a, b, c] = [0, 1, 2].map(|i| &row[index(i)][d] / w);
            [
                a.clone(),
                integer(6) * (&b - &a),
                integer(15) * (&c - integer(2) * &b + &a),
            ]
        };
        let mut u = jet(0);
        u[0] += Q::one();
        let u = u.map(|x| x / integer(4));
        let sign = if side == 0 { -1 } else { 1 };
        let v = jet(1).map(|x| x * integer(sign));
        let mut heights = Vec::new();
        for (i, pair) in s.control_points.iter().enumerate() {
            if pair.len() != 2 || s.weights.get(i).map(Vec::as_slice) != Some(&[1., 1.]) {
                return Err("invalid graph row".into());
            }
            for (j, p) in pair.iter().enumerate() {
                if p.len() != 3 || p[0] != -1. + 0.5 * i as f64 || p[1] != sign as f64 * j as f64 {
                    return Err("invalid graph chart".into());
                }
            }
            heights.push(interpolate(
                &constant(Q::from_float(pair[0][2]).ok_or("invalid height")?),
                &constant(Q::from_float(pair[1][2]).ok_or("invalid height")?),
                &v,
            ));
        }
        while heights.len() > 1 {
            heights = heights
                .windows(2)
                .map(|p| interpolate(&p[0], &p[1], &u))
                .collect();
        }
        let z = jet(3);
        let [a, b, c]: Jet = std::array::from_fn(|i| &heights[0][i] - &z[i]);
        for (i, val) in [
            a.clone(),
            &a + &b / integer(5),
            a + integer(2) * b / integer(5) + c / integer(10),
        ]
        .into_iter()
        .enumerate()
        {
            correction[if side == 0 { i } else { 5 - i }] = val;
        }
    }
    let w = w.clone();
    for (i, p) in row.iter_mut().enumerate() {
        // Elevate the quintic height correction to the boundary's degree six.
        let left = correction[i.saturating_sub(1)].clone() * integer(i as i32);
        let right = &correction[i.min(5)] * integer(6 - i as i32);
        p[3] += &w * (left + right) / integer(6);
    }
    Ok(())
}

// Integer-scaled Bernstein weights. The omitted common denominator cancels
// in homogeneous evaluation, including at the two endpoints.
fn bernstein(n: usize, at: &Q, complement: &Q) -> Vec<Q> {
    let mut choose = Q::one();
    (0..=n)
        .map(|i| {
            let weight = &choose * at.pow(i as i32) * complement.pow((n - i) as i32);
            choose *= Q::new((n - i).into(), (i + 1).into());
            weight
        })
        .collect()
}
fn central_contacts(net: &[Vec<Point>], model: &brep_core::Model) -> Check<()> {
    for (side, edge) in [20, 27].into_iter().enumerate() {
        let face = &model.faces[side];
        let coedge = model.loops[face.outer]
            .coedges
            .iter()
            .find(|c| c.edge == edge)
            .ok_or("missing central contact")?;
        let c = &coedge.pcurve;
        if coedge.reversed
            || c.periodic
            || c.degree != 6
            || c.knots != [vec![0.; 7], vec![1.; 7]].concat()
            || net.len() != 55
            || net[0].len() != 7
        {
            return Err("unsupported central contact clock".into());
        }
        let uv = c
            .control_points
            .iter()
            .zip(&c.weights)
            .map(|(p, w)| -> Check<_> {
                let w = Q::from_float(*w).ok_or("invalid weight")?;
                let a = Q::from_float(p[0]).ok_or("invalid U")?;
                let b = Q::from_float(p[1]).ok_or("invalid V")?;
                if a < integer(-1) || a > integer(3) || b <= Q::zero() || b >= Q::one() {
                    return Err("contact outside chart".into());
                }
                Ok([a * &w, b * &w, w])
            })
            .collect::<Check<Vec<_>>>()?;
        // The degree-6 UV curve composed with a tensor graph of bidegree
        // (8,1) has homogeneous degree <=54. Cross-products with the
        // degree-54 panel rim vanish identically if zero at 109 nodes.
        for j in 0..=108 {
            let t = integer(j);
            let rest = integer(108 - j);
            let basis = bernstein(6, &t, &rest);
            let [u, v, w]: [Q; 3] =
                std::array::from_fn(|d| uv.iter().zip(&basis).map(|(p, h)| &p[d] * h).sum());
            let normalized = (&u + &w) / integer(4);
            let along = bernstein(8, &normalized, &(&w - &normalized));
            let mut z = Q::zero();
            for (h, pair) in along.iter().zip(&face.surface.control_points) {
                let a = Q::from_float(pair[0][2]).ok_or("invalid support height")?;
                let b = Q::from_float(pair[1][2]).ok_or("invalid support height")?;
                z += h * (a * (&w - &v) + b * &v);
            }
            let wb = bernstein(54, &t, &rest);
            let p: Point = std::array::from_fn(|d| {
                net.iter().zip(&wb).map(|(r, h)| &r[6 * side][d] * h).sum()
            });
            let y = if side == 0 { -v } else { v };
            if &p[0] * &w != &p[2] * u || &p[1] * &w != &p[2] * y || &p[3] * w.pow(9) != &p[2] * z {
                return Err(
                    format!("central spatial contact mismatch on edge {edge} at {j}/108").into(),
                );
            }
        }
    }
    Ok(())
}

// Bound the six quintic correction ordinates for all longitudinal stations.
// Uniform transverse weights make each transverse jet a convex combination
// of row jets, all with the same normalized longitudinal coefficients.
fn corrected_floor_range(net: &[Vec<Point>], model: &brep_core::Model) -> Check<Range> {
    let mut correction = Q::zero();
    let mut base_z = Vec::new();
    for row in net {
        if row.len() != 7 || row.iter().any(|p| p[2] != row[0][2]) {
            return Err("rim weight chart unsupported".into());
        }
        base_z.extend(row.iter().map(|p| &p[3] / &p[2]));
    }
    for side in 0..2 {
        let graph = &model.faces[side].surface;
        let z: Vec<Vec<Q>> = graph
            .control_points
            .iter()
            .map(|row| {
                row.iter()
                    .map(|p| Q::from_float(p[2]).ok_or("invalid height"))
                    .collect()
            })
            .collect::<Result<_, _>>()?;
        if z.len() != 9 || z.iter().any(|r| r.len() != 2) {
            return Err("unsupported graph dimensions".into());
        }
        let mut du = Q::zero();
        let mut dv = Q::zero();
        let mut duu = Q::zero();
        let mut duv = Q::zero();
        for row in &z {
            dv = dv.max((&row[1] - &row[0]).abs());
        }
        for r in z.windows(2) {
            for j in 0..2 {
                du = du.max(integer(8) * (&r[1][j] - &r[0][j]).abs());
            }
            duv = duv.max(integer(8) * (&r[1][1] - &r[0][1] - &r[1][0] + &r[0][0]).abs());
        }
        for r in z.windows(3) {
            for j in 0..2 {
                duu = duu.max(integer(56) * (&r[2][j] - integer(2) * &r[1][j] + &r[0][j]).abs());
            }
        }
        let mut first = [Q::zero(), Q::zero(), Q::zero()];
        let mut second = first.clone();
        let mut pos = Q::zero();
        for row in net {
            let at = |i: usize| &row[if side == 0 { i } else { 6 - i }];
            let w = &at(0)[2];
            for (j, d) in [0, 1, 3].into_iter().enumerate() {
                let unit = if j == 0 { integer(4) } else { Q::one() };
                first[j] = first[j]
                    .clone()
                    .max(integer(6) * (&at(1)[d] - &at(0)[d]).abs() / (w * &unit));
                second[j] = second[j].clone().max(
                    integer(15) * (&at(2)[d] - integer(2) * &at(1)[d] + &at(0)[d]).abs()
                        / (w * unit),
                );
            }
            let height = &at(0)[3] / w;
            for v in z.iter().flatten() {
                pos = pos.max((v - &height).abs());
            }
        }
        let b = &du * &first[0] + &dv * &first[1] + &first[2];
        let c = du * &second[0]
            + dv * &second[1]
            + duu * &first[0] * &first[0] / integer(2)
            + duv * &first[0] * &first[1]
            + &second[2];
        correction = correction.max(pos + integer(2) * b / integer(5) + c / integer(10));
    }
    let floor =
        Q::from_float(model.faces[4].surface.control_points[0][0][2]).ok_or("invalid floor")?;
    let lo = base_z.iter().min().unwrap() - &correction - &floor;
    let hi = base_z.iter().max().unwrap() + correction - floor;
    if lo <= Q::zero() {
        return Err("corrected rim floor clearance unproven".into());
    }
    Ok([lo, hi])
}

// Check the entire patch domains, including the two split ends. A local
// Jacobian bound by itself does not identify what part a trimming loop retains.
fn check_strip_domain(model: &brep_core::Model, face: usize, domain: [&Q; 2]) -> Check<()> {
    type Segment = (usize, [f64; 2]);
    let (lo, hi, segments): (f64, f64, &[Segment]) = match face {
        7 => (
            0.,
            0.375,
            &[
                (17, [0., 0.]),
                (30, [0.375, 0.]),
                (24, [0.375, 1.]),
                (23, [0., 1.]),
                (16, [0., 0.5]),
            ],
        ),
        8 => (
            0.,
            1.,
            &[
                (18, [0., 1.]),
                (31, [0., 0.]),
                (25, [1., 0.]),
                (30, [1., 1.]),
            ],
        ),
        9 => (
            0.,
            1.,
            &[
                (19, [0., 1.]),
                (32, [0., 0.]),
                (26, [1., 0.]),
                (31, [1., 1.]),
            ],
        ),
        10 => (
            0.,
            1.,
            &[
                (32, [0., 0.]),
                (27, [1., 0.]),
                (33, [1., 1.]),
                (20, [0., 1.]),
            ],
        ),
        11 => (
            1.625,
            2.,
            &[
                (21, [1.625, 0.]),
                (22, [2., 0.]),
                (29, [2., 0.5]),
                (28, [2., 1.]),
                (33, [1.625, 1.]),
            ],
        ),
        _ => return Err("unexpected strip domain".into()),
    };
    let f = &model.faces[face];
    let wire = &model.loops[f.outer].coedges;
    if !f.holes.is_empty()
        || wire.len() != segments.len()
        || domain != [&Q::from_float(lo).unwrap(), &Q::from_float(hi).unwrap()]
    {
        return Err(format!("incomplete strip domain on face {face}").into());
    }
    for (i, c) in wire.iter().enumerate() {
        let (edge, from) = segments[i];
        let to = segments[(i + 1) % segments.len()].1;
        let pc = &c.pcurve;
        if c.edge != edge
            || pc.periodic
            || pc.degree != 1
            || pc.knots != [0., 0., 1., 1.]
            || pc.weights != [1., 1.]
            || pc.control_points != [from, to]
        {
            return Err(format!(
                "face {face} trim does not traverse chart boundary on edge {edge}"
            )
            .into());
        }
    }
    Ok(())
}

fn inspect(
    face: usize,
    entry: &Value,
    model: &brep_core::Model,
    trims: &[Value],
) -> Check<ProjectedFace> {
    let base = &entry["base"];
    let central = face == 10;
    let kind = if central {
        "rational-bezier"
    } else {
        "graph-rim-hermite"
    };
    if entry["type"].as_str() != Some(kind) {
        return Err("unknown patch".into());
    }
    let field = if central {
        "homogeneousBernstein"
    } else {
        "homogeneousControls"
    };
    let mut net = Vec::new();
    for row in base[field].as_array().ok_or("missing controls")? {
        let mut points = Vec::new();
        for p in row.as_array().ok_or("missing row")? {
            let c = p
                .as_array()
                .filter(|p| p.len() == 4)
                .ok_or("expected XYZW")?;
            let w = rational(&c[3])?;
            if w <= Q::zero() {
                return Err("non-positive weight".into());
            }
            points.push([rational(&c[0])?, rational(&c[1])?, w, rational(&c[2])?]);
        }
        net.push(points);
    }
    if net.len() < 2 || net[0].len() < 2 || net.iter().any(|r| r.len() != net[0].len()) {
        return Err("invalid tensor dimensions".into());
    }
    let (degree, k) = if central {
        let declared = base["degree"].as_array().ok_or("missing degrees")?;
        if declared.len() != 2
            || declared[0].as_u64() != Some((net.len() - 1) as u64)
            || declared[1].as_u64() != Some((net[0].len() - 1) as u64)
        {
            return Err("degree mismatch".into());
        }
        net = (0..net[0].len())
            .map(|j| net.iter().map(|r| r[j].clone()).collect())
            .collect();
        (
            net.len() - 1,
            [vec![Q::zero(); net.len()], vec![Q::one(); net.len()]].concat(),
        )
    } else {
        let knots = base["longitudinalKnots"]
            .as_array()
            .ok_or("missing knots")?
            .iter()
            .map(rational)
            .collect::<Check<Vec<_>>>()?;
        (
            usize::try_from(
                base["longitudinalDegree"]
                    .as_u64()
                    .ok_or("missing degree")?,
            )?,
            knots,
        )
    };
    if degree == 0
        || degree >= net.len()
        || k.len() != net.len() + degree + 1
        || !k.is_sorted()
        || k[degree] >= k[net.len()]
    {
        return Err("invalid knot domain".into());
    }
    check_strip_domain(model, face, [&k[degree], &k[net.len()]])?;
    // Rim corrections change only Z. Positive rational weights put XY inside
    // the convex hull of these dehomogenized control points on every span.
    let half = Q::new(1.into(), 2.into());
    for point in net.iter().flatten() {
        let w = &point[2];
        let margin = w * &half;
        if &point[0] + w < margin
            || integer(3) * w - &point[0] < margin
            || &point[1] + w < margin
            || w - &point[1] < margin
        {
            return Err(format!("half-millimeter wall clearance unproven on face {face}").into());
        }
    }
    // Only the central patch stores its final Z coefficients directly.
    let floor_clearance = if central {
        let floor_z = Q::from_float(model.faces[4].surface.control_points[0][0][2])
            .ok_or("non-finite floor")?;
        let mut heights = net.iter().flatten().map(|p| &p[3] / &p[2] - &floor_z);
        let first = heights.next().ok_or("missing height controls")?;
        let mut range = [first.clone(), first];
        for z in heights {
            if z < range[0] {
                range[0] = z.clone();
            }
            if z > range[1] {
                range[1] = z;
            }
        }
        if range[0] <= Q::zero() {
            return Err("central floor clearance unproven".into());
        }
        range
    } else {
        corrected_floor_range(&net, model)?
    };
    let transverse = Q::from_integer((net[0].len() - 1).into());
    let sign = if matches!(face, 8 | 9) { -1 } else { 1 };
    let mut spans = 0;
    for s in degree..net.len() {
        if k[s] == k[s + 1] {
            continue;
        }
        let active = &net[s - degree..=s];
        let h = bounds(active);
        let mut dt = Vec::new();
        for i in s - degree..s {
            let scale = Q::from_integer(degree.into()) * Q::from_integer(sign.into())
                / (&k[i + degree + 1] - &k[i + 1]);
            dt.push(
                net[i]
                    .iter()
                    .zip(&net[i + 1])
                    .map(|(a, b)| difference(a, b, &scale))
                    .collect(),
            );
        }
        let dr = active
            .iter()
            .map(|row| {
                row.windows(2)
                    .map(|p| difference(&p[0], &p[1], &transverse))
                    .collect()
            })
            .collect::<Vec<_>>();
        let numerator = |d: [Range; 3], i: usize| sub(mul(&d[i], &h[2]), mul(&h[i], &d[2]));
        let t = bounds(&dt);
        let r = bounds(&dr);
        let xt = numerator(t.clone(), 0);
        let yt = numerator(t, 1);
        let xr = numerator(r.clone(), 0);
        let yr = numerator(r, 1);
        if xt[0] <= Q::zero() || sub(mul(&xt, &yr), mul(&xr, &yt))[0] <= Q::zero() {
            return Err(format!("unresolved face {face}, span {s}").into());
        }
        spans += 1;
    }
    if k[..=degree].iter().any(|t| t != &k[degree])
        || k[net.len()..].iter().any(|t| t != &k[net.len()])
        || k.windows(degree + 1)
            .any(|run| run[0] == run[degree] && run[0] > k[degree] && run[0] < k[net.len()])
    {
        return Err("expected a continuous, clamped longitudinal spline".into());
    }
    if central {
        central_contacts(&net, model)?;
    } else {
        let axis = if face == 8 || face == 9 { "V" } else { "U" };
        if base["longitudinalAxis"].as_str() != Some(axis) || net[0].len() != 7 {
            return Err("unsupported strip chart".into());
        }
        for side in 0..2 {
            let edge = 17 + (face - 7) + 7 * side;
            let mut records = trims.iter().filter(|r| {
                r["edge"].as_u64() == Some(edge as u64)
                    && r["supportFace"].as_u64() == Some(side as u64)
            });
            let trim = records.next().ok_or("missing support trim")?;
            if records.next().is_some()
                || trim["neighborFace"].as_u64() != Some(face as u64)
                || trim["degree"].as_u64() != Some(degree as u64)
            {
                return Err(format!("invalid trim ownership or degree on edge {edge}").into());
            }
            let wire = &model.loops[model.faces[side].outer];
            let coedge = wire
                .coedges
                .get(1 + face - 7)
                .ok_or("missing support coedge")?;
            if coedge.edge != edge || coedge.reversed {
                return Err("unexpected support traversal".into());
            }
            let controls = trim["homogeneousUV"]
                .as_array()
                .ok_or("missing UV controls")?;
            let knots = trim["knots"].as_array().ok_or("missing UV knots")?;
            if controls.len() != net.len() || knots.len() != k.len() {
                return Err("invalid trim size".into());
            }
            for (i, t) in knots.iter().enumerate() {
                let expected = if sign > 0 {
                    k[i].clone()
                } else {
                    &k[0] + &k[k.len() - 1] - &k[k.len() - 1 - i]
                };
                if rational(t)? != expected {
                    return Err(format!("trim clock mismatch on edge {edge}").into());
                }
            }
            for (i, uv) in controls.iter().enumerate() {
                let row = &net[if sign > 0 { i } else { net.len() - 1 - i }];
                let point = &row[if side == 0 { 0 } else { row.len() - 1 }];
                let values = uv
                    .as_array()
                    .filter(|v| v.len() == 3)
                    .ok_or("invalid UV pole")?;
                let y = if side == 0 {
                    -&point[1]
                } else {
                    point[1].clone()
                };
                if rational(&values[0])? != point[0]
                    || rational(&values[1])? != y
                    || rational(&values[2])? != point[2]
                    || y <= Q::zero()
                    || y >= point[2]
                {
                    return Err(format!("support trim mismatch on edge {edge}, pole {i}").into());
                }
            }
        }
    }
    let end = net.pop().unwrap();
    let start = net.swap_remove(0);
    let (mut start, mut end) = if sign > 0 { (start, end) } else { (end, start) };
    if !central {
        apply_rim_height(&mut start, &model.faces)?;
        apply_rim_height(&mut end, &model.faces)?;
    }
    Ok(ProjectedFace {
        spans,
        start,
        end,
        floor_clearance,
    })
}
/// Bind the exact curves to the two actual coedge uses in the saved shell.
fn check_edge_bindings(bundle: &Value, model: &brep_core::Model) -> Check<()> {
    let definitions = bundle["edges"]
        .as_object()
        .ok_or("missing edge definitions")?;
    if definitions.len() != 14 || model.shells.len() != 1 {
        return Err("expected one R1 shell and fourteen lifted edges".into());
    }
    let mut interfaces = Vec::new();
    for face in 7..=11 {
        interfaces.push((17 + face - 7, 0, face));
        interfaces.push((24 + face - 7, 1, face));
        if face != 10 {
            let patch = &bundle["surfaces"][face.to_string().as_str()];
            let sources = patch["sourceFaces"]
                .as_array()
                .ok_or("missing rim support roles")?;
            if sources.len() != 2
                || sources[0].as_u64() != Some(0)
                || sources[1].as_u64() != Some(1)
            {
                return Err(format!("incorrect support roles on face {face}").into());
            }
        }
    }
    interfaces.extend([(30, 7, 8), (31, 9, 8), (32, 10, 9), (33, 10, 11)]);
    for (edge, owner, neighbor) in interfaces {
        let record = &bundle["edges"][edge.to_string().as_str()];
        if record["type"].as_str() != Some("surface-pcurve-lift")
            || record["face"].as_u64() != Some(owner as u64)
            || record["edge"].as_u64() != Some(edge as u64)
        {
            return Err(format!("incorrect spatial curve source on edge {edge}").into());
        }
        let mut uses = Vec::new();
        for face_use in &model.shells[0].faces {
            let f = &model.faces[face_use.face];
            for wire in std::iter::once(&f.outer).chain(&f.holes) {
                for coedge in &model.loops[*wire].coedges {
                    if coedge.edge == edge {
                        uses.push((face_use.face, coedge.reversed ^ face_use.reversed));
                    }
                }
            }
        }
        if uses.len() != 2
            || !uses.iter().any(|u| u.0 == owner)
            || !uses.iter().any(|u| u.0 == neighbor)
            || uses[0].1 == uses[1].1
        {
            return Err(format!("incorrect shell incidence on edge {edge}").into());
        }
    }
    Ok(())
}
/// Expected contacts for the rectangular floor, four walls, two roof supports,
/// and five consecutive transition panels in this particular construction.
fn check_face_pair_incidence(model: &brep_core::Model) -> Check<()> {
    use std::collections::BTreeSet;
    let owners = [
        (0, 1),
        (0, 6),
        (0, 2),
        (0, 5),
        (1, 6),
        (1, 3),
        (1, 5),
        (2, 4),
        (2, 6),
        (2, 5),
        (3, 4),
        (3, 6),
        (3, 5),
        (4, 6),
        (4, 5),
        (0, 1),
        (0, 7),
        (0, 7),
        (0, 8),
        (0, 9),
        (0, 10),
        (0, 11),
        (0, 11),
        (1, 7),
        (1, 7),
        (1, 8),
        (1, 9),
        (1, 10),
        (1, 11),
        (1, 11),
        (7, 8),
        (8, 9),
        (9, 10),
        (10, 11),
    ];
    let vertices = |edges: &BTreeSet<usize>| -> BTreeSet<usize> {
        edges
            .iter()
            .flat_map(|&e| model.edges[e].vertices.iter().copied())
            .collect()
    };
    let edges: Vec<BTreeSet<_>> = model
        .faces
        .iter()
        .map(|f| {
            model.loops[f.outer]
                .coedges
                .iter()
                .map(|c| c.edge)
                .collect()
        })
        .collect();
    let mut contacts = 0;
    for (a, left) in edges.iter().enumerate() {
        for (b, right) in edges.iter().enumerate().skip(a + 1) {
            let expected: BTreeSet<_> = owners
                .iter()
                .enumerate()
                .filter_map(|(i, &pair)| (pair == (a, b)).then_some(i))
                .collect();
            let actual: BTreeSet<_> = left.intersection(right).copied().collect();
            let common_vertices: BTreeSet<_> = vertices(left)
                .intersection(&vertices(right))
                .copied()
                .collect();
            if actual != expected || common_vertices != vertices(&expected) {
                return Err(format!(
                    "unexpected edge or vertex incidence between faces {a} and {b}"
                )
                .into());
            }
            contacts += usize::from(!expected.is_empty());
        }
    }
    println!("66 face pairs: {contacts} with expected shared edges, {} topologically disjoint; no isolated shared vertices",66-contacts);
    Ok(())
}

/// Check the orientation anchor and propagate it over the connected shell.
fn check_shell_orientation(model: &brep_core::Model) -> Check<()> {
    let [shell] = model.shells.as_slice() else {
        return Err("expected a single shell".into());
    };
    let [body] = model.bodies.as_slice() else {
        return Err("expected a single body".into());
    };
    if !shell.closed
        || body.outer_shell != 0
        || !body.inner_shells.is_empty()
        || model.faces.len() != 12
        || model.edges.len() != 34
    {
        return Err("unexpected R1 shell structure".into());
    }
    let mut seen = vec![false; model.faces.len()];
    let mut incident = vec![Vec::new(); model.edges.len()];
    for face_use in &shell.faces {
        let index = face_use.face;
        if std::mem::replace(&mut seen[index], true) {
            return Err("duplicate shell face".into());
        }
        let face = &model.faces[index];
        if !face.holes.is_empty() {
            return Err("unexpected inner loop".into());
        }
        for c in &model.loops[face.outer].coedges {
            incident[c.edge].push((index, face_use.reversed ^ c.reversed));
        }
    }
    if !seen.iter().all(|v| *v) {
        return Err("incomplete shell".into());
    }
    let mut neighbors = vec![Vec::new(); seen.len()];
    for (edge, uses) in incident.iter().enumerate() {
        let [(a, da), (b, db)] = uses.as_slice() else {
            return Err(format!("unpaired shell edge {edge}").into());
        };
        if a == b || da == db {
            return Err(format!("inconsistent winding on edge {edge}").into());
        }
        neighbors[*a].push(*b);
        neighbors[*b].push(*a);
    }
    seen.fill(false);
    let mut todo = vec![4];
    while let Some(face) = todo.pop() {
        if !std::mem::replace(&mut seen[face], true) {
            todo.extend_from_slice(&neighbors[face]);
        }
    }
    if !seen.iter().all(|v| *v) {
        return Err("disconnected shell".into());
    }
    let floor = &model.faces[4];
    let s = &floor.surface;
    if !shell.faces.iter().any(|u| u.face == 4 && u.reversed) {
        return Err("bottom normal points inward".into());
    }
    if (s.degree_u, s.degree_v) != (1, 1)
        || s.periodic_u
        || s.periodic_v
        || s.knots_u != [-1., -1., 3., 3.]
        || s.knots_v != [-1., -1., 1., 1.]
        || s.weights != [[1., 1.], [1., 1.]]
        || s.control_points.len() != 2
    {
        return Err("invalid bottom chart".into());
    }
    for (i, x) in [-1., 3.].into_iter().enumerate() {
        if s.control_points[i] != [[x, -1., -4.], [x, 1., -4.]] {
            return Err("invalid bottom plane".into());
        }
    }
    let corners = [[-1., -1.], [3., -1.], [3., 1.], [-1., 1.]];
    let wire = &model.loops[floor.outer].coedges;
    if wire.len() != 4 {
        return Err("invalid bottom wire".into());
    }
    for (i, c) in wire.iter().enumerate() {
        let p = &c.pcurve;
        if p.degree != 1
            || p.periodic
            || p.weights != [1., 1.]
            || p.control_points != [corners[i], corners[(i + 1) % 4]]
        {
            return Err("invalid bottom trim".into());
        }
    }
    Ok(())
}
/// A rational surface with positive weights lies in a coordinate plane when
/// all its control points lie in that plane. Trimming preserves containment.
// For z=h(x,y), normal curvature in any tangent direction is bounded by
// the spectral norm of the planar Hessian. Bernstein derivative coefficients
// bound each entry over the whole chart, including every retained trim.
fn support_curvature_bound(face: &brep_core::Face, sign: f64) -> Check<Q> {
    let s = &face.surface;
    if (s.degree_u, s.degree_v) != (8, 1)
        || s.periodic_u
        || s.periodic_v
        || s.knots_u != [vec![-1.; 9], vec![3.; 9]].concat()
        || s.knots_v != [0., 0., 1., 1.]
        || s.control_points.len() != 9
        || s.weights.len() != 9
    {
        return Err("expected a single degree-(8,1) graph chart".into());
    }
    let mut rows = Vec::new();
    for (i, pair) in s.control_points.iter().enumerate() {
        if pair.len() != 2 || s.weights[i] != [1., 1.] {
            return Err("invalid support graph weights or row length".into());
        }
        for (j, p) in pair.iter().enumerate() {
            if p[0] != -1. + 0.5 * i as f64 || p[1] != sign * j as f64 {
                return Err("nonaffine support projection".into());
            }
        }
        rows.push([
            Q::from_float(pair[0][2]).ok_or("invalid support height")?,
            Q::from_float(pair[1][2]).ok_or("invalid support height")?,
        ]);
    }
    let mut xx = Q::zero();
    for r in rows.windows(3) {
        for j in 0..2 {
            let delta = &r[0][j] - integer(2) * &r[1][j] + &r[2][j];
            xx = xx.max(delta.abs() * integer(56) / integer(16));
        }
    }
    let mut xy = Q::zero();
    for r in rows.windows(2) {
        let delta = (&r[1][1] - &r[1][0]) - (&r[0][1] - &r[0][0]);
        xy = xy.max(delta.abs() * integer(2));
    }
    // h_yy is identically zero. Max absolute row sum bounds the spectral norm.
    Ok(xx + xy)
}

// Validate the retained side of each single-valued rim in its support chart.
fn check_support_wires(model: &brep_core::Model, trims: &[Value]) -> Check<()> {
    let perimeter = [
        [8, 1],
        [8, 0],
        [12, 0],
        [12, 4],
        [-4, 4],
        [-4, 0],
        [0, 0],
        [0, 1],
    ]
    .map(|pt| pt.map(|n| integer(n) / integer(4)));
    for side in 0..2 {
        let face = &model.faces[side];
        let wire = &model.loops[face.outer].coedges;
        if !face.holes.is_empty() || wire.len() != 12 {
            return Err("unexpected support wire layout".into());
        }
        let mut spans = Vec::new();
        for (i, c) in wire.iter().enumerate() {
            let pc = &c.pcurve;
            let uv = if let Some(t) = trims.iter().find(|t| {
                t["edge"].as_u64() == Some(c.edge as u64)
                    && t["supportFace"].as_u64() == Some(side as u64)
            }) {
                t["homogeneousUV"]
                    .as_array()
                    .ok_or("missing trim")?
                    .iter()
                    .map(|pt| -> Check<_> {
                        let w = rational(&pt[2])?;
                        if !w.is_positive() {
                            return Err("invalid trim weight".into());
                        }
                        Ok([rational(&pt[0])? / &w, rational(&pt[1])? / w])
                    })
                    .collect::<Check<Vec<_>>>()?
            } else {
                pc.control_points
                    .iter()
                    .map(|pt| -> Check<_> {
                        Ok([
                            Q::from_float(pt[0]).ok_or("invalid u")?,
                            Q::from_float(pt[1]).ok_or("invalid v")?,
                        ])
                    })
                    .collect::<Check<Vec<_>>>()?
            };
            if (1..=5).contains(&i) {
                if c.edge != 16 + side * 7 + i
                    || uv.iter().any(|p| p[1] <= Q::zero() || p[1] >= Q::one())
                {
                    return Err("contact trim outside support interior".into());
                }
            } else {
                let j = (i + 6) % 12;
                if pc.periodic
                    || pc.degree != 1
                    || pc.weights != [1., 1.]
                    || uv.as_slice() != &perimeter[j..=j + 1]
                {
                    return Err(format!(
                        "unexpected exterior trim on support {side}, edge {}",
                        c.edge
                    )
                    .into());
                }
            }
            spans.push((
                uv.first().ok_or("empty trim")?.clone(),
                uv.last().unwrap().clone(),
            ));
        }
        for (i, span) in spans.iter().enumerate() {
            let next = (i + 1) % spans.len();
            if span.1 != spans[next].0 {
                return Err(format!(
                    "support {side}: UV gap between edges {} and {}",
                    wire[i].edge, wire[next].edge
                )
                .into());
            }
        }
    }
    Ok(())
}

// Each transverse end is one affine sextic split at its midpoint into two
// topological edges. Compare the actual corrected boundary to the edge clocks.
fn check_split_end(face: usize, row: &[Point], model: &brep_core::Model) -> Check<()> {
    let (x, z, edges) = match face {
        7 => (0., 0., [16, 23]),
        11 => (2., 0.4375, [22, 29]),
        _ => return Err("unexpected strip end".into()),
    };
    if row.len() != 7 {
        return Err("expected a sextic end".into());
    }
    let weight = &row[0][2];
    for (i, p) in row.iter().enumerate() {
        let y = integer(i as i32 - 3) / integer(12);
        if !weight.is_positive()
            || &p[2] != weight
            || p[0] != weight * Q::from_float(x).unwrap()
            || p[1] != weight * y
            || p[3] != weight * Q::from_float(z).unwrap()
        {
            return Err(
                format!("corrected face {face} end differs from affine end at pole {i}").into(),
            );
        }
    }
    for (side, edge) in edges.into_iter().enumerate() {
        let support = &model.faces[side];
        let support_use = model.loops[support.outer]
            .coedges
            .iter()
            .find(|c| c.edge == edge)
            .ok_or("missing support use of split end")?;
        let mut support_uv = [[x, 0.], [x, 0.25]];
        if face == 11 {
            support_uv.reverse();
        }
        let sp = &support_use.pcurve;
        if support_use.reversed
            || sp.control_points != support_uv
            || sp.weights != [1., 1.]
            || sp.periodic
            || sp.degree != 1
            || sp.knots != [0., 0., 1., 1.]
        {
            return Err(format!("support {side} has a different split-end clock on {edge}").into());
        }
        // The support height is linear in V. Equality of its two V
        // coefficients at fixed X proves constant height along the entire use.
        let u = (Q::from_float(x).unwrap() + Q::one()) / integer(4);
        let basis = bernstein(8, &u, &(Q::one() - &u));
        for j in 0..2 {
            let height: Q = support
                .surface
                .control_points
                .iter()
                .zip(&basis)
                .map(|(r, b)| b * Q::from_float(r[j][2]).unwrap())
                .sum();
            if height != Q::from_float(z).unwrap() {
                return Err(format!("support height mismatch on split-end edge {edge}").into());
            }
        }
        let c = &model.edges[edge].curve;
        let coedge = model.loops[model.faces[face].outer]
            .coedges
            .iter()
            .find(|c| c.edge == edge)
            .ok_or("missing end coedge")?;
        let pc = &coedge.pcurve;
        let end_y = if side == 0 { -0.25 } else { 0.25 };
        let mut ends = [[x, 0., z], [x, end_y, z]];
        if face == 11 {
            ends.reverse();
        }
        let mut uv = ends.map(|p| [x, 2. * p[1] + 0.5]);
        if coedge.reversed {
            uv.reverse();
        }
        if c.degree != 1
            || c.periodic
            || c.knots != [0., 0., 1., 1.]
            || c.weights != [1., 1.]
            || c.control_points != ends
            || pc.degree != 1
            || pc.periodic
            || pc.knots != [0., 0., 1., 1.]
            || pc.weights != [1., 1.]
            || pc.control_points != uv
        {
            return Err(
                format!("split end trim or 3D edge {edge} does not match face {face}").into(),
            );
        }
    }
    Ok(())
}

fn check_wall_planes(model: &brep_core::Model, bundle: &Value) -> Check<()> {
    let overrides = bundle["surfaces"]
        .as_object()
        .ok_or("missing surface definitions")?;
    if overrides.len() != 5 || !(7..=11).all(|face| overrides.contains_key(&face.to_string())) {
        return Err("unexpected overridden surface".into());
    }
    for face in [2, 3, 5, 6] {
        let f = &model.faces[face];
        let s = &f.surface;
        if !f.holes.is_empty()
            || s.periodic_u
            || s.periodic_v
            || s.degree_v != 1
            || s.weights.iter().any(|row| row.as_slice() != [1., 1.])
        {
            return Err(format!("unsupported wall chart {face}").into());
        }
        let corners = if face < 4 {
            let roof = &model.faces[face - 2].surface;
            if s.degree_u != 8
                || s.knots_u != roof.knots_u
                || s.knots_v != [0., 0., 1., 1.]
                || s.control_points.len() != 9
            {
                return Err(format!("wall {face} chart differs from support").into());
            }
            // With identical Bernstein bases, matching top coefficients proves
            // the entire wall follows the roof. Positive height makes V injective.
            for (wall, top) in s.control_points.iter().zip(&roof.control_points) {
                let p = &top[1];
                if wall.as_slice() != [[p[0], p[1], -4.], [p[0], p[1], p[2]]] || p[2] <= -4. {
                    return Err(format!("wall {face} roof or floor coefficient mismatch").into());
                }
            }
            vec![[-1., 0.], [3., 0.], [3., 1.], [-1., 1.]]
        } else {
            let (x, i) = if face == 5 { (-1., 0) } else { (3., 8) };
            if s.degree_u != 1
                || s.knots_u != [-1., -1., 1., 1.]
                || s.knots_v != [-4., -4., 1., 1.]
                || s.control_points
                    != [
                        vec![[x, -1., -4.], [x, -1., 1.]],
                        vec![[x, 1., -4.], [x, 1., 1.]],
                    ]
            {
                return Err(format!("wall {face} has a nonaffine chart").into());
            }
            let a = &model.faces[0].surface.control_points[i];
            let b = &model.faces[1].surface.control_points[i];
            if a[0] != b[0]
                || [a[1][2], a[0][2], b[1][2]]
                    .iter()
                    .any(|z| *z <= -4. || *z > 1.)
            {
                return Err(format!("wall {face} support junction outside chart").into());
            }
            vec![
                [-1., -4.],
                [1., -4.],
                [1., b[1][2]],
                [0., a[0][2]],
                [-1., a[1][2]],
            ]
        };
        let wire = &model.loops[f.outer].coedges;
        if wire.len() != corners.len() {
            return Err(format!("unexpected wall {face} wire").into());
        }
        for (i, c) in wire.iter().enumerate() {
            let pc = &c.pcurve;
            if pc.periodic
                || pc.degree != 1
                || pc.weights != [1., 1.]
                || pc.knots != [0., 0., 1., 1.]
                || pc.control_points != [corners[i], corners[(i + 1) % corners.len()]]
            {
                return Err(format!("wall {face} trim mismatch on edge {}", c.edge).into());
            }
        }
    }
    Ok(())
}
fn main() -> Check<()> {
    let data = std::fs::read(std::env::args_os().nth(1).ok_or("expected model path")?)?;
    let b: Value = value_codec::from_str(std::str::from_utf8(&data)?)?;
    if b["schema"].as_str() != Some("experimental-exact-r1/1") {
        return Err("unsupported schema".into());
    }
    let mut spans = 0;
    let model: brep_core::Model = value_codec::from_value(b["base"].clone())?;
    model.validate()?;
    for (i, face) in model.faces.iter().take(2).enumerate() {
        let bound = support_curvature_bound(face, if i == 0 { -1. } else { 1. })?;
        if bound > integer(10) {
            return Err(format!("support {i} curvature bound {bound} exceeds 10/mm").into());
        }
        println!("support {i}: absolute principal curvature <= {bound} per mm");
    }
    check_edge_bindings(&b, &model)?;
    check_shell_orientation(&model)?;
    check_face_pair_incidence(&model)?;
    for (side, face) in model.faces[..2].iter().enumerate() {
        // The validated support charts have unit weights and a normalized
        // nonnegative Bernstein basis. Their minimum pole height bounds all trims.
        let min_z = face
            .surface
            .control_points
            .iter()
            .flatten()
            .map(|p| p[2])
            .reduce(f64::min)
            .ok_or("empty support")?;
        let clearance = Q::from_float(min_z).ok_or("invalid support height")? + integer(4);
        if clearance <= Q::zero() {
            return Err(format!("support {side} floor separation unproven").into());
        }
        println!("support {side}: vertical floor separation >= {clearance} mm");
    }
    check_wall_planes(&model, &b)?;
    let trims = b["coedgeTrims"]
        .as_array()
        .filter(|r| r.len() == 8)
        .ok_or("expected eight updated support trims")?;

    check_support_wires(&model, trims)?;
    println!(
        "both retained support wires closed with exact UV joins and verified exterior segments"
    );
    let mut previous: Option<ProjectedFace> = None;
    for face in 7..=11 {
        let patch = inspect(
            face,
            &b["surfaces"][face.to_string().as_str()],
            &model,
            trims,
        )?;
        if let Some(left) = previous.as_ref() {
            if !same_spatial_boundary(&left.end, &patch.start) {
                return Err(format!(
                    "spatial boundary mismatch between faces {} and {face}",
                    face - 1
                )
                .into());
            }
        } else if patch.start.iter().any(|p| !p[0].is_zero()) {
            return Err("strip must start on X=0".into());
        }
        if face == 11 && patch.end.iter().any(|p| p[0] != &p[2] + &p[2]) {
            return Err("strip must end on X=2".into());
        }
        match face {
            7 => check_split_end(face, &patch.start, &model)?,
            11 => check_split_end(face, &patch.end, &model)?,
            _ => {}
        }
        let [lo, hi] = &patch.floor_clearance;
        println!(
            "face {face}: vertical clearance in micrometers [{}, {}]",
            (lo * integer(1000)).floor().to_integer(),
            (hi * integer(1000)).ceil().to_integer()
        );
        spans += patch.spans;
        previous = Some(patch);
    }
    // At fixed transverse r, X increases continuously across all five domains
    // from 0 to 2. Each X therefore selects exactly one longitudinal station.
    // Along this fixed-X slice, dY/dr = det(d(X,Y))/X_t > 0 on each span.
    // Continuity at the matching seams extends strict ordering across spans.
    // Its endpoints are the two verified support trims. The support wires
    // retain the exterior intervals, so their interiors cannot cover the strip.
    println!("XY projection partitions the roof: five strip interiors disjoint from each other and from both retained support interiors");
    use sha2::Digest;
    println!(
        "model={} positive longitudinal X derivative and positive XY Jacobian on {spans} spans; four matching spatial boundaries; eight matching updated support trims; exact 3D contacts on central edges 20 and 27; 14 spatial curve sources bound to opposing shell uses; four exact split-end restrictions at X=0 and X=2; four injective walls trimmed exactly between floor and support roofs; connected shell, 34 oppositely oriented edge pairs, outward rectangular floor; all 20 transition/side-wall pairs separated by at least 0.5 mm",
        sha2::Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    Ok(())
}
