use super::*;

/// Homogeneous plane-UV numerator of the conic (x, y) = num / den.
pub(super) fn conic_num_uv(
    plane: &CanonicalPlane,
    q: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    num: [[f64; 3]; 2],
    den: [f64; 3],
) -> [[f64; 3]; 2] {
    let u2 = plane.u_len * plane.u_len;
    let v2 = plane.v_len * plane.v_len;
    let au = dot(e1, plane.u) / u2;
    let bu = dot(e2, plane.u) / u2;
    let av = dot(e1, plane.v) / v2;
    let bv = dot(e2, plane.v) / v2;
    let u_q = dot(sub(q, plane.origin), plane.u) / u2;
    let v_q = dot(sub(q, plane.origin), plane.v) / v2;
    [
        std::array::from_fn(|i| u_q * den[i] + au * num[0][i] + bu * num[1][i]),
        std::array::from_fn(|i| v_q * den[i] + av * num[0][i] + bv * num[1][i]),
    ]
}

pub(super) struct ConicSectionFrame {
    pub q: [f64; 3],
    pub e1: [f64; 3],
    pub e2: [f64; 3],
    pub g: f64,
    pub s: f64,
    pub d0: f64,
    pub t_apex: f64,
    pub band: f64,
}

/// Finite height, nappe and patch-rectangle half-planes in the plane's
/// (x, y) coordinates (x along the in-plane axis projection e1, y along
/// e2 = normal x e1, origin at the apex projection Q).
pub(super) fn conic_halfplanes(
    plane: &CanonicalPlane,
    cone: &CanonicalCone,
    frame: ConicSectionFrame,
) -> Vec<Halfplane2> {
    let ConicSectionFrame {
        q,
        e1,
        e2,
        g,
        s,
        d0,
        t_apex,
        band,
    } = frame;
    let m = cone.slope;
    let mut hps = vec![
        // Height: 0 <= t_apex + g d0 + s x <= h.
        Halfplane2 {
            normal: [s, 0.],
            offset: cone.height - t_apex - g * d0,
            band,
        },
        Halfplane2 {
            normal: [-s, 0.],
            offset: t_apex + g * d0,
            band,
        },
        // Nappe: m (g d0 + s x) >= 0.
        Halfplane2 {
            normal: [-m * s, 0.],
            offset: m * g * d0,
            band,
        },
    ];
    // Patch rectangle edges, affine in (x, y): u = u_q + x au + y bu.
    let u2 = plane.u_len * plane.u_len;
    let v2 = plane.v_len * plane.v_len;
    let au = dot(e1, plane.u) / u2;
    let bu = dot(e2, plane.u) / u2;
    let av = dot(e1, plane.v) / v2;
    let bv = dot(e2, plane.v) / v2;
    let u_q = dot(sub(q, plane.origin), plane.u) / u2;
    let v_q = dot(sub(q, plane.origin), plane.v) / v2;
    hps.push(Halfplane2 {
        normal: [au, bu],
        offset: 1. - u_q,
        band: band / plane.u_len,
    });
    hps.push(Halfplane2 {
        normal: [-au, -bu],
        offset: u_q,
        band: band / plane.u_len,
    });
    hps.push(Halfplane2 {
        normal: [av, bv],
        offset: 1. - v_q,
        band: band / plane.v_len,
    });
    hps.push(Halfplane2 {
        normal: [-av, -bv],
        offset: v_q,
        band: band / plane.v_len,
    });
    hps
}

/// Homogeneous 3D numerator of Q + x(t) e1 + y(t) e2 with
/// (x, y) = num / den.
pub(super) fn conic_num3(
    q: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    num: [[f64; 3]; 2],
    den: [f64; 3],
) -> [[f64; 3]; 3] {
    std::array::from_fn(|k| {
        [
            q[k] * den[0] + e1[k] * num[0][0] + e2[k] * num[1][0],
            q[k] * den[1] + e1[k] * num[0][1] + e2[k] * num[1][1],
            q[k] * den[2] + e1[k] * num[0][2] + e2[k] * num[1][2],
        ]
    })
}
