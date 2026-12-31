//! How smoothly the faces of a model meet: at every edge between two faces and
//! at free edges that run beside each other. The numbers are measured at places
//! of the edge and closer around the worst of them; they are no proof for the
//! whole edge.
use crate::direct_edit::{dot, gaps::nearest, norm, sub};
use crate::healing::edge_sew::use_table;
use crate::{Error, Model, Result};
use nurbs_core::analysis::class_a::{Place, surfaces_match};
use nurbs_core::curve::Curve;
use nurbs_core::surface::Axis as SurfaceAxis;
use nurbs_core::surface::{Evaluation, Surface};

type V3 = [f64; 3];

/// Even places of an edge, beside its knots.
const PLACES: usize = 16;
const MAX_KNOTS: usize = 256;
/// Halvings of the step around the worst place.
const CLOSER: usize = 10;
/// Places at which two free edges must run beside each other.
const BESIDE: usize = 4;

#[derive(Clone, Debug)]
pub struct FaceSeam {
    pub faces: [usize; 2],
    /// The same edge twice unless the faces are not sewn together.
    pub edges: [usize; 2],
    /// Largest gap in mm, angle in radians, step of the curvature across the
    /// edge and its part of the larger curvature.
    pub worst: Place,
    /// Where each of them was found.
    pub places: [V3; 4],
    pub length: f64,
    pub line: Vec<V3>,
}

#[derive(Clone, Copy)]
struct Side {
    face: usize,
    edge: usize,
    wire: usize,
    slot: usize,
    /// 1 where the face lies to the left of the pcurve, -1 to the right.
    inner: f64,
    /// Whether the normal of the surface looks into the body.
    reversed: bool,
}

fn unit(d: V3) -> Option<V3> {
    let size = norm(d);
    (size > 1e-15).then(|| d.map(|x| x / size))
}

fn domain(s: &Surface) -> [[f64; 2]; 2] {
    [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ]
}

/// Twice the area that a loop encloses in the parameters, counterclockwise.
fn enclosed(model: &Model, wire: usize) -> Result<f64> {
    let mut points: Vec<[f64; 2]> = Vec::new();
    for coedge in &model.loops[wire].coedges {
        for k in 0..PLACES {
            let part = k as f64 / PLACES as f64;
            let at = coedge.pcurve.evaluate(part_of(&coedge.pcurve, part))?;
            points.push([at.point[0], at.point[1]]);
        }
    }
    let next = points.iter().cycle().skip(1);
    Ok((points.iter().zip(next))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum())
}

/// The piece of a surface between its knots that lies beside a place on the side of `inward`.
/// None where the surface has no knot, so that it is one piece there.
fn piece(surface: &Surface, uv: [f64; 2], inward: [f64; 2]) -> Option<Surface> {
    let range = domain(surface);
    let knots = [&surface.knots_u, &surface.knots_v];
    let mut found: Option<Surface> = None;
    for k in 0..2 {
        let [a, b] = range[k];
        let near = 1e-9 * (b - a);
        let at = (knots[k].iter().copied())
            .find(|x| *x > a + near && *x < b - near && (x - uv[k]).abs() <= near);
        let Some(at) = at.filter(|_| inward[k].abs() > 1e-6) else {
            continue;
        };
        let own = if inward[k] > 0. { [at, b] } else { [a, at] };
        let axis = [SurfaceAxis::U, SurfaceAxis::V][k];
        let whole = found.as_ref().unwrap_or(surface);
        found = Some(whole.edit_axis(axis, |c| c.trim(own[0], own[1])).ok()?);
    }
    found
}

fn part_of(curve: &Curve, part: f64) -> f64 {
    let [a, b] = curve.domain();
    (a + (b - a) * part).clamp(a, b)
}

fn on_edge(curve: &Curve, part: f64) -> Result<(V3, Option<V3>)> {
    let at = curve.evaluate(part_of(curve, part))?;
    let p = [at.point[0], at.point[1], at.point[2]];
    let way = (at.d1).and_then(|d| unit([d[0], d[1], d[2]]));
    Ok((p, way))
}

