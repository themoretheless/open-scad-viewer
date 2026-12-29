//! Where the material of two sewn solids lies: apart, one inside the other or overlapping.
//!
//! The faces of an imported body meet along its edges within a tolerance only, so no
//! closed surface is given exactly. Every way to close the gaps stays near the edges
//! though, and a ray that keeps away from them counts the same crossings for each.
//! Whether a body cuts through itself is not examined; inside means an odd count.
use crate::{Error, Model, Result, face_domain::FaceDomain, ray_parity};
use nurbs_core::curve::Curve;
use nurbs_core::numerics::progress::Stage;
use nurbs_core::trim_domain::Location;

type V3 = [f64; 3];

/// What whoever watches the measurement is told.
const STAGE: &str = "distance";
/// The gap at an edge stays within this many tolerances of the edge curve: one to each
/// lifted boundary, one to a vertex on both sides, one to spare.
const REACH: f64 = 4.;
const TOLERANCE_UV: f64 = 1e-8;
const AGREEMENT_CELLS: usize = 1_000_000;
const DIRECTIONS: [V3; 6] = [
    [1., 0.317, 0.173],
    [-0.219, 1., 0.413],
    [0.271, -0.193, 1.],
    [-1., 0.287, -0.361],
    [0.157, -1., 0.229],
    [-0.343, 0.139, -1.],
];
/// Points of each body that are tried against the other one.
const TRIES: usize = 400;
/// Halvings of a curve near a ray.
const DEPTH: usize = 40;

#[derive(Clone, Copy)]
pub struct Limits {
    pub cells: usize,
    pub domain_cells: usize,
}

/// A point of a face of one body inside the material of the other one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inner {
    /// The body that the face belongs to: 0 or 1.
    pub side: usize,
    pub face: usize,
    pub point: V3,
}

#[derive(Debug)]
pub struct Report {
    /// How far from an edge the boundary of each body is not known; none where the edges
    /// are not proven to follow the faces.
    pub reach_mm: Option<[f64; 2]>,
    /// Whether the bodies share material.
    pub overlap: Option<bool>,
    pub inner: Option<Inner>,
    pub cells: usize,
    pub domain_cells: usize,
}

struct Sewn<'a> {
    model: &'a Model,
    reach: f64,
    low: V3,
    high: V3,
    domains: Vec<FaceDomain>,
}

