//! Whether the curves that a file draws on its faces follow the space curves of its edges.
//! Only then may they be left out and computed again.
use super::*;
use std::f64::consts::TAU;

/// Curves on a face this near to their edge, or as near as the file declares, may be left out.
const APART_MM: f64 = 1e-3;
/// One further away than this belongs to another shape. Writers of parts that came with a coarse
/// tolerance declare a finer one and lie between the two.
const LOOSE_MM: f64 = 1e-2;
/// One between the two is left out only as the last resort, and only as near as this.
pub(super) const SPARED_MM: f64 = 3e-3;
const STATIONS: usize = 32;
/// Curves may leave their edge only just before its ends.
const BESIDE_ENDS: [f64; 2] = [2e-3, 1e-2];
/// Points of a curve on a face between two stations.
const BETWEEN: usize = 3;
const SAMPLES_PER_SPAN: usize = 24;

pub(super) enum Agreement {
    /// All curves on faces were compared.
    Whole,
    /// Some faces or curves have a form that is not compared here.
    Partly,
    /// Some curves miss their edges by more than may be passed over, so the file has to open with
    /// them, at a tolerance that covers it. The worst of them, in words and in millimetres.
    Loose(String, f64),
    /// The first edge that no tolerance can save, in words.
    Broken(String),
}

pub(super) fn agreement(entities: &BTreeMap<usize, Entity>) -> Agreement {
    let all: BTreeSet<usize> = entities.keys().copied().collect();
    let (Ok(scale), Ok(angle)) = (
        length_scale(entities, &all, true),
        chart_units::angle(entities, &all),
    ) else {
        return Agreement::Partly;
    };
    let declared = coarse_uncertainty_mm(entities, &all)
        .ok()
        .flatten()
        .unwrap_or_default();
    let apart_mm = declared.max(APART_MM);
    let loose_mm = apart_mm.max(LOOSE_MM);
    let (mut whole, mut loose) = (true, None::<(f64, usize)>);
    for (&id, entity) in entities {
        if !matches!(&entity.value, Value::Call(kind, _) if kind == "EDGE_CURVE") {
            continue;
        }
        match edge(entities, id, scale, angle, loose_mm) {
            Ok(None) => whole = false,
            Ok(Some(far)) if far.distance > loose_mm => {
                return Agreement::Broken(if far.distance.is_finite() {
                    format!(
                        "a curve on a face runs {:.3e} mm away from its edge #{id}",
                        far.distance
                    )
                } else {
                    format!("a curve of edge #{id} on a face leaves the surface of that face")
                });
            }
            Ok(Some(far)) if far.backwards => {
                return Agreement::Broken(format!("a curve on a face runs against its edge #{id}"));
            }
            Ok(Some(far)) if far.distance > apart_mm => {
                if loose.is_none_or(|(worst, _)| worst < far.distance) {
                    loose = Some((far.distance, id));
                }
            }
            Ok(Some(_)) => {}
            Err(error) => return Agreement::Broken(format!("edge #{id}: {}", error.message)),
        }
    }
    match (loose, whole) {
        (Some((distance, id)), _) => Agreement::Loose(
            format!("a curve on a face runs {distance:.3e} mm away from its edge #{id}"),
            distance,
        ),
        (_, true) => Agreement::Whole,
        _ => Agreement::Partly,
    }
}

/// How badly an edge and its curves on faces agree.
#[derive(Clone, Copy)]
struct Far {
    distance: f64,
    backwards: bool,
}

/// As `call`, with nothing for an entity of several parts.
fn call_any(entities: &BTreeMap<usize, Entity>, id: usize) -> (&str, &[Value]) {
    call(entities, id).unwrap_or(("", &[]))
}

