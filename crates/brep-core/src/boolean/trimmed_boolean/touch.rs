//! Faces that touch along a line or a circle, or at a point, with no edge there.
//! A new edge is drawn on one of them along the contact, so that the general way
//! finds a common edge or a common corner. Only planes, cylinders, cones, spheres
//! and tori are looked at: their contacts are known in advance.
use super::nodes::On;
use super::*;
use crate::{Face, FaceUse};
use nurbs_core::analysis::analytic_recognition::AnalyticPrimitive as Figure;

/// The most edges drawn for one operation.
const LINES: usize = 64;
const SAMPLES: usize = 48;

/// Where two figures touch.
#[derive(Clone, Copy, Debug)]
enum Contact {
    Line(V3, V3),
    Circle { center: V3, axis: V3, radius: f64 },
    Point(V3),
}

/// A surface that cuts a face along a contact.
#[derive(Clone, Copy, Debug)]
enum Cutter {
    Plane { point: V3, normal: V3 },
    Tube { center: V3, axis: V3, radius: f64 },
}

/// A direction across an axis.
fn aside(axis: V3) -> V3 {
    let k = (0..3)
        .min_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs()))
        .unwrap_or(0);
    let mut e = [0.; 3];
    e[k] = 1.;
    unit(cross(axis, e)).unwrap_or(e)
}

/// The part of a vector across an axis.
fn off(v: V3, axis: V3) -> V3 {
    sub(v, scale(axis, dot(v, axis)))
}

/// Both ways of two figures; `near` is the distance that counts as a contact.
fn contact(
    one: &Figure,
    two: &Figure,
    size: f64,
    near: f64,
) -> Option<(Contact, [Option<Cutter>; 2])> {
    if let Some((found, cutter, turned)) = touching(one, two, size, near) {
        let cutters = if turned {
            [None, cutter]
        } else {
            [cutter, None]
        };
        return Some((found, cutters));
    }
    let (found, cutter, turned) = touching(two, one, size, near)?;
    let cutters = if turned {
        [cutter, None]
    } else {
        [None, cutter]
    };
    Some((found, cutters))
}

