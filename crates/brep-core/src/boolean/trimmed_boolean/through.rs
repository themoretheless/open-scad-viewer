//! Faces of one body that go through each other or lie on each other away from their
//! common edges. A closed shell whose edges all have two faces may still do that, and the
//! audit of a solid does not see it.
use super::contacts::{contacts, moving, nearest};
use super::figures::Figure;
use super::patches::{Patch, apart, crossings, is_touching, piercings};
use super::*;
use crate::operations::{implicit, primitive_mismatch};
use nurbs_core::analysis::analytic_recognition::AnalyticPrimitive;

mod along;
mod side;

/// How far, in tolerances, faces must go through each other to count.
const DEEP: f64 = 5.;
/// How far, in tolerances, from a common corner or edge a meeting counts.
const AWAY: f64 = 100.;
/// Places along each side of a patch at which its side is looked at.
const STEPS: usize = 9;
const HALVINGS: usize = 40;
/// Cells looked at between neighbours that go on into each other smoothly.
const SMOOTH_WORK: usize = 256;
/// The most meetings named in one report.
const NAMED: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meeting {
    /// One face goes through the other.
    Through,
    /// The faces lie on each other.
    Lying,
}

#[derive(Clone, Copy, Debug)]
pub struct FaceMeeting {
    pub faces: [usize; 2],
    pub point: V3,
    pub how: Meeting,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub found: Vec<FaceMeeting>,
    /// Pairs of faces near each other that were looked at.
    pub checked: usize,
    /// Pairs that could not be decided, or were not reached within the work.
    pub undecided: Vec<[usize; 2]>,
}

struct Face {
    site: Site,
    figure: Option<Figure>,
    edges: BTreeSet<usize>,
    corners: BTreeSet<usize>,
}

impl Face {
    fn new(model: &Model, face: usize) -> Result<Self> {
        let edges: BTreeSet<usize> = nodes::boundary(model, face).map(|c| c.edge).collect();
        let site = Site::new(model, face)?;
        let snap = model.tolerance_mm.max(1e-9);
        Ok(Self {
            figure: site.figure(&model.faces[face].surface, snap)?,
            site,
            corners: (edges.iter())
                .flat_map(|e| model.edges[*e].vertices)
                .collect(),
            edges,
        })
    }
}

/// What two faces have in common.
struct Pair<'m> {
    model: &'m Model,
    faces: [&'m Face; 2],
    ends: Vec<V3>,
    curves: Vec<&'m Curve>,
    tolerance: f64,
}

