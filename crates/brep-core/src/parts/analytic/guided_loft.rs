//! Smooth solid through sections that follows guide curves.
//!
//! The wall is one surface around the body, divided at the guides and at the
//! corners of the outlines. It is a cubic spline through a smooth shape, fine
//! enough that all sections and guides lie on it within `GOAL`. Neighbouring
//! faces share their edges exactly.
use super::cylinder::{Builder, profile_control_bounds};
use super::profile_loft::outer_outlines;
use super::*;
use embedded::{Band, Patch};
use matching::{anchors, follow, too_many};
use net::Axis;
use nurbs_core::curve::Curve;
use path::Path;
use shape::Shape;

mod ease;
mod embedded;
mod facing;
mod frame;
mod matching;
mod net;
mod path;
mod shape;
mod way;

type V3 = [f64; 3];

/// Distance from the shape that is good enough, along each direction: for small
/// bodies in millimetres, for larger ones as a part of their size.
const GOAL: f64 = 1e-6;
const GOAL_PART: f64 = 1e-8;
/// How many times that is accepted when the surface would become too fine.
const ACCEPTED: f64 = 10.;
const MOST_CELLS: usize = 24_000;
/// Controls of one face along one direction.
const MOST_CONTROLS: usize = 256;
const MOST_GUIDES: usize = 32;
const LEAST_AROUND: f64 = 24.;
const LEAST_ALONG: f64 = 4.;
/// Places nearer than this part of a turn are one.
const SAME: f64 = 1e-7;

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
fn distance(a: V3, b: V3) -> f64 {
    let d = minus(a, b);
    dot(d, d).sqrt()
}
fn refused(message: &str) -> Error {
    refused_with(message.into())
}
fn refused_with(message: String) -> Error {
    Error::new("BREP_UNSUPPORTED_LOFT", message)
}

pub struct GuidedLoft {
    pub model: Model,
    /// Largest distance of the wall from the sections and the guides.
    pub deviation_mm: f64,
    pub walls: usize,
}

/// How much two neighbouring parts of an axis differ.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Node {
    Smooth,
    Bend,
    Face,
}

/// Increasing places without two that are almost one.
fn sorted(mut places: Vec<(f64, Node)>) -> Vec<(f64, Node)> {
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, Node)> = Vec::with_capacity(places.len());
    for (x, kind) in places {
        match out.last_mut() {
            Some(last) if x - last.0 <= SAME => {
                if kind > last.1 {
                    *last = (x, kind);
                }
            }
            _ => out.push((x, kind)),
        }
    }
    out
}

/// The same with every part between two places divided into a number of cells.
fn divided(places: &[(f64, Node)], counts: impl Fn(usize) -> usize) -> Vec<(f64, Node)> {
    let mut out = vec![places[0]];
    for (i, pair) in places.windows(2).enumerate() {
        let (a, b) = (pair[0].0, pair[1].0);
        let count = counts(i).max(1);
        out.extend((1..count).map(|k| (a + (b - a) * k as f64 / count as f64, Node::Smooth)));
        out.push(pair[1]);
    }
    out
}

/// Cells no wider than a part of the whole.
fn at_least(places: &[(f64, Node)], cells: f64) -> Vec<(f64, Node)> {
    divided(places, |i| {
        ((places[i + 1].0 - places[i].0) * cells).ceil() as usize
    })
}

/// Cells in which the wall is too far off are divided by what the error falls with.
fn refined(places: &[(f64, Node)], off: &[f64], goal: f64) -> Vec<(f64, Node)> {
    divided(places, |i| {
        (1.15 * (off[i] / goal).powf(0.25).min(8.)).ceil() as usize
    })
}

/// Whether a surface over these places is within what models may hold.
fn fits(around: &[(f64, Node)], along: &[(f64, Node)]) -> bool {
    let controls = |own: &[(f64, Node)]| {
        // Three more than cells, and one more for every hard node inside.
        own.len() + own.iter().filter(|p| p.1 != Node::Smooth).count()
    };
    let faces: Vec<usize> = (0..around.len())
        .filter(|&i| around[i].1 == Node::Face)
        .collect();
    around.len() * along.len() <= MOST_CELLS
        && controls(along) + 2 <= MOST_CONTROLS
        && (faces.windows(2)).all(|f| controls(&around[f[0]..=f[1]]) <= MOST_CONTROLS)
}