/// Largest distance between an edge and its curves on faces; nothing when it is not known.
fn edge(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    scale: f64,
    angle: f64,
    loose_mm: f64,
) -> Result<Option<Far>> {
    let (
        "EDGE_CURVE",
        [
            _,
            Value::Ref(start),
            Value::Ref(end),
            Value::Ref(geometry),
            sense,
        ],
    ) = call(entities, id)?
    else {
        return Ok(None);
    };
    let ("SURFACE_CURVE" | "SEAM_CURVE", [_, Value::Ref(curve), Value::List(on_faces), ..]) =
        call_any(entities, *geometry)
    else {
        // An edge without curves on faces has nothing to contradict.
        return Ok(Some(Far {
            distance: 0.,
            backwards: false,
        }));
    };
    // The vertices may miss the curve; the curves on faces need not follow them.
    let place = |vertex: usize| -> Result<[f64; 3]> {
        let ("VERTEX_POINT", [_, Value::Ref(at)]) = call(entities, vertex)? else {
            return Err(refuse("EDGE_CURVE vertex is not VERTEX_POINT"));
        };
        let point = point3(entities, *at, scale)?;
        let foot = edge_refit::foot(entities, *curve, scale, point)?;
        let miss = apart(point, foot);
        if miss > edge_refit::REACH_MM {
            return Err(refuse(format!(
                "its vertex #{vertex} is {miss:.3e} mm away from its curve"
            )));
        }
        Ok(foot)
    };
    let known = components(entities, *curve)?.iter().any(|(kind, _)| {
        matches!(
            *kind,
            "LINE" | "CIRCLE" | "ELLIPSE" | "B_SPLINE_CURVE_WITH_KNOTS"
        )
    });
    if !known {
        return Ok(None);
    }
    let sense = boolean(sense, "EDGE_CURVE same_sense")?;
    let (first, last) = (place(*start)?, place(*end)?);
    let world = direct_bounded_curve(
        entities,
        *curve,
        &first,
        &last,
        start == end,
        sense,
        scale,
        edge_refit::REACH_MM,
    )?;
    let [a, b] = world.domain();
    let at = |t: f64| {
        world
            .evaluate(t)
            .map(|p| [p.point[0], p.point[1], p.point[2]])
    };
    let step = (b - a) * 1e-4;
    // The ends are the vertices, which may miss the curve themselves.
    let shares = BESIDE_ENDS
        .into_iter()
        .chain((1..=STATIONS).map(|i| i as f64 / (STATIONS + 1) as f64))
        .chain(BESIDE_ENDS.into_iter().rev().map(|share| 1. - share));
    let mut stations = Vec::with_capacity(STATIONS + 2 * BESIDE_ENDS.len());
    for share in shares {
        let t = a + (b - a) * share;
        let (behind, ahead) = (at(t - step)?, at(t + step)?);
        // A curve on a face runs as the space curve does, not as the edge.
        let heading = if sense {
            between(behind, ahead)
        } else {
            between(ahead, behind)
        };
        stations.push((t, at(t)?, heading));
    }
    let mut worst = Some(Far {
        distance: 0.,
        backwards: false,
    });
    if let [first, second] = on_faces.as_slice()
        && first == second
    {
        return Err(refuse("both sides of a seam are one curve"));
    }
    for on_face in on_faces {
        let ("PCURVE", [_, Value::Ref(surface), Value::Ref(rep)]) =
            call(entities, one_ref(on_face, "SURFACE_CURVE pcurve")?)?
        else {
            return Ok(None);
        };
        let parameter = chart_units::parameter_item(entities, *rep)?;
        let far = Carrier::read(entities, *surface, scale, angle)
            .and_then(|carrier| Some((Trace::read(entities, parameter, &carrier)?, carrier)))
            .and_then(|(trace, carrier)| trace.far(&carrier, &world, &stations));
        // One curve that contradicts is enough, whatever the other is.
        match far {
            Some(far) if far.distance > loose_mm || far.backwards => return Ok(Some(far)),
            Some(far) => {
                worst = worst.map(|w| Far {
                    distance: w.distance.max(far.distance),
                    ..w
                })
            }
            None => worst = None,
        }
    }
    Ok(worst)
}

enum Kind {
    Plane,
    Cylinder(f64),
    Cone(f64, f64),
    Sphere(f64),
    Torus(f64, f64),
}

/// A face surface with the parameters of the file: angles and lengths in its own units.
enum Carrier {
    Analytic {
        kind: Kind,
        frame: [[f64; 3]; 4],
        scale: f64,
        angle: f64,
    },
    Spline(Box<Surface>),
    Swept(Box<swept::Swept>, f64),
}

fn domain(surface: &Surface) -> [(f64, f64); 2] {
    let (u, v) = (&surface.knots_u, &surface.knots_v);
    [
        (u[surface.degree_u], u[surface.control_points.len()]),
        (v[surface.degree_v], v[surface.control_points[0].len()]),
    ]
}