impl<'m> Pair<'m> {
    fn new(model: &'m Model, faces: [&'m Face; 2], tolerance: f64) -> Self {
        let [a, b] = faces;
        Self {
            model,
            faces,
            ends: (a.corners.intersection(&b.corners))
                .map(|v| model.vertices[*v].point)
                .collect(),
            curves: (a.edges.intersection(&b.edges))
                .map(|e| &model.edges[*e])
                .filter(|e| !e.degenerate)
                .map(|e| &e.curve)
                .collect(),
            tolerance,
        }
    }

    /// Whether a point lies away from everything that both faces have.
    fn away(&self, p: V3) -> Result<bool> {
        let far = AWAY * self.tolerance;
        if self.ends.iter().any(|v| dist(*v, p) <= far) {
            return Ok(false);
        }
        for curve in &self.curves {
            if nearest(curve, p)?.1 <= far {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Height of a point over a face, where its foot is inside of the face.
    fn height(&self, face: usize, p: V3) -> Result<Option<f64>> {
        let site = &self.faces[face].site;
        let (uv, _) = site.closest(p)?;
        if site.holds(uv)? != Some(true) {
            return Ok(None);
        }
        Ok(Some(dot(
            sub(p, site.carrier.point(uv)?),
            site.outward(uv)?,
        )))
    }

    /// Whether a way that starts on a face comes out far enough on both of its sides.
    fn deep(&self, face: usize, way: impl Fn(f64) -> Result<Option<V3>>) -> Result<bool> {
        let mut sides = [0f64; 2];
        for (k, sign) in [(0, -1.), (1, 1.)] {
            let mut step = DEEP * self.tolerance;
            for _ in 0..10 {
                let Some(p) = way(sign * step)? else { break };
                let Some(height) = self.height(face, p)? else {
                    break;
                };
                if height.abs() > sides[k].abs() {
                    sides[k] = height;
                }
                if height.abs() > DEEP * self.tolerance {
                    break;
                }
                step *= 2.;
            }
        }
        let least = DEEP * self.tolerance;
        Ok(sides[0].abs().min(sides[1].abs()) > least && sides[0] * sides[1] < 0.)
    }

    /// Where an edge of one face goes through the other.
    fn pierced(&self, face: usize, guard: &mut BudgetGuard) -> Result<Option<V3>> {
        let (own, other) = (&self.faces[1 - face], &self.faces[face]);
        for e in own.edges.difference(&other.edges) {
            let edge = &self.model.edges[*e];
            let (from, to) = nodes::reach(&edge.curve);
            if edge.degenerate || !other.site.meets(from, to, 0.) {
                continue;
            }
            let curve = &edge.curve;
            let near = (&self.ends[..], self.tolerance);
            for (t, uv) in piercings((curve, curve.domain()), &other.site, near, guard)? {
                let p = other.site.carrier.point(uv)?;
                if other.site.holds(uv)? != Some(true) || !self.away(p)? {
                    continue;
                }
                let speed = norm(moving(curve, t)?.1);
                let [a, b] = curve.domain();
                let way = |s: f64| {
                    let at = t + s / speed;
                    if !(a..=b).contains(&at) {
                        return Ok(None);
                    }
                    Ok(Some(moving(curve, at)?.0))
                };
                if speed > 0. && self.deep(face, way)? {
                    return Ok(Some(p));
                }
            }
        }
        Ok(None)
    }

    /// Where the insides of both faces go through each other.
    fn crossed(&self, guard: &mut BudgetGuard) -> Result<Option<V3>> {
        let sites = self.faces.map(|f| &f.site);
        let none = |_: [Uv; 2], _: V3| Ok(None);
        let common = (&self.curves[..], &self.ends[..]);
        for cell in crossings(sites, common, &none, self.tolerance, guard)? {
            let held = [sites[0].holds(cell.uv[0])?, sites[1].holds(cell.uv[1])?];
            let p = sites[0].carrier.point(cell.uv[0])?;
            if held != [Some(true); 2] || !self.away(p)? {
                continue;
            }
            let normals = [sites[0].outward(cell.uv[0])?, sites[1].outward(cell.uv[1])?];
            let along = cross(normals[0], normals[1]);
            let Some(aside) = unit(cross(normals[0], along)) else {
                continue;
            };
            // Along the first face, straight away from the section.
            let way = |s: f64| {
                let q: V3 = std::array::from_fn(|k| p[k] + s * aside[k]);
                let (uv, _) = sites[0].closest(q)?;
                if sites[0].holds(uv)? != Some(true) {
                    return Ok(None);
                }
                Ok(Some(sites[0].carrier.point(uv)?))
            };
            if self.deep(1, way)? {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    /// Where a point of one face away from its edges lies on the other along it.
    fn lying(&self, face: usize) -> Result<Option<V3>> {
        let (own, other) = (&self.faces[1 - face].site, &self.faces[face].site);
        for patch in &own.patches {
            for uv in patch.grid([4; 2]) {
                let p = own.carrier.point(uv)?;
                if !other.meets(p, p, self.tolerance) || own.holds(uv)? != Some(true) {
                    continue;
                }
                let (foot, far) = other.closest(p)?;
                if far > self.tolerance || other.holds(foot)? != Some(true) || !self.away(p)? {
                    continue;
                }
                if norm(cross(own.outward(uv)?, other.outward(foot)?)) < 1e-3 {
                    return Ok(Some(p));
                }
            }
        }
        Ok(None)
    }

    /// Where a step between two places of one face leads to the other side of the other face.
    /// This finds most of what goes wrong long before the section is traced.
    fn stepped(&self, face: usize) -> Result<Option<V3>> {
        let (own, other) = (&self.faces[1 - face].site, self.faces[face]);
        let side = |uv: Uv| -> Result<Option<f64>> {
            let p = own.carrier.point(uv)?;
            if let Some(figure) = other.figure {
                return Ok(Some(implicit(&figure.primitive(), p)));
            }
            self.height(face, p)
        };
        for patch in &own.patches {
            let [low, high] = patch.bounds();
            if !other.site.meets(low, high, self.tolerance) {
                continue;
            }
            let places: Vec<Uv> = patch.grid([STEPS; 2]).collect();
            let sides = (places.iter().map(|uv| side(*uv))).collect::<Result<Vec<_>>>()?;
            let pairs = (0..places.len()).flat_map(|i| {
                let right = ((i + 1) % STEPS != 0).then_some((i, i + 1));
                let up = (i + STEPS < places.len()).then_some((i, i + STEPS));
                right.into_iter().chain(up)
            });
            for (i, j) in pairs {
                let (Some(a), Some(b)) = (sides[i], sides[j]) else {
                    continue;
                };
                if a * b >= 0. {
                    continue;
                }
                let at = |t: f64| -> Uv {
                    std::array::from_fn(|k| places[i][k] + t * (places[j][k] - places[i][k]))
                };
                let [mut from, mut to] = [0., 1.];
                for _ in 0..HALVINGS {
                    let middle = f64::midpoint(from, to);
                    match side(at(middle))? {
                        Some(h) if h * a > 0. => from = middle,
                        Some(_) => to = middle,
                        None => break,
                    }
                }
                let t = f64::midpoint(from, to);
                let p = own.carrier.point(at(t))?;
                let Some(height) = self.height(face, p)? else {
                    continue;
                };
                if height.abs() > self.tolerance
                    || own.holds(at(t))? != Some(true)
                    || !self.away(p)?
                {
                    continue;
                }
                let long = dist(own.carrier.point(places[i])?, own.carrier.point(places[j])?);
                let way = |s: f64| {
                    let uv = at(t + s / long);
                    if !(0. ..=1.).contains(&(t + s / long)) || own.holds(uv)? != Some(true) {
                        return Ok(None);
                    }
                    Ok(Some(own.carrier.point(uv)?))
                };
                if long > 0. && self.deep(face, way)? {
                    return Ok(Some(p));
                }
            }
        }
        Ok(None)
    }

    /// Whether the faces lie on one figure or on parallel planes, so that they can only
    /// lie on each other; and whether both are flat.
    fn alike(&self) -> [bool; 2] {
        let [Some(a), Some(b)] = self.faces.map(|f| f.figure.map(|f| f.primitive())) else {
            return [false; 2];
        };
        let size = self.faces[0].site.size().max(self.faces[1].site.size());
        let apart = primitive_mismatch(&a, &b, size);
        let flat = [a, b].map(|p| matches!(p, AnalyticPrimitive::Plane { .. })) == [true; 2];
        let one = apart.is_some_and(|d| flat || d <= 4. * self.tolerance);
        [one, flat]
    }

    /// Whether one face lies on one side of the figure of the other, or planes lie between all
    /// pieces of both, up to the tolerance: such faces can touch but not go through each other.
    fn beside(&self) -> bool {
        let mut ways = vec![[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        for figure in self.faces.iter().filter_map(|f| f.figure) {
            ways.push(match figure.primitive() {
                AnalyticPrimitive::Plane { normal, .. } => normal,
                AnalyticPrimitive::Cylinder { axis, .. }
                | AnalyticPrimitive::Cone { axis, .. }
                | AnalyticPrimitive::Torus { axis, .. } => axis,
                AnalyticPrimitive::Sphere { .. } => continue,
            });
        }
        let [a, b] = self.faces.map(|f| &f.site.patches);
        for (face, patches) in self.faces.iter().zip([b, a]) {
            if let Some(figure) = face.figure
                && side::one_sided(&figure.primitive(), patches, self.tolerance)
            {
                return true;
            }
        }
        a.iter().all(|p| {
            let reach: Vec<_> = ways.iter().map(|w| p.across(*w)).collect();
            b.iter().all(|q| {
                (ways.iter().zip(&reach)).any(|(w, [low, high])| {
                    let other = q.across(*w);
                    other[0] >= high - self.tolerance || other[1] <= low + self.tolerance
                })
            })
        })
    }

    fn meeting(&self, guard: &mut BudgetGuard) -> Result<Option<(V3, Meeting)>> {
        for face in 0..2 {
            if let Some(p) = self.lying(face)? {
                return Ok(Some((p, Meeting::Lying)));
            }
        }
        let [one, flat] = self.alike();
        if one {
            for face in 0..2 {
                if let Some(p) = self.rim_lying(face, guard)? {
                    return Ok(Some((p, Meeting::Lying)));
                }
            }
            return Ok(None);
        }
        if self.beside() || self.apart() {
            return Ok(None);
        }
        for face in 0..2 {
            if let Some(p) = self.stepped(face)? {
                return Ok(Some((p, Meeting::Through)));
            }
        }
        let mut open = None;
        for face in 0..2 {
            match self.pierced(face, guard) {
                Ok(Some(p)) => return Ok(Some((p, Meeting::Through))),
                Ok(None) => {}
                Err(e) if e.code == "BREP_UNSUPPORTED_OPERATION" => open = Some(e),
                Err(e) => return Err(e),
            }
        }
        // A section that no edge reaches is closed and lies within both faces.
        if flat {
            return open.map_or(Ok(None), Err);
        }
        // Neighbours that go on into each other come apart so slowly that no cell between
        // them tells soon. The looks before have found what is larger than a grid step.
        if self.goes_on()? {
            let budget = Budget::new(SMOOTH_WORK, 8, u64::MAX)?;
            let found = self.crossed(&mut budget.guard("smooth-neighbours"));
            return Ok(found.ok().flatten().map(|p| (p, Meeting::Through)));
        }
        match self.crossed(guard) {
            Ok(Some(p)) => return Ok(Some((p, Meeting::Through))),
            Ok(None) => return Ok(None),
            Err(e) if is_touching(&e) => {}
            Err(e) => return Err(e),
        }
        Err(open.unwrap_or_else(|| unsupported("The faces touch or come very close")))
    }
}

/// Looks at every two faces of one body, or of one shell without a body, that come near
/// each other. `work` bounds the cells looked at for one pair.
pub fn faces_through_each_other(model: &Model, work: usize) -> Result<Report> {
    let tolerance = model.tolerance_mm.max(1e-9);
    let mut report = Report::default();
    let mut groups: Vec<Vec<usize>> = (model.bodies.iter())
        .map(|b| [&[b.outer_shell], &b.inner_shells[..]].concat())
        .collect();
    let owned: BTreeSet<usize> = groups.iter().flatten().copied().collect();
    let loose = (0..model.shells.len()).filter(|s| !owned.contains(s));
    groups.extend(loose.map(|s| vec![s]));
    for shells in groups {
        let faces: Vec<usize> = (shells.iter())
            .flat_map(|s| model.shells[*s].faces.iter().map(|u| u.face))
            .collect();
        let known: Vec<Face> = (faces.iter())
            .map(|f| Face::new(model, *f))
            .collect::<Result<_>>()?;
        for i in 0..faces.len() {
            for j in 0..i {
                let [a, b] = [&known[j], &known[i]];
                if !a.site.meets(b.site.low, b.site.high, tolerance) {
                    continue;
                }
                report.checked += 1;
                let named = [faces[j], faces[i]];
                let pair = Pair::new(model, [a, b], tolerance);
                let budget = Budget::new(work, 8, u64::MAX)?;
                match pair.meeting(&mut budget.guard("faces-through-each-other")) {
                    Ok(None) => {}
                    Ok(Some((point, how))) => report.found.push(FaceMeeting {
                        faces: named,
                        point,
                        how,
                    }),
                    Err(_) => report.undecided.push(named),
                }
                if report.found.len() == NAMED {
                    return Ok(report);
                }
            }
        }
        along::edges_on_faces(model, (&faces, &known), tolerance, &mut report)?;
    }
    Ok(report)
}
