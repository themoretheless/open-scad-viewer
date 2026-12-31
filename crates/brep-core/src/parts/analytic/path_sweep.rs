//! Exact solid along a path of straight lines and circular arcs.
//!
//! The profile keeps its place in the plane across the path, which turns only
//! as much as the path does. A line gives extruded walls, an arc walls of
//! revolution, so nothing is approximated. Neighbouring parts are divided by
//! the plane of their common section. All other parts are proved apart.
use super::cylinder::{Builder, profile_control_bounds, reversed};
use super::profile_loft::material_wires;
use super::*;
use nurbs_core::curve::Curve;
use nurbs_core::foundation::guards::Budget;
use nurbs_core::surface::Surface;

type V3 = [f64; 3];

const MAX_WALLS: usize = 1_024;
const WORK: usize = 40_000_000;
/// Largest angle between two parts of a smooth path, and of the profile plane from
/// the plane across the path.
const SMOOTH: f64 = 1e-6;
/// Distance of a path from the line or circle it is taken for.
const EXACT: f64 = 1e-8;
/// Largest gap between two curves of a path.
const GAP: f64 = 1e-6;
/// Parts below this many tolerances cannot keep their neighbours apart.
const SHORTEST: f64 = 1e3;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn minus(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn along(a: V3, b: V3, s: f64) -> V3 {
    std::array::from_fn(|k| a[k] + b[k] * s)
}
fn size(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    a.map(|x| x / size(a))
}
fn refused(message: &str) -> Error {
    Error::new("BREP_UNSUPPORTED_SWEEP", message)
}

/// The path is not made of lines and arcs that go smoothly into each other.
fn other_path() -> Error {
    Error::new(
        "BREP_SWEEP_PATH_NOT_ARCS",
        "The path is not made of straight lines and circular arcs that join smoothly",
    )
}

#[derive(Clone, Copy, Debug)]
enum Part {
    Line {
        length: f64,
        along: V3,
    },
    /// A turn about the axis, positive by the right hand.
    Arc {
        centre: V3,
        axis: V3,
        angle: f64,
    },
}

fn turned(v: V3, axis: V3, angle: f64) -> V3 {
    let (sin, cos) = angle.sin_cos();
    let (side, own) = (cross(axis, v), dot(axis, v) * (1. - cos));
    std::array::from_fn(|k| v[k] * cos + side[k] * sin + axis[k] * own)
}

fn spot(p: &[f64]) -> V3 {
    std::array::from_fn(|k| p.get(k).copied().unwrap_or(0.))
}

/// The line or the arc a single span is. A rational curve of degree n that meets a plane
/// and a sphere in more than 2n places lies in them.
fn part_of(span: &Curve) -> Result<Option<Part>> {
    let count = 2 * span.degree + 2;
    let points = (0..=count)
        .map(|i| Ok(spot(&span.evaluate(i as f64 / count as f64)?.point)))
        .collect::<Result<Vec<V3>>>()?;
    let (a, b) = (points[0], points[count]);
    let off = |p: V3, from: V3, d: V3| size(cross(minus(p, from), d));
    let chord = minus(b, a);
    let length = size(chord);
    if length > EXACT {
        let d = chord.map(|x| x / length);
        let ahead = |w: &[V3]| dot(minus(w[1], w[0]), d) > 0.;
        if points.iter().all(|p| off(*p, a, d) <= EXACT) {
            return Ok(points
                .windows(2)
                .all(ahead)
                .then_some(Part::Line { length, along: d }));
        }
    }
    let (u, v) = (minus(points[count / 3], a), minus(points[2 * count / 3], a));
    let normal = cross(u, v);
    let square = dot(normal, normal);
    if square <= 1e-24 {
        return Ok(None);
    }
    let towards = cross(
        std::array::from_fn(|k| dot(u, u) * v[k] - dot(v, v) * u[k]),
        normal,
    );
    // The centre of the circle through three points, seen from the first one.
    let centre = along(a, towards, 1. / (2. * square));
    let (radius, axis) = (size(minus(a, centre)), unit(normal));
    let on = |p: &V3| {
        let d = minus(*p, centre);
        (size(d) - radius).abs() <= EXACT && dot(d, axis).abs() <= EXACT
    };
    if !points.iter().all(on) {
        return Ok(None);
    }
    let mut angle = 0.;
    for w in points.windows(2) {
        let (p, q) = (minus(w[0], centre), minus(w[1], centre));
        let step = dot(cross(p, q), axis).atan2(dot(p, q));
        if step <= 0. {
            return Ok(None);
        }
        angle += step;
    }
    Ok(Some(Part::Arc {
        centre,
        axis,
        angle,
    }))
}

/// Parts of the path; what continues the same line or circle is one part.
fn parts_of(path: &[Curve], tolerance: f64) -> Result<Vec<Part>> {
    if path.len() > MAX_WALLS {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "The path has more than 1024 curves",
        ));
    }
    let mut spans = Vec::new();
    for curve in path {
        spans.extend(single_spans(std::slice::from_ref(curve), 0)?);
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut sizes: Vec<f64> = Vec::new();
    let mut end: Option<V3> = None;
    for span in spans {
        let at = |t: f64| Ok::<_, Error>(spot(&span.evaluate(t)?.point));
        let [from, to] = [at(0.)?, at(1.)?];
        if end.is_some_and(|end| size(minus(from, end)) > GAP) {
            return Err(refused(
                "The curves of the path must follow each other end to end",
            ));
        }
        end = Some(to);
        let next = part_of(&span)?.ok_or_else(other_path)?;
        let (count, length) = (parts.len(), size(minus(to, from)));
        match (parts.last_mut(), next) {
            (
                Some(Part::Line { length, along: d }),
                Part::Line {
                    length: more,
                    along: e,
                },
            ) if size(cross(*d, e)) <= 1e-10 && dot(*d, e) > 0. => *length += more,
            (
                Some(Part::Arc {
                    centre,
                    axis,
                    angle,
                }),
                Part::Arc {
                    centre: c,
                    axis: b,
                    angle: more,
                },
            ) if size(minus(*centre, c)) <= EXACT && size(minus(*axis, b)) <= 1e-10 => {
                *angle += more;
            }
            _ => parts.push(next),
        }
        if parts.len() > count {
            sizes.push(length);
        } else if let Some(last) = sizes.last_mut() {
            *last += length;
        }
    }
    if parts.len() > 1 && sizes.iter().any(|length| *length < SHORTEST * tolerance) {
        return Err(refused("A part of the path is too short for a sweep"));
    }
    // An arc turns at most a quarter at a time.
    let mut out = Vec::new();
    for part in parts {
        match part {
            Part::Line { .. } => out.push(part),
            Part::Arc {
                centre,
                axis,
                angle,
            } => {
                let count = (angle / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.);
                let angle = angle / count;
                out.extend((0..count as usize).map(|_| Part::Arc {
                    centre,
                    axis,
                    angle,
                }));
            }
        }
    }
    Ok(out)
}