/// A parameter in its domain, up to whole turns of a closed one and to what writers round.
fn within(t: f64, low: f64, high: f64, closed: bool) -> Option<f64> {
    let span = high - low;
    let t = if closed && !(low..=high).contains(&t) {
        low + (t - low).rem_euclid(span)
    } else {
        t
    };
    ((low - 1e-6 * span)..=(high + 1e-6 * span))
        .contains(&t)
        .then(|| t.clamp(low, high))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn between(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
}

fn length(a: [f64; 3]) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    length(between(a, b))
}

impl Carrier {
    fn read(entities: &BTreeMap<usize, Entity>, id: usize, scale: f64, angle: f64) -> Option<Self> {
        let parts = components(entities, id).ok()?;
        if parts
            .iter()
            .any(|(kind, _)| *kind == "B_SPLINE_SURFACE_WITH_KNOTS")
        {
            return read_spline_surface(entities, id, scale, None, true)
                .ok()
                .map(|s| Self::Spline(Box::new(s)));
        }
        let [(name, args)] = parts.as_slice() else {
            return None;
        };
        if swept::is_swept(name) {
            // An angle is written in the unit of the file, a height in the length of the vector.
            let unit = if *name == "SURFACE_OF_REVOLUTION" {
                angle
            } else {
                1.
            };
            let swept = swept::Swept::read(entities, name, args, scale).ok()?;
            return Some(Self::Swept(Box::new(swept), unit));
        }
        let value = |k: usize| args.get(k).and_then(|v| number(v, "surface size").ok());
        let kind = match *name {
            "PLANE" => Kind::Plane,
            "CYLINDRICAL_SURFACE" => Kind::Cylinder(value(2)? * scale),
            "CONICAL_SURFACE" => Kind::Cone(value(2)? * scale, (value(3)? * angle).tan()),
            "SPHERICAL_SURFACE" => Kind::Sphere(value(2)? * scale),
            "TOROIDAL_SURFACE" => Kind::Torus(value(2)? * scale, value(3)? * scale),
            _ => return None,
        };
        let (origin, x, y) = axis2(
            entities,
            one_ref(args.get(1)?, "surface placement").ok()?,
            3,
            scale,
        )
        .ok()?;
        let [origin, x, y] = [origin, x, y].map(|v| [v[0], v[1], v[2]]);
        let z = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        Some(Self::Analytic {
            kind,
            frame: [origin, x, y, z],
            scale,
            angle,
        })
    }

    fn at(&self, [u, v]: [f64; 2]) -> Option<[f64; 3]> {
        match self {
            Self::Swept(swept, unit) => swept.at([u * unit, v]),
            Self::Spline(surface) => {
                let [(low_u, high_u), (low_v, high_v)] = domain(surface);
                let closed = [
                    surface.periodic_u || surface.closed_u(),
                    surface.periodic_v || surface.closed_v(),
                ];
                let inside = [
                    within(u, low_u, high_u, closed[0]),
                    within(v, low_v, high_v, closed[1]),
                ];
                // Nothing of the surface lies there.
                let [Some(u), Some(v)] = inside else {
                    return Some([f64::INFINITY; 3]);
                };
                let p = surface.evaluate(u, v).ok()?.point;
                Some([p[0], p[1], p[2]])
            }
            Self::Analytic {
                kind,
                frame: [origin, x, y, z],
                scale,
                angle,
            } => {
                let around = |r: f64, h: f64| {
                    let (sin, cos) = (u * angle).sin_cos();
                    [r * cos, r * sin, h]
                };
                let local = match *kind {
                    Kind::Plane => [u * scale, v * scale, 0.],
                    Kind::Cylinder(r) => around(r, v * scale),
                    Kind::Cone(r, slope) => around(r + v * scale * slope, v * scale),
                    Kind::Sphere(r) => around(r * (v * angle).cos(), r * (v * angle).sin()),
                    Kind::Torus(big, small) => {
                        around(big + small * (v * angle).cos(), small * (v * angle).sin())
                    }
                };
                Some(std::array::from_fn(|k| {
                    origin[k] + local[0] * x[k] + local[1] * y[k] + local[2] * z[k]
                }))
            }
        }
    }