/// Places where faces meet because an outline turns there by a small angle.
/// Several outlines may turn almost, but not quite, at one place.
fn kinks(around: &mut Vec<(f64, Node)>, joints: &[(f64, Node, f64)], length: f64, goal: f64) {
    for &(u, node, turn) in joints {
        let beside = |p: &(f64, Node)| {
            p.1 == Node::Face && (p.0 - u).abs() * length * turn.max(1e-3) < 0.25 * goal
        };
        if node != Node::Face || !around.iter().any(beside) {
            around.push((u, node));
        }
    }
}

fn axis(places: &[(f64, Node)]) -> Axis {
    Axis::new(
        places.iter().map(|p| p.0).collect(),
        places.iter().map(|p| p.1 != Node::Smooth).collect(),
    )
}

/// Bezier controls of one face: by control around, then along.
struct Wall {
    around: Axis,
    controls: Vec<Vec<V3>>,
}

struct Skin {
    walls: Vec<Wall>,
    along: Axis,
    /// Distance in every cell, around and along.
    off: [Vec<f64>; 2],
}

fn middle(c: [V3; 4]) -> V3 {
    std::array::from_fn(|k| (c[0][k] + 3. * (c[1][k] + c[2][k]) + c[3][k]) / 8.)
}

fn skin(shape: &Shape, around: &[(f64, Node)], along: &[(f64, Node)]) -> Result<Skin> {
    let along = axis(along);
    let levels = |places: Vec<f64>| -> Result<Vec<_>> {
        places.into_iter().map(|v| shape.level(v)).collect()
    };
    let own = levels(along.places())?;
    let between = levels(
        along
            .nodes
            .windows(2)
            .map(|v| v[0].midpoint(v[1]))
            .collect(),
    )?;
    // The end of the turn is its beginning, to the last digit.
    let turn = |u: f64| if u >= 1. { 0. } else { u };
    let mut out = Skin {
        walls: Vec::new(),
        off: [Vec::with_capacity(around.len()), vec![0.; along.cells()]],
        along,
    };
    let faces: Vec<usize> = (0..around.len())
        .filter(|&i| around[i].1 == Node::Face)
        .collect();
    for pair in faces.windows(2) {
        let around = axis(&around[pair[0]..=pair[1]]);
        let mut lines = Vec::new();
        for (i, u) in around.places().into_iter().enumerate() {
            let u = turn(u);
            let across = shape.across(u)?;
            let values: Vec<V3> = own.iter().map(|l| shape.place(u, &across, l)).collect();
            let line = out.along.controls(&values);
            if i <= around.cells() {
                let cells = between.iter().zip(line.as_chunks::<4>().0);
                for ((level, c), off) in cells.zip(&mut out.off[1]) {
                    let p = shape.place(u, &across, level);
                    *off = off.max(distance(p, middle(*c)));
                }
            }
            lines.push(line);
        }
        let mut controls = vec![Vec::with_capacity(lines[0].len()); 4 * around.cells()];
        for j in 0..lines[0].len() {
            let values: Vec<V3> = lines.iter().map(|l| l[j]).collect();
            for (own, c) in controls.iter_mut().zip(around.controls(&values)) {
                own.push(c);
            }
        }
        for (cell, u) in around.nodes.windows(2).enumerate() {
            let u = u[0].midpoint(u[1]);
            let across = shape.across(u)?;
            let mut off: f64 = 0.;
            for (r, level) in own.iter().enumerate().take(out.along.cells() + 1) {
                let p = shape.place(u, &across, level);
                let j = if r == out.along.cells() {
                    4 * r - 1
                } else {
                    4 * r
                };
                let c = std::array::from_fn(|i| controls[4 * cell + i][j]);
                off = off.max(distance(p, middle(c)));
            }
            out.off[0].push(off);
        }
        out.walls.push(Wall { around, controls });
    }
    Ok(out)
}