/// The plane across the path, with the path along `t`.
#[derive(Clone, Copy)]
struct Station {
    origin: V3,
    x: V3,
    y: V3,
    t: V3,
}

impl Station {
    fn place(&self, p: &[f64]) -> V3 {
        along(along(self.origin, self.x, p[0]), self.y, p[1])
    }

    /// The station at the end of a part that starts here.
    fn after(&self, part: &Part) -> Result<Self> {
        match *part {
            Part::Line { length, along: d } => {
                if size(minus(d, self.t)) > SMOOTH {
                    return Err(other_path());
                }
                let origin = along(self.origin, d, length);
                Ok(Self { origin, ..*self })
            }
            Part::Arc {
                centre,
                axis,
                angle,
            } => {
                let from = minus(self.origin, centre);
                if size(minus(unit(cross(axis, from)), self.t)) > SMOOTH {
                    return Err(other_path());
                }
                Ok(Self {
                    origin: along(centre, turned(from, axis, angle), 1.),
                    x: turned(self.x, axis, angle),
                    y: turned(self.y, axis, angle),
                    t: turned(self.t, axis, angle),
                })
            }
        }
    }
}

/// The profile in the plane across the start of the path.
fn flat(loops: &[Vec<Curve>], start: &Station) -> Result<Vec<Vec<Curve>>> {
    let mut out = loops.to_vec();
    for p in out.iter_mut().flatten().flat_map(|c| &mut c.control_points) {
        let d = minus(spot(p), start.origin);
        if dot(d, start.t).abs() > 1e-6 {
            return Err(refused(
                "The profile must lie in the plane across the start of the path",
            ));
        }
        *p = vec![dot(d, start.x), dot(d, start.y)];
    }
    Ok(out)
}