/// The contact of two figures in this order, what cuts one of them along it, and
/// whether that is the second one.
fn touching(
    one: &Figure,
    two: &Figure,
    size: f64,
    near: f64,
) -> Option<(Contact, Option<Cutter>, bool)> {
    let along = |a: V3, b: V3| norm(cross(a, b)) * size <= near;
    let across = |a: V3, b: V3| dot(a, b).abs() * size <= near;
    let plane = |point: V3, normal: V3| Some(Cutter::Plane { point, normal });
    match (*one, *two) {
        (
            Figure::Cylinder {
                point,
                axis,
                radius,
            },
            Figure::Plane { normal, offset },
        ) => {
            let high = dot(normal, point) + offset;
            if !across(axis, normal) || (high.abs() - radius).abs() > near {
                return None;
            }
            let p = add(point, scale(normal, -high));
            Some((Contact::Line(p, axis), plane(p, cross(axis, normal)), false))
        }
        (
            Figure::Cone {
                apex,
                axis,
                half_angle,
            },
            Figure::Plane { normal, offset },
        ) => {
            let high = dot(normal, apex) + offset;
            // The plane leans to the axis as much as the wall does.
            let lean = dot(axis, normal);
            if high.abs() > near || (lean.abs() - half_angle.sin()).abs() * size > near {
                return None;
            }
            let ray = unit(off(axis, normal))?;
            Some((
                Contact::Line(apex, ray),
                plane(apex, unit(cross(axis, normal))?),
                false,
            ))
        }
        (
            Figure::Cylinder {
                point,
                axis,
                radius,
            },
            Figure::Cylinder {
                point: q,
                axis: b,
                radius: r,
            },
        ) => {
            if along(axis, b) {
                let gap = off(sub(q, point), axis);
                let far = norm(gap);
                let toward = unit(gap)?;
                let touch =
                    (far - radius - r).abs() <= near || (far - (radius - r).abs()).abs() <= near;
                if !touch || far <= near {
                    return None;
                }
                let way = if far < r - radius { -radius } else { radius };
                let p = add(point, scale(toward, way));
                return Some((Contact::Line(p, axis), plane(p, cross(axis, toward)), false));
            }
            // Crossed axes touch at a point of their common normal.
            let n = unit(cross(axis, b))?;
            let far = dot(sub(q, point), n);
            let outer = (far.abs() - radius - r).abs() <= near;
            let inner = (far.abs() - (radius - r).abs()).abs() <= near && far.abs() > near;
            if !outer && !inner {
                return None;
            }
            // The point of the first axis nearest to the second one.
            let m = cross(b, n);
            let foot = add(point, scale(axis, dot(sub(q, point), m) / dot(axis, m)));
            let sign = far.signum() * if inner && radius < r { -1. } else { 1. };
            Some((
                Contact::Point(add(foot, scale(n, sign * radius))),
                None,
                false,
            ))
        }
        (
            Figure::Cylinder {
                point,
                axis,
                radius,
            },
            Figure::Sphere { center, radius: r },
        ) => {
            let gap = off(sub(center, point), axis);
            let far = norm(gap);
            if far <= near {
                let ring = Contact::Circle {
                    center,
                    axis,
                    radius,
                };
                return ((r - radius).abs() <= near).then_some((ring, plane(center, axis), false));
            }
            let touch =
                (far - radius - r).abs() <= near || (far - (radius - r).abs()).abs() <= near;
            let way = if far < r - radius { -radius } else { radius };
            let foot = sub(center, gap);
            let p = add(foot, scale(gap, way / far));
            touch.then_some((Contact::Point(p), None, false))
        }
        (
            Figure::Cylinder {
                point,
                axis,
                radius,
            },
            Figure::Torus {
                center,
                axis: b,
                major_radius,
                minor_radius,
            },
        ) => {
            let shared = along(axis, b) && norm(off(sub(center, point), axis)) <= near;
            let touch = ((radius - major_radius).abs() - minor_radius).abs() <= near;
            let ring = Contact::Circle {
                center,
                axis,
                radius,
            };
            (shared && touch).then_some((ring, plane(center, axis), false))
        }
        (
            Figure::Plane { normal, offset },
            Figure::Torus {
                center,
                axis,
                major_radius: radius,
                minor_radius,
            },
        ) => {
            let high = dot(normal, center) + offset;
            if !along(axis, normal) || (high.abs() - minor_radius).abs() > near {
                return None;
            }
            let center = add(center, scale(normal, -high));
            let ring = Contact::Circle {
                center,
                axis,
                radius,
            };
            Some((
                ring,
                Some(Cutter::Tube {
                    center,
                    axis,
                    radius,
                }),
                false,
            ))
        }
        (Figure::Plane { normal, offset }, Figure::Sphere { center, radius }) => {
            let high = dot(normal, center) + offset;
            let p = add(center, scale(normal, -high));
            ((high.abs() - radius).abs() <= near).then_some((Contact::Point(p), None, true))
        }
        (
            Figure::Sphere { center, radius },
            Figure::Sphere {
                center: q,
                radius: r,
            },
        ) => {
            let gap = sub(q, center);
            let far = norm(gap);
            let touch =
                (far - radius - r).abs() <= near || (far - (radius - r).abs()).abs() <= near;
            if !touch || far <= near {
                return None;
            }
            let way = if far < r - radius { -radius } else { radius };
            let p = add(center, scale(gap, way / far));
            Some((Contact::Point(p), None, false))
        }
        _ => None,
    }
}

