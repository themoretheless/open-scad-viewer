//! Faces that a file describes by a profile curve and its motion: along a vector or round an
//! axis. U runs along the profile of an extrusion and round the axis of a revolution.
use super::*;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, TAU};

/// Half the height of an extrusion before its trims are known.
const HEIGHT_MM: f64 = 1e6;

pub(super) enum Motion {
    /// Each profile point moves along this vector, once its length per unit of V.
    Along([f64; 3]),
    /// Each profile point turns round the line through `origin`.
    Round { origin: [f64; 3], axis: [f64; 3] },
}

pub(super) struct Swept {
    pub profile: Curve,
    pub motion: Motion,
}

pub(super) fn is_swept(kind: &str) -> bool {
    matches!(
        kind,
        "SURFACE_OF_LINEAR_EXTRUSION" | "SURFACE_OF_REVOLUTION"
    )
}

/// Knots written with a dozen digits and knot insertion leave the two ends of a closed
/// profile a trace apart, while the face is closed only when they are one point.
fn close_rounded_ends(profile: &mut Curve) {
    let last = profile.control_points.len() - 1;
    let (first, end) = (&profile.control_points[0], &profile.control_points[last]);
    let size = first.iter().fold(1_f64, |size, x| size.max(x.abs()));
    let gap = first
        .iter()
        .zip(end)
        .fold(0_f64, |sum, (x, y)| sum.hypot(x - y));
    let uneven = (profile.weights[last] / profile.weights[0] - 1.).abs();
    if last > profile.degree && gap <= 1e-11 * size && uneven <= 1e-9 {
        profile.control_points[last] = profile.control_points[0].clone();
        profile.weights[last] = profile.weights[0];
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl Swept {
    pub(super) fn read(
        entities: &BTreeMap<usize, Entity>,
        kind: &str,
        args: &[Value],
        scale: f64,
    ) -> Result<Self> {
        let [_, profile, motion] = args else {
            return Err(refuse(format!("{kind} argument count mismatch")));
        };
        let profile = one_ref(profile, "swept profile")?;
        if component(&components(entities, profile)?, "B_SPLINE_CURVE_WITH_KNOTS").is_none() {
            return Err(refuse(format!("{kind} requires a bounded spline profile")));
        }
        let mut profile = curve_v5(entities, profile, 3, scale, true)?;
        if profile.periodic {
            // The same curve with a start and an end, as every other closed face has them.
            let [a, b] = profile.domain();
            profile = profile.trim(a, b)?;
        }
        close_rounded_ends(&mut profile);
        let motion = one_ref(motion, "sweep direction")?;
        let motion = if kind == "SURFACE_OF_LINEAR_EXTRUSION" {
            let v = vector(entities, motion, 3, scale)?;
            Motion::Along([v[0], v[1], v[2]])
        } else {
            let ("AXIS1_PLACEMENT", [_, origin, axis]) = call(entities, motion)? else {
                return Err(refuse("SURFACE_OF_REVOLUTION requires an AXIS1_PLACEMENT"));
            };
            let origin = point3(entities, one_ref(origin, "axis origin")?, scale)?;
            let axis = if matches!(axis, Value::Omitted) {
                [0., 0., 1.]
            } else {
                let d = direction(entities, one_ref(axis, "axis direction")?, 3)?;
                [d[0], d[1], d[2]]
            };
            Motion::Round { origin, axis }
        };
        Ok(Self { profile, motion })
    }

    /// The face as a spline; an extrusion between the two heights.
    pub(super) fn surface(&self, [low, high]: [f64; 2]) -> Result<Surface> {
        let c = &self.profile;
        let poles = c.control_points.iter().map(|p| [p[0], p[1], p[2]]);
        let result = match self.motion {
            Motion::Along(vector) => Surface {
                degree_u: c.degree,
                degree_v: 1,
                knots_u: c.knots.clone(),
                knots_v: vec![low, low, high, high],
                control_points: poles
                    .map(|p| {
                        [low, high]
                            .map(|v| (0..3).map(|k| p[k] + v * vector[k]).collect())
                            .to_vec()
                    })
                    .collect(),
                weights: c.weights.iter().map(|w| vec![*w; 2]).collect(),
                periodic_u: c.periodic,
                periodic_v: false,
            },
            Motion::Round { origin, axis } => {
                // The nine poles of a full circle round each pole of the profile.
                const TURN: [[f64; 2]; 8] = [
                    [1., 0.],
                    [1., 1.],
                    [0., 1.],
                    [-1., 1.],
                    [-1., 0.],
                    [-1., -1.],
                    [0., -1.],
                    [1., -1.],
                ];
                let wheels = poles
                    .map(|p| {
                        let off = std::array::from_fn(|k| p[k] - origin[k]);
                        let height = dot(off, axis);
                        let centre: [f64; 3] =
                            std::array::from_fn(|k| origin[k] + height * axis[k]);
                        let x: [f64; 3] = std::array::from_fn(|k| p[k] - centre[k]);
                        (centre, x, cross(axis, x))
                    })
                    .collect::<Vec<_>>();
                let side = |i: usize| if i % 2 == 1 { FRAC_1_SQRT_2 } else { 1. };
                Surface {
                    degree_u: 2,
                    degree_v: c.degree,
                    knots_u: [0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4]
                        .map(|quarter| {
                            if quarter == 4 {
                                TAU
                            } else {
                                f64::from(quarter) * FRAC_PI_2
                            }
                        })
                        .to_vec(),
                    knots_v: c.knots.clone(),
                    control_points: (0..9)
                        .map(|i| {
                            let [a, b] = TURN[i % 8];
                            wheels
                                .iter()
                                .map(|(centre, x, y)| {
                                    (0..3).map(|k| centre[k] + a * x[k] + b * y[k]).collect()
                                })
                                .collect()
                        })
                        .collect(),
                    weights: (0..9)
                        .map(|i| c.weights.iter().map(|w| w * side(i)).collect())
                        .collect(),
                    periodic_u: false,
                    periodic_v: c.periodic,
                }
            }
        };
        result.validate()?;
        Ok(result)
    }

    pub(super) fn whole(&self) -> Result<Surface> {
        self.surface([-HEIGHT_MM, HEIGHT_MM])
    }

    /// The point with the parameters of the file, the angle in radians.
    pub(super) fn at(&self, [u, v]: [f64; 2]) -> Option<[f64; 3]> {
        let [a, b] = self.profile.domain();
        let on = |t: f64| {
            let slack = 1e-6 * (b - a);
            let t = if self.is_closed() && !(a..=b).contains(&t) {
                a + (t - a).rem_euclid(b - a)
            } else {
                t
            };
            if !((a - slack)..=(b + slack)).contains(&t) {
                return Some([f64::INFINITY; 3]);
            }
            let p = self.profile.evaluate(t.clamp(a, b)).ok()?.point;
            Some([p[0], p[1], p[2]])
        };
        match self.motion {
            Motion::Along(vector) => {
                let p = on(u)?;
                Some(std::array::from_fn(|k| p[k] + v * vector[k]))
            }
            Motion::Round { origin, axis } => {
                let p = on(v)?;
                let off = std::array::from_fn(|k| p[k] - origin[k]);
                let height = dot(off, axis);
                let x: [f64; 3] = std::array::from_fn(|k| off[k] - height * axis[k]);
                let y = cross(axis, x);
                let (sin, cos) = u.sin_cos();
                Some(std::array::from_fn(|k| {
                    origin[k] + height * axis[k] + cos * x[k] + sin * y[k]
                }))
            }
        }
    }

    fn is_closed(&self) -> bool {
        let c = &self.profile;
        let ends = c.domain().map(|t| c.evaluate(t).map(|e| e.point));
        c.periodic
            || matches!(ends, [Ok(p), Ok(q)] if p.iter().zip(&q).fold(0_f64, |s, (x, y)| s.hypot(x - y)) <= 1e-9)
    }

    /// Parameters of the point beside `p`, and the periods they repeat with.
    pub(super) fn place(&self, p: [f64; 3]) -> Option<([f64; 2], [f64; 2])> {
        let [a, b] = self.profile.domain();
        let lap = if self.is_closed() { b - a } else { 0. };
        let point = |t: f64| {
            let q = self.profile.evaluate(t).ok()?.point;
            Some([q[0], q[1], q[2]])
        };
        match self.motion {
            Motion::Along(vector) => {
                let square = dot(vector, vector);
                let height =
                    |q: [f64; 3]| dot(std::array::from_fn(|k| p[k] - q[k]), vector) / square;
                let t = nearest(&self.profile, |q| {
                    let v = height(q);
                    (0..3).fold(0_f64, |sum, k| sum.hypot(p[k] - q[k] - v * vector[k]))
                })?;
                Some(([t, height(point(t)?)], [lap, 0.]))
            }
            Motion::Round { origin, axis } => {
                let split = |q: [f64; 3]| {
                    let off = std::array::from_fn(|k| q[k] - origin[k]);
                    let height = dot(off, axis);
                    let out: [f64; 3] = std::array::from_fn(|k| off[k] - height * axis[k]);
                    (height, out, dot(out, out).sqrt())
                };
                let (height, out, radius) = split(p);
                let t = nearest(&self.profile, |q| {
                    let (h, _, r) = split(q);
                    (h - height).hypot(r - radius)
                })?;
                let (_, start, _) = split(point(t)?);
                let angle = dot(cross(start, out), axis).atan2(dot(start, out));
                Some(([angle, t], [TAU, lap]))
            }
        }
    }
}

/// Parameter of the curve point with the least `miss`.
fn nearest(curve: &Curve, miss: impl Fn([f64; 3]) -> f64) -> Option<f64> {
    let [a, b] = curve.domain();
    let miss = |t: f64| {
        let q = curve.evaluate(t).ok()?.point;
        Some(miss([q[0], q[1], q[2]]))
    };
    let cells = 16 * curve.control_points.len();
    let station = |i: usize| {
        if i == cells {
            b
        } else {
            a + (b - a) * i as f64 / cells as f64
        }
    };
    let mut best = (0, f64::INFINITY);
    for i in 0..=cells {
        let far = miss(station(i))?;
        if far < best.1 {
            best = (i, far);
        }
    }
    // The start of a closed curve is its end, and the point may lie beside either.
    let sides = match best.0 {
        0 => vec![0, cells],
        i if i == cells => vec![cells, 0],
        i => vec![i],
    };
    let mut best = (station(best.0), best.1);
    for i in sides {
        let (mut low, mut high) = (station(i.saturating_sub(1)), station((i + 1).min(cells)));
        for _ in 0..60 {
            let third = (high - low) / 3.;
            if miss(low + third)? <= miss(high - third)? {
                high -= third;
            } else {
                low += third;
            }
        }
        let middle = (low + high) / 2.;
        let far = miss(middle)?;
        if far < best.1 {
            best = (middle, far);
        }
    }
    Some(best.0)
}