impl Skin {
    /// Largest distance from the shape inside the cells.
    fn farthest(&self, shape: &Shape) -> Result<f64> {
        const AT: [f64; 2] = [0.25, 0.75];
        let basis = AT.map(|t| {
            let s = 1. - t;
            [s * s * s, 3. * s * s * t, 3. * s * t * t, t * t * t]
        });
        let mut levels = Vec::with_capacity(2 * self.along.cells());
        for v in self.along.nodes.windows(2) {
            for t in AT {
                levels.push(shape.level(v[0] + t * (v[1] - v[0]))?);
            }
        }
        let mut worst: f64 = 0.;
        for wall in &self.walls {
            for (c, u) in wall.around.nodes.windows(2).enumerate() {
                for (t, a) in AT.iter().zip(basis) {
                    let u = u[0] + t * (u[1] - u[0]);
                    let across = shape.across(u)?;
                    for (l, level) in levels.iter().enumerate() {
                        let (r, b) = (l / 2, basis[l % 2]);
                        let mut p = [0.; 3];
                        for i in 0..4 {
                            for j in 0..4 {
                                let own = wall.controls[4 * c + i][4 * r + j];
                                for k in 0..3 {
                                    p[k] += a[i] * b[j] * own[k];
                                }
                            }
                        }
                        worst = worst.max(distance(p, shape.place(u, &across, level)));
                    }
                }
            }
        }
        Ok(worst)
    }

    fn band(&self) -> Band {
        let rows = self.along.cells();
        let mut columns = Vec::new();
        for wall in &self.walls {
            for c in 0..wall.around.cells() {
                columns.push(
                    (0..rows)
                        .map(|r| -> Patch {
                            std::array::from_fn(|i| {
                                std::array::from_fn(|j| wall.controls[4 * c + i][4 * r + j])
                            })
                        })
                        .collect(),
                );
            }
        }
        Band { columns }
    }

    fn surfaces(&self) -> Vec<Surface> {
        let knots_v = self.along.knots();
        let parts_v = self.along.parts(&knots_v);
        (self.walls.iter())
            .map(|wall| {
                let knots_u = wall.around.knots();
                let control_points: Vec<Vec<Vec<f64>>> = (wall.around.parts(&knots_u).iter())
                    .map(|(c, a)| {
                        (parts_v.iter())
                            .map(|(r, b)| {
                                let mut p = vec![0.; 3];
                                for i in 0..4 {
                                    for j in 0..4 {
                                        let own = wall.controls[4 * c + i][4 * r + j];
                                        for k in 0..3 {
                                            p[k] += a[i] * b[j] * own[k];
                                        }
                                    }
                                }
                                p
                            })
                            .collect()
                    })
                    .collect();
                Surface {
                    degree_u: 3,
                    degree_v: 3,
                    weights: vec![vec![1.; parts_v.len()]; control_points.len()],
                    control_points,
                    knots_u,
                    knots_v: knots_v.clone(),
                    periodic_u: false,
                    periodic_v: false,
                }
            })
            .collect()
    }
}

fn spline(knots: &[f64], control_points: Vec<Vec<f64>>) -> Curve {
    Curve {
        degree: 3,
        knots: knots.to_vec(),
        weights: vec![1.; control_points.len()],
        control_points,
        periodic: false,
    }
}

