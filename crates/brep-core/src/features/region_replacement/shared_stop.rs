//! Exact polynomial strip and planar termination sharing the original end vertices.
use num_rational::BigRational as Q;
use num_traits::{One, Signed, Zero};

type Point = [Q; 3];

pub struct SharedStop {
    /// Quintic across, quartic along the strip. The inner rim retains its first two jets.
    pub strip: Vec<[Point; 5]>,
    /// Quintic outer boundary and constant pole, linear in the radial parameter.
    pub stop: Vec<[Point; 2]>,
    pub barycentric: Vec<[Q; 2]>,
    /// Whole-curve Euclidean deviation bounded above by the largest control L1 error.
    pub deviation_upper_mm: Q,
}

/// Construct both control nets in one exact coordinate system. The stop
/// boundary clocks follow the strip's increasing U direction.
pub fn exact_shared_stop(
    strip: &nurbs_core::surface::Surface,
    pole: [f64; 3],
    tolerance_mm: f64,
) -> crate::Result<SharedStop> {
    strip.validate()?;
    let fail = |s| crate::Error::new("BREP_SHARED_STOP_UNPROVEN", s);
    if strip.degree_u != 5
        || strip.degree_v != 1
        || strip.periodic_u
        || strip.periodic_v
        || strip.knots_u != [vec![0.; 6], vec![1.; 6]].concat()
        || strip.knots_v != [0., 0., 1., 1.]
        || strip.control_points[0][0].len() != 3
        || !strip.weights.iter().flatten().all(|w| *w == 1.)
        || !pole.iter().all(|x| x.is_finite())
    {
        return Err(fail(
            "Expected a finite pole and a unit polynomial quintic strip",
        ));
    }
    let pole = pole.map(|x| Q::from_float(x).unwrap());
    let point = |i: usize, j: usize| -> Point {
        std::array::from_fn(|k| Q::from_float(strip.control_points[i][j][k]).unwrap())
    };
    let ends = [point(0, 1), point(5, 1)];
    let rays = ends.map(|e| std::array::from_fn::<_, 3, _>(|k| &e[k] - &pole[k]));
    let mut barycentric = Vec::new();
    let mut out = SharedStop {
        strip: Vec::new(),
        stop: Vec::new(),
        barycentric: Vec::new(),
        deviation_upper_mm: Q::zero(),
    };
    let tolerance = Q::from_float(tolerance_mm)
        .filter(|q| q.is_positive())
        .ok_or_else(|| fail("Expected positive finite model tolerance"))?;
    let longest = rays
        .iter()
        .map(|v| v.iter().map(Q::abs).sum::<Q>())
        .max()
        .unwrap();
    if longest.is_zero() {
        return Err(fail("Collapsed stop rays"));
    }
    // Leave half of the tolerance for axial projection. A visible angular
    // separation at the end rays survives rounding of exchanged pcurves.
    let inset = Q::new(1.into(), (1u64 << 26).into())
        .min(&tolerance / (longest * Q::from_integer(4.into())));
    for i in 0..6 {
        let inner = point(i, 0);
        let original = point(i, 1);
        let side = usize::from(i >= 3);
        let ray = &rays[side];
        let axis = (0..3).max_by_key(|&k| ray[k].abs()).unwrap();
        if ray[axis].is_zero() {
            return Err(fail("Coincident stop endpoints and pole"));
        }
        let t = (&original[axis] - &pole[axis]) / &ray[axis];
        let mut uv = [Q::zero(), Q::zero()];
        uv[side] = t;
        // Keep the angular derivative nonzero at both end rays.
        uv[1 - side] = &inset * Q::from_integer(i.min(5 - i).into());
        let boundary: Point =
            std::array::from_fn(|k| &pole[k] + &uv[0] * &rays[0][k] + &uv[1] * &rays[1][k]);
        let error = (0..3).map(|k| (&boundary[k] - &original[k]).abs()).sum();
        out.deviation_upper_mm = out.deviation_upper_mm.max(error);
        let row = std::array::from_fn(|j| {
            if j == 4 {
                boundary.clone()
            } else {
                std::array::from_fn(|k| {
                    &inner[k] + (&original[k] - &inner[k]) * Q::new(j.into(), 4.into())
                })
            }
        });
        out.strip.push(row);
        out.stop.push([boundary, pole.clone()]);
        barycentric.push(uv);
    }
    let independent = (0..3).any(|k| {
        let j = (k + 1) % 3;
        &rays[0][k] * &rays[1][j] != &rays[0][j] * &rays[1][k]
    });
    // Both barycentric coordinates are positive inside the open span.
    // Their Bernstein derivatives have opposite strict signs there.
    if !independent
        || barycentric[0] != [Q::one(), Q::zero()]
        || barycentric[5] != [Q::zero(), Q::one()]
        || !barycentric
            .windows(2)
            .all(|w| w[0][0] > w[1][0] && w[0][1] < w[1][1])
    {
        return Err(fail("Stop rays do not define an ordered planar fan"));
    }
    if out.deviation_upper_mm > tolerance {
        return Err(fail("Shared stop exceeds the modeling tolerance"));
    }
    out.barycentric = barycentric;
    Ok(out)
}