    /// Parameters of the surface point beside `p`, and the periods they repeat with.
    fn place(&self, p: [f64; 3]) -> Option<([f64; 2], [f64; 2])> {
        if let Self::Swept(swept, unit) = self {
            let ([u, v], [lap_u, lap_v]) = swept.place(p)?;
            return Some(([u / unit, v], [lap_u / unit, lap_v]));
        }
        let Self::Analytic {
            kind,
            frame: [origin, x, y, z],
            scale,
            angle,
        } = self
        else {
            return None;
        };
        let off: [f64; 3] = std::array::from_fn(|k| p[k] - origin[k]);
        let [a, b, c] = [dot(off, *x), dot(off, *y), dot(off, *z)];
        let turn = b.atan2(a) / angle;
        let round = TAU / angle;
        Some(match *kind {
            Kind::Plane => ([a / scale, b / scale], [0.; 2]),
            Kind::Cylinder(_) | Kind::Cone(..) => ([turn, c / scale], [round, 0.]),
            Kind::Sphere(_) => ([turn, c.atan2(a.hypot(b)) / angle], [round, 0.]),
            Kind::Torus(big, _) => ([turn, c.atan2(a.hypot(b) - big) / angle], [round; 2]),
        })
    }
}

/// A curve in the parameters of a surface.
enum Trace {
    Line {
        from: [f64; 2],
        along: [f64; 2],
    },
    Curve {
        curve: Curve,
        samples: Vec<(f64, [f64; 3])>,
    },
}

impl Trace {
    fn read(entities: &BTreeMap<usize, Entity>, id: usize, carrier: &Carrier) -> Option<Self> {
        if let Ok(("LINE", [_, Value::Ref(from), Value::Ref(along)])) = call(entities, id) {
            let from = point(entities, *from, 2, 1.).ok()?;
            let along = vector(entities, *along, 2, 1.).ok()?;
            let (from, along) = ([from[0], from[1]], [along[0], along[1]]);
            return match carrier {
                Carrier::Analytic { .. } | Carrier::Swept(..) => Some(Self::Line { from, along }),
                Carrier::Spline(surface) => {
                    let ends = clipped(from, along, surface)?;
                    let curve = Curve::from_polyline(ends.map(|p| p.to_vec()).to_vec()).ok()?;
                    Self::sampled(curve, carrier)
                }
            };
        }
        Self::sampled(curve_v5(entities, id, 2, 1., true).ok()?, carrier)
    }