/// The face at a part of its edge: the pcurve gives the place, which is then
/// moved to the foot of the point of the edge. At a knot the face has the
/// derivatives of its own side, not of the piece beyond the edge.
fn on_face(model: &Model, side: Side, part: f64, p: V3) -> Result<Evaluation> {
    let coedge = &model.loops[side.wire].coedges[side.slot];
    let part = if coedge.reversed { 1. - part } else { part };
    let at = coedge.pcurve.evaluate(part_of(&coedge.pcurve, part))?;
    let surface = &model.faces[side.face].surface;
    let own = at.d1.as_ref().and_then(|d| {
        let size = d[0].hypot(d[1]);
        let inward = [-d[1], d[0]].map(|x| x * side.inner / size);
        (size > 0.).then(|| piece(surface, [at.point[0], at.point[1]], inward))?
    });
    let surface = own.as_ref().unwrap_or(surface);
    let range = domain(surface);
    let mut uv: [f64; 2] = std::array::from_fn(|k| at.point[k].clamp(range[k][0], range[k][1]));
    let mut here = surface.evaluate(uv[0], uv[1])?;
    for _ in 0..4 {
        let Some((u, v)) = here.first_derivatives() else {
            break;
        };
        let off = sub(p, here.point);
        let (e, f, g) = (dot(u, u), dot(u, v), dot(v, v));
        let det = e * g - f * f;
        if det <= 1e-28 {
            break;
        }
        let (a, b) = (dot(off, u), dot(off, v));
        let by = [(g * a - f * b) / det, (e * b - f * a) / det];
        let next = std::array::from_fn(|k| (uv[k] + by[k]).clamp(range[k][0], range[k][1]));
        let there = surface.evaluate(next[0], next[1])?;
        if norm(sub(p, there.point)) >= norm(off) {
            break;
        }
        (uv, here) = (next, there);
    }
    Ok(here)
}

fn place(model: &Model, sides: [Side; 2], part: f64) -> Result<(V3, Place)> {
    let (p, way) = on_edge(&model.edges[sides[0].edge].curve, part)?;
    let own = on_face(model, sides[0], part, p)?;
    let other = if sides[0].edge == sides[1].edge {
        on_face(model, sides[1], part, p)?
    } else {
        let t = nearest(model, sides[1].edge, p)?.1;
        let [a, b] = model.edges[sides[1].edge].curve.domain();
        let part = (t - a) / (b - a);
        let q = on_edge(&model.edges[sides[1].edge].curve, part)?.0;
        on_face(model, sides[1], part, q)?
    };
    // Sheets that are not sewn together may look to any side.
    let turned = (sides[0].edge == sides[1].edge).then_some(sides[0].reversed != sides[1].reversed);
    Ok((p, surfaces_match(&own, &other, way, turned)))
}

fn measure(model: &Model, sides: [Side; 2]) -> Result<FaceSeam> {
    let step = 1. / PLACES as f64;
    let mut parts: Vec<f64> = (0..=PLACES).map(|k| k as f64 * step).collect();
    for side in sides.iter().filter(|s| s.edge == sides[0].edge) {
        let coedge = &model.loops[side.wire].coedges[side.slot];
        let [a, b] = coedge.pcurve.domain();
        let knots = (coedge.pcurve.knots.iter()).map(|k| (k - a) / (b - a));
        parts.extend(knots.map(|t| if coedge.reversed { 1. - t } else { t }));
    }
    let curve = &model.edges[sides[0].edge].curve;
    let [a, b] = curve.domain();
    parts.extend(curve.knots.iter().map(|k| (k - a) / (b - a)));
    parts.retain(|t| (0. ..=1.).contains(t));
    parts.sort_by(f64::total_cmp);
    parts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    parts.truncate(PLACES + MAX_KNOTS);
    let mut found = Vec::with_capacity(parts.len());
    for &t in &parts {
        let (p, values) = place(model, sides, t)?;
        found.push((t, p, values));
    }
    let line: Vec<V3> = found.iter().map(|f| f.1).collect();
    let mut worst = [0.; 4];
    let mut places = [line[0]; 4];
    for kind in 0..4 {
        let top = (found.iter()).max_by(|a, b| a.2[kind].total_cmp(&b.2[kind]));
        let Some(&(mut t, p, values)) = top else {
            continue;
        };
        (worst[kind], places[kind]) = (values[kind], p);
        let mut reach = step;
        for _ in 0..CLOSER {
            reach /= 2.;
            for next in [t - reach, t + reach] {
                if (0. ..=1.).contains(&next) {
                    let (p, values) = place(model, sides, next)?;
                    if values[kind] > worst[kind] {
                        (worst[kind], places[kind], t) = (values[kind], p, next);
                    }
                }
            }
        }
    }
    let length = (line.windows(2)).map(|w| norm(sub(w[1], w[0]))).sum();
    Ok(FaceSeam {
        faces: sides.map(|s| s.face),
        edges: sides.map(|s| s.edge),
        worst,
        places,
        length,
        line,
    })
}