impl Contact {
    /// Points of the contact near a box.
    fn samples(&self, [low, high]: [V3; 2]) -> Vec<V3> {
        match *self {
            Self::Point(p) => vec![p],
            Self::Line(p, d) => {
                let middle: V3 = std::array::from_fn(|k| low[k].midpoint(high[k]));
                let foot = add(p, scale(d, dot(sub(middle, p), d)));
                let reach = 0.5 * dist(low, high);
                let n = SAMPLES as f64;
                (0..SAMPLES)
                    .map(|i| add(foot, scale(d, reach * (2. * i as f64 + 1. - n) / n)))
                    .collect()
            }
            Self::Circle {
                center,
                axis,
                radius,
            } => {
                let u = aside(axis);
                let v = cross(axis, u);
                (0..SAMPLES)
                    .map(|i| {
                        let (s, c) =
                            (std::f64::consts::TAU * (i as f64 + 0.37) / SAMPLES as f64).sin_cos();
                        add(center, add(scale(u, radius * c), scale(v, radius * s)))
                    })
                    .collect()
            }
        }
    }
}

impl Work<'_> {
    /// The place of a point on a face; none if it is not there.
    fn stands(&self, side: usize, face: usize, p: V3) -> Option<On> {
        let site = &self.sites[side][face];
        if !site.meets(p, p, self.snap) {
            return None;
        }
        let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p).ok()?).ok()?;
        if dist(site.carrier.point(uv).ok()?, p) > self.near {
            return None;
        }
        self.place_on(side, face, uv, p).ok()?
    }

    /// The next face to draw on, with what cuts it.
    fn line(&self) -> Result<Option<(usize, usize, Cutter)>> {
        for (f, first) in self.sites[0].iter().enumerate() {
            for (g, second) in self.sites[1].iter().enumerate() {
                if !first.meets(second.low, second.high, self.snap) {
                    continue;
                }
                let (Some(one), Some(two)) = (self.figure(0, f)?, self.figure(1, g)?) else {
                    continue;
                };
                let size = first.size().max(second.size());
                let figures = [one.primitive(), two.primitive()];
                let Some((found, cutters)) = contact(&figures[0], &figures[1], size, self.snap)
                else {
                    continue;
                };
                let bounds = [
                    std::array::from_fn(|k| first.low[k].max(second.low[k])),
                    std::array::from_fn(|k| first.high[k].min(second.high[k])),
                ];
                for p in found.samples(bounds) {
                    let places = [self.stands(0, f, p), self.stands(1, g, p)];
                    let [Some(a), Some(b)] = places else { continue };
                    if let Some((side, cutter)) =
                        self.cutter([f, g], &figures, (p, [a, b]), &found, cutters)?
                    {
                        return Ok(Some((side, [f, g][side], cutter)));
                    }
                }
            }
        }
        Ok(None)
    }

    /// What to cut at a point of a contact, unless an edge or a corner is there.
    fn cutter(
        &self,
        faces: [usize; 2],
        figures: &[Figure; 2],
        (p, places): (V3, [On; 2]),
        found: &Contact,
        cutters: [Option<Cutter>; 2],
    ) -> Result<Option<(usize, Cutter)>> {
        if !matches!(found, Contact::Point(_)) {
            let free = places.iter().all(|x| matches!(x, On::Face(..)));
            let known = cutters.into_iter().enumerate();
            return Ok((known.filter(|_| free)).find_map(|(side, c)| Some((side, c?))));
        }
        // Two edges through the point, one after the other, on every round face; on a
        // cylinder the one along it is enough.
        let bare = |k: &usize| match figures[*k] {
            Figure::Plane { .. } => false,
            Figure::Cylinder { .. } => matches!(places[*k], On::Face(..)),
            _ => !matches!(places[*k], On::Vertex(_)),
        };
        let Some(side) = (0..2).find(bare) else {
            return Ok(None);
        };
        let site = &self.sites[side][faces[side]];
        let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p)?)?;
        let normal = site.outward(uv)?;
        let along = match places[side] {
            On::Edge(e, t) => contacts::heading(&self.models[side].edges[e].curve, t)?,
            _ => match figures[side] {
                Figure::Cylinder { axis, .. } => cross(axis, normal),
                _ => aside(normal),
            },
        };
        Ok(Some((
            side,
            Cutter::Plane {
                point: p,
                normal: along,
            },
        )))
    }
}