/// The profile with everything farther than `wall` from its boundary taken out.
fn hollowed(mut loops: Vec<Vec<Curve>>, wall: f64, tolerance: f64) -> Result<Vec<Vec<Curve>>> {
    /// A boundary that is no line or arc is moved this exactly.
    const ACCURACY: f64 = 1e-5;
    if !(wall.is_finite() && wall > 0.) {
        return Err(refused("The wall thickness must be positive"));
    }
    if loops.len() != 1 {
        return Err(refused(
            "A wall needs a profile with one outline; without a wall the holes of the profile stay",
        ));
    }
    for wire in &mut loops {
        crate::bezier_profile::close_ends(wire, tolerance);
    }
    let inner = planar_trim::offset(&loops, -wall, tolerance)
        .or_else(|_| crate::smooth_offset::offset(&loops, -wall, ACCURACY, tolerance));
    let why = match inner {
        Ok(inner) if !inner.is_empty() => {
            loops.extend(inner);
            return Ok(loops);
        }
        Ok(_) => String::new(),
        Err(e) => format!(" ({})", e.message),
    };
    Err(refused(&format!(
        "The profile is too narrow for walls of this thickness{why}"
    )))
}

/// The profile must stay on its side of the axis of every bend.
fn clear_of_axis(wires: &[Vec<Curve>], station: &Station, centre: V3) -> Result<()> {
    const PIECES: usize = 16;
    let out = unit(minus(station.origin, centre));
    for curve in wires.iter().flatten() {
        for i in 0..PIECES {
            let at = |i: usize| i as f64 / PIECES as f64;
            for p in curve.trim(at(i), at(i + 1))?.control_points {
                if dot(minus(station.place(&p), centre), out) <= 1e-6 {
                    return Err(refused(
                        "The profile reaches the centre of a bend; use a larger radius or a smaller profile",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The way of a point along a part, as a curve over 0..1.
fn way(part: &Part, from: V3, to: V3) -> Curve {
    match *part {
        Part::Line { .. } => line(from.to_vec(), to.to_vec()),
        Part::Arc {
            centre,
            axis,
            angle,
        } => {
            let foot = along(centre, axis, dot(minus(from, centre), axis));
            let cos = (angle / 2.).cos();
            let middle = along(foot, turned(minus(from, foot), axis, angle / 2.), 1. / cos);
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: vec![from.to_vec(), middle.to_vec(), to.to_vec()],
                weights: vec![1., cos, 1.],
                periodic: false,
            }
        }
    }
}

fn section(curve: &Curve, station: &Station) -> Curve {
    let points = curve.control_points.iter();
    Curve {
        control_points: points.map(|p| station.place(p).to_vec()).collect(),
        ..curve.clone()
    }
}

/// The wall one span of the profile leaves along a part.
fn swept(curve: &Curve, part: &Part, [from, to]: [&Station; 2]) -> Surface {
    let ways: Vec<Curve> = (curve.control_points.iter())
        .map(|p| way(part, from.place(p), to.place(p)))
        .collect();
    Surface {
        degree_u: curve.degree,
        degree_v: ways[0].degree,
        knots_u: curve.knots.clone(),
        knots_v: ways[0].knots.clone(),
        weights: (ways.iter().zip(&curve.weights))
            .map(|(way, w)| way.weights.iter().map(|x| x * w).collect())
            .collect(),
        control_points: ways.into_iter().map(|way| way.control_points).collect(),
        periodic_u: false,
        periodic_v: false,
    }
}

/// A flat end with the outline and the holes of the profile.
fn cap(b: &mut Builder, wires: &[Vec<Curve>], station: &Station, ring: &[Vec<usize>], start: bool) {
    let (min, max) = profile_control_bounds(&wires[0]);
    let mut loops = Vec::with_capacity(wires.len());
    for (wire, corners) in wires.iter().zip(ring) {
        let mut coedges = Vec::with_capacity(wire.len());
        for (i, curve) in wire.iter().enumerate() {
            let mut pcurve = curve.clone();
            for p in &mut pcurve.control_points {
                *p = (0..2)
                    .map(|k| (p[k] - min[k]) / (max[k] - min[k]))
                    .collect();
            }
            let next = corners[(i + 1) % wire.len()];
            coedges.push(b.coedge(corners[i], next, section(curve, station), pcurve));
        }
        loops.push(b.wire(coedges));
    }
    let corner = |x: f64, y: f64| station.place(&[x, y]).to_vec();
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![corner(min[0], min[1]), corner(min[0], max[1])],
            vec![corner(max[0], min[1]), corner(max[0], max[1])],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let outer = loops.remove(0);
    b.face(surface, outer, loops, start);
}

/// Carry the closed `loops` of a profile, drawn in the plane across the start of the path,
/// along lines and arcs that join smoothly. A path that closes gives a ring. With a `wall`
/// only a layer of this thickness along the boundary of the profile stays.
pub fn path_sweep(
    loops: &[Vec<Curve>],
    path: &[Curve],
    wall: Option<f64>,
    tolerance: f64,
) -> Result<Model> {
    let parts = parts_of(path, tolerance)?;
    let first = path.first().ok_or_else(other_path)?;
    let origin = spot(&first.evaluate(first.domain()[0])?.point);
    let t = match parts[0] {
        Part::Line { along: d, .. } => d,
        Part::Arc { centre, axis, .. } => unit(cross(axis, minus(origin, centre))),
    };
    let least = (0..3)
        .min_by(|&i, &j| t[i].abs().total_cmp(&t[j].abs()))
        .unwrap_or(0);
    let x = unit(cross(std::array::from_fn(|k| f64::from(k == least)), t));
    let y = cross(t, x);
    let mut stations = vec![Station { origin, x, y, t }];
    for part in &parts {
        stations.push(stations[stations.len() - 1].after(part)?);
    }
    let last = stations[parts.len()];
    let closed = size(minus(last.origin, origin)) <= EXACT && size(minus(last.t, t)) <= SMOOTH;
    if closed && size(minus(last.x, x)) > 1e-9 {
        return Err(refused(
            "The profile comes back turned at the end of this closed path",
        ));
    }
    let mut region = flat(loops, &stations[0])?;
    if let Some(wall) = wall {
        region = hollowed(region, wall, tolerance)?;
    }
    let wires = material_wires(&region, tolerance)?;
    let spans: usize = wires.iter().map(Vec::len).sum();
    if spans * parts.len() > MAX_WALLS {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "The sweep would have more than 1024 walls",
        ));
    }
    for (part, station) in parts.iter().zip(&stations) {
        if let Part::Arc { centre, .. } = part {
            clear_of_axis(&wires, station, *centre)?;
        }
    }
    let mut b = Builder::new();
    b.model.0.tolerance_mm = tolerance;
    let count = parts.len();
    let mut rings: Vec<Vec<Vec<usize>>> = Vec::with_capacity(count + 1);
    for station in &stations[..count + usize::from(!closed)] {
        let mut corner = |curve: &Curve| {
            let point = station.place(&curve.control_points[0]);
            b.model.0.vertices.push(Vertex { point });
            b.model.0.vertices.len() - 1
        };
        rings.push(
            (wires.iter())
                .map(|w| w.iter().map(&mut corner).collect())
                .collect(),
        );
    }
    let mut shells = vec![Vec::new(); wires.len()];
    let mut place = Vec::new();
    for (s, part) in parts.iter().enumerate() {
        // The last section of a ring is the first one.
        let e = if closed && s + 1 == count { 0 } else { s + 1 };
        let ends = [&stations[s], &stations[e]];
        for (w, wire) in wires.iter().enumerate() {
            for (i, curve) in wire.iter().enumerate() {
                let j = (i + 1) % wire.len();
                let [from, to] = [&rings[s][w], &rings[e][w]];
                let corner = |p: usize| b.model.0.vertices[p].point;
                let up = |k: usize| way(part, corner(from[k]), corner(to[k]));
                let curves = [
                    section(curve, ends[0]),
                    up(j),
                    reversed(section(curve, ends[1])),
                    reversed(up(i)),
                ];
                shells[w].push(b.faces.len());
                place.push(s + 1);
                b.rectangular_patch(
                    swept(curve, part, ends),
                    [from[i], from[j], to[j], to[i]],
                    curves,
                );
            }
        }
    }
    if !closed {
        cap(&mut b, &wires, &stations[0], &rings[0], true);
        cap(&mut b, &wires, &last, &rings[count], false);
        place.extend([0, count + 1]);
    }
    let Builder {
        mut model, faces, ..
    } = b;
    let shell = |uses: Vec<FaceUse>| Shell {
        faces: uses,
        closed: true,
    };
    model.0.shells = if closed {
        (shells.iter())
            .map(|own| shell(own.iter().map(|f| faces[*f].clone()).collect()))
            .collect()
    } else {
        vec![shell(faces)]
    };
    model.0.bodies.push(Body {
        outer_shell: 0,
        inner_shells: (1..model.0.shells.len()).collect(),
    });
    model.rebuild_topology_ids();
    model.validate()?;
    let beside = |a: usize, b: usize| a.abs_diff(b) <= 1 || closed && a.abs_diff(b) == count - 1;
    let far = (0..place.len())
        .flat_map(|f| (0..f).map(move |g| [g, f]))
        .filter(|[g, f]| !beside(place[*g], place[*f]));
    let mut guard = Budget::with_iterations(WORK)?.guard("path-sweep");
    if crate::boolean::trimmed_boolean::edge_finish::first_contact(&model, far, &mut guard)?
        .is_some()
    {
        return Err(refused(
            "The body would touch or cross itself where parts of the path come close to each other",
        ));
    }
    Ok(model)
}