/// Solid through closed outlines, smooth along the way, that follows `guides`.
/// Every guide must meet every section. Without guides the outlines are turned
/// to lie nearest to each other.
pub fn guided_loft(
    sections: &[LoftSection],
    guides: &[Vec<Curve>],
    tolerance: f64,
) -> Result<GuidedLoft> {
    if !(2..=64).contains(&sections.len()) || guides.len() > MOST_GUIDES {
        return Err(refused(
            "Loft requires 2..64 sections and at most 32 guides",
        ));
    }
    let (planes, outlines) = outer_outlines(sections, tolerance)?;
    let outlines: Vec<Path> = outlines.into_iter().map(Path::new).collect::<Result<_>>()?;
    let mut lines = Vec::with_capacity(guides.len());
    for guide in guides {
        let mut spans = revolve_region_angle::single_spans(guide, 0)?;
        if spans.is_empty()
            || spans
                .iter()
                .flat_map(|c| &c.control_points)
                .any(|p| p.len() != 3)
        {
            return Err(refused("A guide is a chain of curves in space"));
        }
        let ends = spans.windows(2).all(|pair| {
            let last = &pair[0].control_points[pair[0].control_points.len() - 1];
            let next = &pair[1].control_points[0];
            distance([last[0], last[1], last[2]], [next[0], next[1], next[2]]) <= tolerance
        });
        if !ends {
            return Err(refused("The curves of a guide must follow each other"));
        }
        for i in 1..spans.len() {
            let last = spans[i - 1].control_points.last().cloned();
            if let Some(last) = last {
                spans[i].control_points[0] = last;
            }
        }
        lines.push(spans);
    }
    let (guided, around) = follow(lines, &outlines, &planes)?;
    let anchors = anchors(&outlines, &around)?;
    let mut shape = Shape::new(outlines, guided, anchors)?;
    // The closer the guides are followed at their joints, the finer the surface.
    let mut found = None;
    for beside in [Some(0.125), Some(0.25), None] {
        if !shape.face_guides(beside)? && beside.is_some() {
            continue;
        }
        let own = fitted(&shape, &planes);
        let more = beside.is_some() && own.is_err();
        found = Some(own);
        if !more {
            break;
        }
    }
    let (skin, deviation_mm) = found.ok_or_else(too_many)??;
    let surfaces = skin.surfaces();
    let walls = surfaces.len();
    let model = assemble(surfaces, [&planes[0], &planes[planes.len() - 1]], tolerance)?;
    Ok(GuidedLoft {
        model,
        deviation_mm,
        walls,
    })
}

/// The surface near enough to the shape, and how near it is.
fn fitted(shape: &Shape, planes: &[LoftPlane]) -> Result<(Skin, f64)> {
    let mut around: Vec<(f64, Node)> = shape.places.iter().map(|u| (*u, Node::Face)).collect();
    around.push((1., Node::Face));
    // Two faces between the same two vertices could not be told apart.
    let gaps: Vec<[f64; 2]> = around.windows(2).map(|p| [p[0].0, p[1].0]).collect();
    let parts = 3_usize.div_ceil(gaps.len());
    for [a, b] in gaps {
        around.extend((1..parts).map(|i| (a + (b - a) * i as f64 / parts as f64, Node::Face)));
    }
    let kind = |bend: bool| if bend { Node::Bend } else { Node::Smooth };
    let size = shape.size();
    let goal = GOAL.max(GOAL_PART * size);
    kinks(&mut around, &shape.joints_around()?, size, goal);
    let around = sorted(around);
    let along = shape.joints_along()?;
    let along = sorted(along.into_iter().map(|(v, bend)| (v, kind(bend))).collect());

    let mut around = at_least(&around, LEAST_AROUND);
    let mut cells = LEAST_ALONG;
    let mut long = at_least(&along, cells * (planes.len() - 1) as f64);
    while cells > 1. && !fits(&around, &long) {
        cells -= 1.;
        long = at_least(&along, cells * (planes.len() - 1) as f64);
    }
    let mut along = long;
    let mut skin = skin(shape, &around, &along)?;
    let most = |off: &[f64]| off.iter().copied().fold(0., f64::max);
    let check = |skin: &Skin| -> Result<()> {
        let band = skin.band();
        band.check()?;
        let ends = [&planes[0], &planes[planes.len() - 1]];
        for (last, own) in [false, true].into_iter().zip(ends) {
            let normal = own.normal();
            let outward = if last { normal } else { normal.map(|c| -c) };
            if !band.clear_of_end(last, own, outward) {
                return Err(refused_with(format!(
                    "The wall of the loft would go beyond the plane of section {}",
                    if last { planes.len() } else { 1 }
                )));
            }
        }
        Ok(())
    };
    let (mut again, mut finest) = (true, false);
    loop {
        let off = [most(&skin.off[0]), most(&skin.off[1])];
        if off.iter().any(|off| off.is_nan() || *off > goal) {
            // When the finest surface is too much, a coarser one may still do.
            let next = [1., 2., 4., ACCEPTED].into_iter().find_map(|more| {
                let next = [
                    refined(&around, &skin.off[0], more * goal),
                    refined(&along, &skin.off[1], more * goal),
                ];
                fits(&next[0], &next[1]).then_some((next, more > 1.))
            });
            match next {
                Some((next, last)) if !finest => {
                    if next[0].len() == around.len() && next[1].len() == along.len() {
                        return Err(too_many());
                    }
                    finest = last;
                    [around, along] = next;
                    skin = self::skin(shape, &around, &along)?;
                    continue;
                }
                _ if off[0] + off[1] <= ACCEPTED * goal => {}
                _ => return Err(too_many()),
            }
        }
        match check(&skin) {
            Ok(()) => break,
            // Coarse patches can look folded when the surface is not.
            Err(e) if again => {
                again = false;
                let next = [&around, &along].map(|own| divided(own, |_| 2));
                if !fits(&next[0], &next[1]) {
                    return Err(e);
                }
                [around, along] = next;
                skin = self::skin(shape, &around, &along)?;
            }
            Err(e) => return Err(e),
        }
    }
    let deviation_mm =
        (skin.farthest(shape)?).max(most(&skin.off[0]) + most(&skin.off[1])) + shape.guide_gap();
    Ok((skin, deviation_mm))
}