    fn sampled(curve: Curve, carrier: &Carrier) -> Option<Self> {
        let [a, b] = curve.domain();
        let count = SAMPLES_PER_SPAN * curve.control_points.len().max(4);
        let samples = (0..=count)
            .map(|i| {
                let t = if i == count {
                    b
                } else {
                    a + (b - a) * i as f64 / count as f64
                };
                Some((t, on(&curve, carrier, t)?))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self::Curve { curve, samples })
    }

    /// How far this curve and the edge run apart. Stations hold the clock, the place and the
    /// heading of the edge.
    fn far(
        &self,
        carrier: &Carrier,
        edge: &Curve,
        stations: &[(f64, [f64; 3], [f64; 3])],
    ) -> Option<Far> {
        let mut far = Far {
            distance: 0.,
            backwards: false,
        };
        let mut before = None;
        for &(clock, p, heading) in stations {
            let (distance, along, t) = self.nearest(carrier, p)?;
            far.distance = far.distance.max(distance);
            far.backwards |= dot(heading, along) < -0.5 * length(heading) * length(along);
            // The other way round: what the curve does between two stations.
            if let (Self::Curve { curve, .. }, Some((clock_before, t_before))) = (self, before) {
                let [a, b] = curve.domain();
                if f64::abs(t - t_before) < 0.25 * (b - a) {
                    for i in 1..=BETWEEN {
                        let share = i as f64 / (BETWEEN + 1) as f64;
                        let q = on(curve, carrier, t_before + share * (t - t_before))?;
                        far.distance = far.distance.max(beside(edge, [clock_before, clock], q)?);
                    }
                }
            }
            before = Some((clock, t));
        }
        Some(far)
    }

    /// Distance of the curve from `p`, where it heads there, and its parameter.
    fn nearest(&self, carrier: &Carrier, p: [f64; 3]) -> Option<(f64, [f64; 3], f64)> {
        match self {
            Self::Line { from, along } => {
                let (at, periods) = carrier.place(p)?;
                let mut best = (f64::INFINITY, 0.);
                let on = |t: f64| carrier.at([from[0] + t * along[0], from[1] + t * along[1]]);
                // Every representative that the line can pass near.
                for turns_u in repeats(at[0], from[0], along[0], periods[0]) {
                    for turns_v in repeats(at[1], from[1], along[1], periods[1]) {
                        let near = [at[0] + turns_u, at[1] + turns_v];
                        // The line is long in one direction only, so the free one decides.
                        for k in 0..2 {
                            if along[k].abs() < 1e-3 * along[1 - k].abs() {
                                continue;
                            }
                            let t = (near[k] - from[k]) / along[k];
                            let distance = apart(on(t)?, p);
                            if distance < best.0 {
                                best = (distance, t);
                            }
                        }
                    }
                }
                let step = 1e-4 / along[0].hypot(along[1]);
                Some((
                    best.0,
                    between(on(best.1 - step)?, on(best.1 + step)?),
                    best.1,
                ))
            }
            Self::Curve { curve, samples } => {
                let (i, _) = samples
                    .iter()
                    .enumerate()
                    .min_by(|a, b| apart(a.1.1, p).total_cmp(&apart(b.1.1, p)))?;
                let miss = |t: f64| on(curve, carrier, t).map(|q| apart(q, p));
                let mut best = (samples[i].0, apart(samples[i].1, p));
                // The start of a closed curve is its end, and the point may lie beside either.
                let last = samples.len() - 1;
                let ends = [
                    i,
                    if i == 0 {
                        last
                    } else if i == last {
                        0
                    } else {
                        i
                    },
                ];
                for &i in &ends[..if ends[0] == ends[1] { 1 } else { 2 }] {
                    let mut low = samples[i.saturating_sub(1)].0;
                    let mut high = samples[(i + 1).min(last)].0;
                    for _ in 0..60 {
                        let third = (high - low) / 3.;
                        if miss(low + third)? < miss(high - third)? {
                            high -= third;
                        } else {
                            low += third;
                        }
                    }
                    let near = (low + high) / 2.;
                    let distance = miss(near)?;
                    if distance < best.1 {
                        best = (near, distance);
                    }
                }
                let (t, distance) = best;
                let [a, b] = curve.domain();
                let step = (b - a) * 1e-5;
                let (behind, ahead) = ((t - step).max(a), (t + step).min(b));
                Some((
                    distance,
                    between(on(curve, carrier, behind)?, on(curve, carrier, ahead)?),
                    t,
                ))
            }
        }
    }
}

/// Distance of a point from the part of an edge around two stations.
fn beside(edge: &Curve, [from, to]: [f64; 2], q: [f64; 3]) -> Option<f64> {
    let [a, b] = edge.domain();
    let miss = |t: f64| {
        let p = edge.evaluate(t).ok()?.point;
        Some(apart([p[0], p[1], p[2]], q))
    };
    let (mut low, mut high) = (
        (from - (to - from) / 2.).max(a),
        (to + (to - from) / 2.).min(b),
    );
    for _ in 0..40 {
        let third = (high - low) / 3.;
        if miss(low + third)? < miss(high - third)? {
            high -= third;
        } else {
            low += third;
        }
    }
    miss((low + high) / 2.)
}

fn on(curve: &Curve, carrier: &Carrier, t: f64) -> Option<[f64; 3]> {
    let p = curve.evaluate(t).ok()?.point;
    carrier.at([p[0], p[1]])
}

/// Whole periods that bring `at` beside a line; a line along this axis runs past all of them.
fn repeats(at: f64, from: f64, along: f64, period: f64) -> Vec<f64> {
    if period == 0. {
        return vec![0.];
    }
    let near = ((from - at) / period).round();
    let reach = if along == 0. { 0 } else { 2 };
    (-reach..=reach)
        .map(|k| (near + f64::from(k)) * period)
        .collect()
}

/// The part of a line inside the domain of a surface.
fn clipped(from: [f64; 2], along: [f64; 2], surface: &Surface) -> Option<[[f64; 2]; 2]> {
    let domain = domain(surface);
    let (mut first, mut last) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..2 {
        if along[k] == 0. {
            continue;
        }
        let ends = [
            (domain[k].0 - from[k]) / along[k],
            (domain[k].1 - from[k]) / along[k],
        ];
        first = first.max(ends[0].min(ends[1]));
        last = last.min(ends[0].max(ends[1]));
    }
    (first < last && first.is_finite() && last.is_finite())
        .then(|| [first, last].map(|t| [from[0] + t * along[0], from[1] + t * along[1]]))
}