struct Free {
    side: Side,
    points: Vec<V3>,
    low: V3,
    high: V3,
}

/// Whether the edge `a` runs beside `b` from end to end.
fn beside(model: &Model, a: &Free, b: &Free, reach: f64) -> Result<bool> {
    let clear = |k: usize| a.low[k] - reach > b.high[k] || b.low[k] - reach > a.high[k];
    if (0..3).any(clear) {
        return Ok(false);
    }
    let mut ways = [None; 2];
    for &p in &a.points {
        let (far, t) = nearest(model, b.side.edge, p)?;
        if far > reach {
            return Ok(false);
        }
        ways = [ways[1], Some(t)];
    }
    // An edge that only starts at the other one stays at one place of it.
    Ok(ways[0] != ways[1])
}

/// All seams of a model. Free edges within `reach` of each other count as one;
/// `limit` bounds the number of measured seams and compared pairs.
pub fn face_seams(model: &Model, reach: f64, limit: usize) -> Result<Vec<FaceSeam>> {
    let bad = |message: &str| Error::new("BREP_SEAMS_INPUT", message);
    if !reach.is_finite() || reach < 0. {
        return Err(bad("The reach of a seam must be finite and not negative"));
    }
    let table = use_table(model)?;
    let turns: Vec<f64> = (0..model.loops.len())
        .map(|wire| enclosed(model, wire))
        .collect::<Result<_>>()?;
    let mut work = 0usize;
    let mut spend = || {
        work += 1;
        if work > limit {
            return Err(Error::new(
                "BREP_RESOURCE_LIMIT",
                "The model has more seams than the search may measure",
            ));
        }
        Ok(())
    };
    let mut seams = vec![];
    let mut free = vec![];
    for (edge, uses) in table.iter().enumerate() {
        if model.edges[edge].degenerate {
            continue;
        }
        let side = |k: usize| {
            let (face, wire) = (uses[k].face, uses[k].wire);
            let outer = model.faces[face].outer == wire;
            Side {
                face,
                edge,
                wire,
                slot: uses[k].slot,
                inner: if (turns[wire] > 0.) == outer { 1. } else { -1. },
                reversed: uses[k].face_reversed,
            }
        };
        match uses.len() {
            1 => {
                let curve = &model.edges[edge].curve;
                let points = (0..=BESIDE)
                    .map(|k| Ok(on_edge(curve, k as f64 / BESIDE as f64)?.0))
                    .collect::<Result<Vec<_>>>()?;
                let mut low = [f64::INFINITY; 3];
                let mut high = [f64::NEG_INFINITY; 3];
                for p in &curve.control_points {
                    for k in 0..3 {
                        (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
                    }
                }
                free.push(Free {
                    side: side(0),
                    points,
                    low,
                    high,
                });
            }
            2 if side(0).face != side(1).face => {
                spend()?;
                seams.push(measure(model, [side(0), side(1)])?);
            }
            _ => {}
        }
    }
    for (i, a) in free.iter().enumerate() {
        for b in &free[i + 1..] {
            if a.side.face == b.side.face {
                continue;
            }
            spend()?;
            // The shorter one lies along the longer one.
            let pair = if beside(model, a, b, reach)? {
                Some([a.side, b.side])
            } else if beside(model, b, a, reach)? {
                Some([b.side, a.side])
            } else {
                None
            };
            if let Some(pair) = pair {
                seams.push(measure(model, pair)?);
            }
        }
    }
    Ok(seams)
}