impl Cutter {
    /// The surface as a face large enough for a model around `middle`.
    fn sheet(&self, middle: V3, size: f64, tolerance: f64) -> Result<Model> {
        let (origin, axis, mut model) = match *self {
            Self::Plane { point, normal } => {
                let foot = sub(middle, scale(normal, dot(sub(middle, point), normal)));
                let r = 2. * size;
                (foot, normal, crate::cuboid([-r, -r, 0.], [r, r, r])?)
            }
            Self::Tube {
                center,
                axis,
                radius,
            } => {
                let tube = crate::cylinder(radius, 2. * size)?;
                (sub(center, scale(axis, size)), axis, tube)
            }
        };
        let u = aside(axis);
        let v = cross(axis, u);
        let row = |k: usize| [u[k], v[k], axis[k], origin[k]];
        model = crate::transform::affine(&model, [row(0), row(1), row(2), [0., 0., 0., 1.]])?;
        let tube = matches!(self, Self::Tube { .. });
        let mut kept = Vec::new();
        for (f, face) in model.faces.iter().enumerate() {
            let site = Site::new(&model, f)?;
            let mut n = 0.;
            let mut high = 0.;
            if site.carrier.is_plane() {
                let (p, out) = nodes::plane_at(&site)?;
                (n, high) = (dot(out, axis), dot(sub(p, origin), axis));
            }
            if tube == !site.carrier.is_plane() && (tube || (n < -0.5 && high.abs() < 0.1 * size)) {
                kept.push(face.clone());
            }
        }
        model.tolerance_mm = tolerance;
        sheet(&mut model, kept);
        Ok(model)
    }
}

/// Leave only some faces of a model; its edges keep their numbers.
fn sheet(model: &mut Model, faces: Vec<Face>) {
    let uses = (0..faces.len()).map(|face| FaceUse {
        face,
        reversed: false,
    });
    model.shells.truncate(1);
    model.shells[0].faces = uses.collect();
    model.shells[0].closed = false;
    model.bodies.clear();
    model.faces = faces;
}

/// Draw the line of a cutter on one face of a model.
fn scored(model: &Model, face: usize, cutter: Cutter, limit: f64) -> Result<Option<Model>> {
    let tolerance = model.tolerance_mm;
    let [low, high] = nodes::around(model.vertices.iter().map(|v| &v.point));
    let middle: V3 = std::array::from_fn(|k| low[k].midpoint(high[k]));
    let record = &model.faces[face];
    let mut own = model.clone();
    let turned = face_reversed(model, face);
    sheet(&mut own, vec![record.clone()]);
    own.shells[0].faces[0].reversed = turned;
    let site = Site::new(&own, 0)?;
    let size = dist(low, high).max(site.size()) + dist(middle, site.low);
    let blade = cutter.sheet(middle, size, tolerance)?;
    let budget = Budget::new(WORK, 8, u64::MAX)?;
    let mut guard = budget.guard("trimmed-boolean");
    let work = Work::new([&own, &blade], tolerance)?;
    let contacts = work.contacts(&mut guard)?;
    let found = work.sections(&contacts, &mut guard)?;
    if found.is_empty() {
        return Ok(None);
    }
    let (asm, parts) = work.cut("union", &contacts, found, tolerance, 0..1, &mut guard)?;
    let model = parts::divided_face(asm, &parts, model, face, limit, &mut guard)?;
    Ok(Some(model))
}

/// The solids with new edges where their faces touch; none if there is no such place.
pub(super) fn drawn(models: [&Model; 2], limit: f64) -> Result<Option<[Model; 2]>> {
    let tolerance = models[0].tolerance_mm.max(models[1].tolerance_mm);
    let mut out = models.map(Model::clone);
    let mut any = false;
    for _ in 0..LINES {
        let work = Work::new([&out[0], &out[1]], tolerance)?;
        if let Some(tip) = work.tip_line()? {
            out[tip.side] = tips::parted(&out[tip.side], &tip)?;
            any = true;
            continue;
        }
        let Some((side, face, cutter)) = work.line()? else {
            break;
        };
        let Some(next) = scored(&out[side], face, cutter, limit)? else {
            break;
        };
        out[side] = next;
        any = true;
    }
    Ok(any.then_some(out))
}