/// How far from its edges the boundary of a model is not known: the first of a few gaps
/// that every edge is proven to keep along its faces.
fn reach(model: &Model) -> Result<Option<f64>> {
    let own = model.1.local_tolerances_mm.values();
    let own = own.fold(model.tolerance_mm, |far, &t| far.max(t));
    let wider = [1e-3, 1e-2].into_iter().filter(|&t| t > own);
    for gap in std::iter::once(own).chain(wider) {
        let mut loose = model.clone();
        loose.tolerance_mm = gap;
        match loose.validate_continuous(AGREEMENT_CELLS) {
            Ok(_) => return Ok(Some(REACH * gap)),
            Err(e) if e.code.starts_with("BREP_GEOMETRY") => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

fn sewn(model: &Model) -> Result<Option<Sewn<'_>>> {
    if model.shells.is_empty() || model.shells.iter().any(|s| !s.closed) {
        return Ok(None);
    }
    let Some(reach) = reach(model)? else {
        return Ok(None);
    };
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let points = (model.faces.iter()).flat_map(|f| f.surface.control_points.iter().flatten());
    for p in points {
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let domains = (0..model.faces.len())
        .map(|f| FaceDomain::new(model, f, TOLERANCE_UV))
        .collect::<Result<_>>()?;
    Ok(Some(Sewn {
        model,
        reach,
        low,
        high,
        domains,
    }))
}

fn less(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| a[k] - b[k])
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether a curve stays further than `reach` from the ray. Weights are positive, so the
/// curve lies in the hull of its control points.
fn clear_of(curve: &Curve, from: V3, along: V3, reach: f64, depth: usize) -> Result<bool> {
    let points = || curve.control_points.iter().map(|p| [p[0], p[1], p[2]]);
    let count = curve.control_points.len() as f64;
    let sum = points().fold([0.; 3], |s, p| std::array::from_fn(|k| s[k] + p[k]));
    let middle = sum.map(|x| x / count);
    let radius = (points().map(|p| less(p, middle)))
        .map(|d| dot(d, d).sqrt())
        .fold(0., f64::max);
    let to = less(middle, from);
    let t = (dot(to, along) / dot(along, along)).max(0.);
    let off = less(to, along.map(|x| t * x));
    let size = to.iter().fold(1f64, |s, x| s.max(x.abs()));
    // Rounding in the lines above is far below this share of the coordinates.
    let gap = dot(off, off).sqrt() - radius - 1e-12 * size;
    if gap > reach {
        return Ok(true);
    }
    // The curve comes too near for certain, or halving no longer helps.
    if depth == 0 || dot(off, off).sqrt() + radius < reach {
        return Ok(false);
    }
    let [a, b] = curve.domain();
    let half = 0.5 * (a + b);
    if !(a < half && half < b) {
        return Ok(false);
    }
    Ok(
        clear_of(&curve.trim(a, half)?, from, along, reach, depth - 1)?
            && clear_of(&curve.trim(half, b)?, from, along, reach, depth - 1)?,
    )
}

/// The work that is left.
struct Work {
    left: Limits,
}

impl Work {
    /// Whether a point lies in the material, for every way to close the gaps at the edges.
    fn inside(&mut self, body: &Sewn<'_>, point: V3) -> Result<Option<bool>> {
        let beyond = |k: usize| {
            point[k] < body.low[k] - 2. * body.reach || point[k] > body.high[k] + 2. * body.reach
        };
        if (0..3).any(beyond) {
            return Ok(Some(false));
        }
        for along in DIRECTIONS {
            let mut clear = true;
            for edge in body.model.edges.iter().filter(|e| !e.degenerate) {
                if !clear_of(&edge.curve, point, along, body.reach, DEPTH)? {
                    clear = false;
                    break;
                }
            }
            // A pole is a vertex without a gap, but the ray must not run through it.
            if !clear {
                continue;
            }
            if self.left.cells == 0 || self.left.domain_cells == 0 {
                return Ok(None);
            }
            let surfaces: Vec<_> = body.model.faces.iter().map(|f| &f.surface).collect();
            let found = ray_parity::classify_surface_ray(
                &surfaces,
                point,
                along,
                TOLERANCE_UV,
                self.left.cells.min(1_000_000),
                self.left.domain_cells.min(8_000_000),
                |face, uv, work| {
                    let c = body.domains[face].classify(uv, work)?;
                    Ok((c.location, c.cells))
                },
            )?;
            self.left.cells -= found.cells.min(self.left.cells);
            self.left.domain_cells -= found.domain_cells.min(self.left.domain_cells);
            if found.parity.is_some() {
                return Ok(found.parity);
            }
        }
        Ok(None)
    }
}

/// Points of the faces inside their outlines, those deepest in the box of the other body
/// first.
fn candidates(body: &Sewn<'_>, other: &Sewn<'_>) -> Result<Vec<(usize, V3)>> {
    let mut out = Vec::new();
    for (f, face) in body.model.faces.iter().enumerate() {
        let points = face.surface.control_points.iter().flatten();
        let apart = |k: usize| {
            points.clone().all(|p| p[k] < other.low[k])
                || points.clone().all(|p| p[k] > other.high[k])
        };
        if (0..3).any(apart) {
            continue;
        }
        let domain = &body.domains[f];
        let wires = std::iter::once(face.outer).chain(face.holes.iter().copied());
        let mut box_uv = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for wire in wires {
            for uv in body.model.loop_uv(wire, 8)? {
                for k in 0..2 {
                    box_uv[k] = [box_uv[k][0].min(uv[k]), box_uv[k][1].max(uv[k])];
                }
            }
        }
        for i in 0..5 {
            for j in 0..5 {
                // Off the middle: symmetric parts put their edges there.
                let at = |k: usize, i: usize| {
                    let [a, b] = box_uv[k];
                    a + (b - a) * (0.1 + 0.19 * i as f64 + 0.013 * k as f64)
                };
                let uv = [at(0, i), at(1, j)];
                let Ok(place) = domain.classify(uv.map(|x| [x, x]), 4096) else {
                    continue;
                };
                if place.location != Location::Inside {
                    continue;
                }
                let point = face.surface.evaluate(uv[0], uv[1])?.point;
                let deep = (0..3)
                    .map(|k| (point[k] - other.low[k]).min(other.high[k] - point[k]))
                    .fold(f64::INFINITY, f64::min);
                if deep > 0. {
                    out.push((deep, f, point));
                }
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    // One point of every face comes before the second one of any.
    let mut seen = vec![0usize; body.model.faces.len()];
    let mut ranked: Vec<_> = (out.into_iter())
        .map(|(_, f, point)| {
            seen[f] += 1;
            (seen[f], f, point)
        })
        .collect();
    ranked.sort_by_key(|r| r.0);
    Ok(ranked.into_iter().map(|(_, f, p)| (f, p)).collect())
}

/// A point of an edge of each shell.
fn on_shells(model: &Model) -> Result<Vec<V3>> {
    let mut out = Vec::new();
    for shell in &model.shells {
        let edges = (shell.faces.iter())
            .flat_map(|u| &model.loops[model.faces[u.face].outer].coedges)
            .map(|c| &model.edges[c.edge]);
        let found = edges.clone().find(|e| !e.degenerate);
        let edge = found.or_else(|| edges.clone().next());
        let edge = edge.ok_or_else(|| Error::new("BREP_INVALID_INPUT", "A shell has no edge"))?;
        let [a, b] = edge.curve.domain();
        let p = edge.curve.evaluate(0.5 * (a + b))?.point;
        out.push([p[0], p[1], p[2]]);
    }
    Ok(out)
}

/// `apart_mm` is the proven distance of the faces of the bodies.
pub fn relate(a: &Model, b: &Model, apart_mm: f64, limits: Limits) -> Result<Report> {
    let mut report = Report {
        reach_mm: None,
        overlap: None,
        inner: None,
        cells: 0,
        domain_cells: 0,
    };
    let [Some(a), Some(b)] = [sewn(a)?, sewn(b)?] else {
        return Ok(report);
    };
    report.reach_mm = Some([a.reach, b.reach]);
    let mut work = Work { left: limits };
    let bodies = [&a, &b];
    // Faces and filled gaps of one body keep away from those of the other one, so each
    // shell lies on one side of the other body as a whole.
    if apart_mm > 2. * (a.reach + b.reach) {
        let mut sides = Vec::new();
        for side in 0..2 {
            for point in on_shells(bodies[side].model)? {
                sides.push(work.inside(bodies[1 - side], point)?);
            }
        }
        if sides.contains(&Some(true)) {
            report.overlap = Some(true);
        } else if sides.iter().all(|s| *s == Some(false)) {
            report.overlap = Some(false);
        }
    } else {
        let tries = [candidates(&a, &b)?, candidates(&b, &a)?];
        let mut stage = Stage::new(STAGE, 2 * TRIES);
        'tries: for i in 0..TRIES {
            for side in 0..2 {
                stage.step()?;
                let Some(&(face, point)) = tries[side].get(i) else {
                    continue;
                };
                if work.inside(bodies[1 - side], point)? == Some(true) {
                    report.overlap = Some(true);
                    report.inner = Some(Inner { side, face, point });
                    break 'tries;
                }
            }
        }
    }
    report.cells = limits.cells - work.left.cells;
    report.domain_cells = limits.domain_cells - work.left.domain_cells;
    Ok(report)
}