fn assemble(surfaces: Vec<Surface>, planes: [&LoftPlane; 2], tolerance: f64) -> Result<Model> {
    let mut build = Builder::new();
    build.model.tolerance_mm = tolerance;
    let count = surfaces.len();
    let last = surfaces[0].control_points[0].len() - 1;
    for row in [0, last] {
        for surface in &surfaces {
            let p = &surface.control_points[0][row];
            build.model.vertices.push(Vertex {
                point: [p[0], p[1], p[2]],
            });
        }
    }
    let rims: [Vec<Curve>; 2] = [0, last].map(|row| {
        (surfaces.iter())
            .map(|s| {
                spline(
                    &s.knots_u,
                    s.control_points.iter().map(|c| c[row].clone()).collect(),
                )
            })
            .collect()
    });
    for (i, surface) in surfaces.into_iter().enumerate() {
        let j = (i + 1) % count;
        let side = |c: &Vec<Vec<f64>>| spline(&surface.knots_v, c.clone());
        let curves = [
            rims[0][i].clone(),
            side(&surface.control_points[surface.control_points.len() - 1]),
            reversed(rims[1][i].clone()),
            reversed(side(&surface.control_points[0])),
        ];
        build.rectangular_patch(surface, [i, j, count + j, count + i], curves);
    }
    for (end, (rim, plane)) in rims.iter().zip(planes).enumerate() {
        let flat: Vec<Curve> = (rim.iter())
            .map(|c| {
                let mut own = c.clone();
                for p in &mut own.control_points {
                    let d = minus([p[0], p[1], p[2]], plane.origin);
                    *p = vec![dot(d, plane.x), dot(d, plane.y)];
                }
                own
            })
            .collect();
        let (min, max) = profile_control_bounds(&flat);
        let coedges = (rim.iter().zip(flat).enumerate())
            .map(|(i, (curve, mut flat))| {
                for p in &mut flat.control_points {
                    for k in 0..2 {
                        p[k] = (p[k] - min[k]) / (max[k] - min[k]);
                    }
                }
                let from = end * count;
                build.coedge(from + i, from + (i + 1) % count, curve.clone(), flat)
            })
            .collect();
        let outer = build.wire(coedges);
        let place = |x: f64, y: f64| -> Vec<f64> {
            (0..3)
                .map(|k| plane.origin[k] + x * plane.x[k] + y * plane.y[k])
                .collect()
        };
        build.face(
            Surface {
                degree_u: 1,
                degree_v: 1,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 1., 1.],
                control_points: vec![
                    vec![place(min[0], min[1]), place(min[0], max[1])],
                    vec![place(max[0], min[1]), place(max[0], max[1])],
                ],
                weights: vec![vec![1., 1.], vec![1., 1.]],
                periodic_u: false,
                periodic_v: false,
            },
            outer,
            vec![],
            end == 0,
        );
    }
    build.finish()
}
