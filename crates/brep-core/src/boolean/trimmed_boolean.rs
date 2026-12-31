//! Boolean of two solids with any surfaces and any trims, for bodies that no
//! special family covers: imported parts, sweeps, blends.
//!
//! The edges of each solid are divided where they pierce the faces of the
//! other. From every such point one section of two carriers enters each of the
//! faces around it; the sections are followed from point to point, and the
//! loops that touch no edge are found by dividing the carriers. Nothing is
//! sampled for existence: a pair of faces is finished only when all its cells
//! are apart or cross once, and every crossing belongs to a followed section.
//! What stays of a face is decided by the normal of the other face along the
//! sections, and carried over the uncut edges to its neighbours. New edges are
//! proved against both faces within the tolerance of the result.
//!
//! Points where an edge or a corner meets an edge, a corner or a face are stored
//! once for both solids. A face on the carrier of a face of the other solid is
//! divided by the edges of that face, and the common part is kept once or not
//! at all. Carriers that touch without an edge there are refused.
use crate::features::direct_edit::REPLACE_UNSUPPORTED;
use crate::features::direct_edit::replace::reproject::certify;
use crate::features::direct_edit::replace::section::{Carrier, Section, Station, Touch};
use crate::features::direct_edit::{add, cross, dist, dot, mul as scale, norm, sub};
use crate::imprint_assembly::{Assembler, ChartVertices, EKey, VKey, face_reversed};
use crate::imprint_pipeline::{SpatialRelation, regularized_empty_algebra};
use crate::model::face_domain::FaceDomain;
use crate::model::ray_parity::Caster;
use crate::{Coedge, Error, Model, Result};
use arcs::{End, Pair, Spot};
use nurbs_core::curve::Curve;
use nurbs_core::foundation::guards::{Budget, BudgetGuard};
use nurbs_core::trim_domain::Location;
use parts::{assemble, divided};
use patches::{Patch, Uv, crossings, patches, piercings};
use regions::{Piece, Region, Walk, divide};
use sections::{Found, Tip};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

mod arcs;
mod contacts;
pub(crate) use contacts::nearest;
pub mod edge_finish;
pub mod extent;
pub mod through;
mod figures;
pub(crate) mod gap;
mod nodes;
mod parts;
mod patches;
mod regions;
mod sections;
pub(crate) mod shells;
mod symmetry;
mod tips;
mod touch;
mod twofold;

type V3 = [f64; 3];

/// Work of one operation. The kernel has no clock in a browser, so the work
/// alone bounds the time.
const WORK: usize = 500_000;
const TRIM_CELLS: usize = 100_000;
/// Rays that decide whether an untouched part lies inside the other solid.
const RAYS: [V3; 5] = [
    [0.314_159_2, 0.718_281_8, 0.618_034],
    [-0.576_215_7, 0.414_213_6, 0.708_106_8],
    [0.866_025_4, -0.236_068, 0.447_213_6],
    [-0.267_949_2, -0.803_847_6, 0.531_128_9],
    [0.123_105_6, 0.434_258_5, -0.892_306_1],
];

fn unsupported(message: impl Into<String>) -> Error {
    Error::new("BREP_UNSUPPORTED_OPERATION", message)
}

fn unit(v: V3) -> Option<V3> {
    let length = norm(v);
    (length.is_finite() && length > 0.).then(|| scale(v, 1. / length))
}

/// One face prepared for the search.
struct Site {
    carrier: Carrier,
    patches: Vec<Patch>,
    /// Boxes of the patches.
    bounds: Vec<[V3; 2]>,
    domain: FaceDomain,
    native: [Uv; 2],
    low: V3,
    high: V3,
    /// Outward normal of the solid against that of the surface.
    reversed: bool,
    /// The figure it lies on, looked for when an edge comes close.
    figure: std::cell::OnceCell<Option<figures::Figure>>,
}

impl Site {
    fn new(model: &Model, face: usize) -> Result<Self> {
        let record = &model.faces[face];
        let surface = &record.surface;
        if surface.periodic_u || surface.periodic_v {
            return Err(unsupported("A face lies on a periodic surface"));
        }
        let native = [
            [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
        ];
        let mut box_uv = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for wire in std::iter::once(&record.outer).chain(&record.holes) {
            for p in (model.loops[*wire].coedges.iter()).flat_map(|c| &c.pcurve.control_points) {
                for k in 0..2 {
                    box_uv[k] = [box_uv[k][0].min(p[k]), box_uv[k][1].max(p[k])];
                }
            }
        }
        for (range, [a, b]) in box_uv.iter_mut().zip(native) {
            let slack = 1e-6 * (range[1] - range[0]);
            *range = [(range[0] - slack).max(a), (range[1] + slack).min(b)];
        }
        let patches = patches(surface, box_uv)?;
        let bounds: Vec<[V3; 2]> = patches.iter().map(Patch::bounds).collect();
        let [low, high] = nodes::around(bounds.iter().flatten());
        let extent = (box_uv.iter()).fold(0f64, |m, [a, b]| m.max(b - a));
        let tolerance = 1e-9 * extent;
        let domain = FaceDomain::rounded(model, face, tolerance)
            .or_else(|_| FaceDomain::new(model, face, tolerance))?;
        Ok(Self {
            carrier: Carrier::new(surface)?,
            patches,
            bounds,
            domain,
            native,
            low,
            high,
            reversed: face_reversed(model, face),
            figure: std::cell::OnceCell::new(),
        })
    }

    fn size(&self) -> f64 {
        dist(self.low, self.high)
    }

    fn meets(&self, low: V3, high: V3, near: f64) -> bool {
        (0..3).all(|k| self.low[k] <= high[k] + near && low[k] <= self.high[k] + near)
    }

    /// The nearest of a grid of points on the pieces, to start from.
    fn near(&self, p: V3) -> Result<Uv> {
        const SEEDS: usize = 6;
        let far = |[low, high]: &[V3; 2]| {
            let d: V3 = std::array::from_fn(|k| (low[k] - p[k]).max(p[k] - high[k]).max(0.));
            norm(d)
        };
        let first = (0..self.bounds.len())
            .min_by(|&i, &j| far(&self.bounds[i]).total_cmp(&far(&self.bounds[j])))
            .ok_or_else(|| unsupported("A face has no pieces"))?;
        let mut best = (f64::INFINITY, [0.; 2]);
        for i in std::iter::once(first).chain((0..self.bounds.len()).filter(|&i| i != first)) {
            if far(&self.bounds[i]) >= best.0 {
                continue;
            }
            for uv in self.patches[i].grid([SEEDS + 1; 2]) {
                let away = dist(self.carrier.point(uv)?, p);
                if away < best.0 {
                    best = (away, uv);
                }
            }
        }
        Ok(best.1)
    }

    /// The closest point of the bare surface and its distance, by a search that also
    /// stops at the border and at a pole.
    fn closest(&self, p: V3) -> Result<(Uv, f64)> {
        let mut uv = self.near(p)?;
        let mut far = dist(self.carrier.point(uv)?, p);
        let mut step = self.native.map(|[a, b]| (b - a) / 8.);
        for _ in 0..200 {
            let mut better = None;
            for [i, j] in [
                [1., 0.],
                [-1., 0.],
                [0., 1.],
                [0., -1.],
                [1., 1.],
                [1., -1.],
                [-1., 1.],
                [-1., -1.],
            ] {
                let next: Uv = std::array::from_fn(|k| {
                    (uv[k] + [i, j][k] * step[k]).clamp(self.native[k][0], self.native[k][1])
                });
                let d = dist(self.carrier.point(next)?, p);
                if d < better.map_or(far, |b: (Uv, f64)| b.1) {
                    better = Some((next, d));
                }
            }
            match better {
                Some(b) => (uv, far) = b,
                None if step[0] <= 1e-9 * (self.native[0][1] - self.native[0][0]) => break,
                None => step = step.map(|s| 0.5 * s),
            }
        }
        Ok((uv, far))
    }

    /// Whether a point of the carrier belongs to the face; none on its edge.
    fn holds(&self, uv: Uv) -> Result<Option<bool>> {
        let slack = |[a, b]: Uv| 1e-12 * (b - a);
        if (0..2).any(|k| {
            let [a, b] = self.native[k];
            uv[k] < a - slack([a, b]) || uv[k] > b + slack([a, b])
        }) {
            return Ok(Some(false));
        }
        let at = std::array::from_fn(|k| [uv[k].clamp(self.native[k][0], self.native[k][1]); 2]);
        Ok(match self.domain.classify(at, TRIM_CELLS)?.location {
            Location::Inside => Some(true),
            Location::Outside => Some(false),
            Location::Unresolved => None,
        })
    }

    /// Whether a whole cell of the carrier is outside of the face for certain.
    fn lacks(&self, cell: [Uv; 2]) -> Result<bool> {
        let within = std::array::from_fn(|k| {
            let [a, b] = self.native[k];
            cell[k].map(|x| x.clamp(a, b))
        });
        let found = self.domain.classify(within, TRIM_CELLS)?;
        Ok(matches!(found.location, Location::Outside))
    }

    /// Rounding may put a pole beside the border of the surface.
    fn settle(&self, pcurve: &mut Curve) {
        for p in &mut pcurve.control_points {
            for (x, [a, b]) in p.iter_mut().zip(self.native) {
                let near = x.clamp(a, b);
                if (*x - near).abs() <= 1e-9 * (b - a) {
                    *x = near;
                }
            }
        }
    }

    fn outward(&self, uv: Uv) -> Result<V3> {
        let [_, du, dv] = self.carrier.jet(uv)?;
        let n =
            unit(cross(du, dv)).ok_or_else(|| unsupported("A face has no normal on a section"))?;
        Ok(if self.reversed { scale(n, -1.) } else { n })
    }
}

fn piece_of(edge: &Curve, t: f64) -> Result<V3> {
    let [a, b] = edge.domain();
    let p = edge.evaluate_validated(t.clamp(a, b))?.point;
    Ok([p[0], p[1], p[2]])
}

/// Parameters and direction of an edge use at an edge parameter.
fn on_use(model: &Model, coedge: &Coedge, t: f64) -> Result<(Uv, Uv)> {
    let domain = model.edges[coedge.edge].curve.domain();
    let (c, p) = coedge
        .trim()
        .map_or((domain, coedge.pcurve.domain()), |trim| {
            (trim.curve_parameter, trim.pcurve_parameter)
        });
    let s = if coedge.reversed {
        (c[1] - t) / (c[1] - c[0])
    } else {
        (t - c[0]) / (c[1] - c[0])
    };
    // Rounding must not leave the curve at its ends.
    let at = (p[0] + s * (p[1] - p[0])).clamp(p[0], p[1]);
    let value = coedge.pcurve.evaluate(at)?;
    let step = 1e-6 * (p[1] - p[0]);
    let beside = if at + step <= p[1] { step } else { -step };
    let d = match value.d1 {
        Some(d) => [d[0], d[1]],
        None => {
            let q = coedge.pcurve.evaluate(at + beside)?.point;
            [
                (q[0] - value.point[0]) / beside,
                (q[1] - value.point[1]) / beside,
            ]
        }
    };
    Ok(([value.point[0], value.point[1]], d))
}

struct Work<'m> {
    models: [&'m Model; 2],
    sites: [Vec<Site>; 2],
    /// Uses of every edge: face and coedge.
    uses: [Vec<Vec<(usize, &'m Coedge)>>; 2],
    /// Distance at which two points are one.
    snap: f64,
    /// How far an edge may lie from the faces it joins.
    near: f64,
    /// Where an edge of the first solid meets one of the second.
    met: RefCell<BTreeMap<[usize; 2], Vec<Uv>>>,
    casters: [Caster<'m>; 2],
}

/// Whether a point lies inside a closed boundary. A ray along a surface may leave the
/// numbers; another one does not.
fn decided(solid: &Caster, point: V3) -> Result<bool> {
    let mut last = unsupported("No ray decides whether a point lies inside a solid");
    for ray in RAYS {
        match solid.parity(point, ray) {
            Ok(Some(parity)) => return Ok(parity),
            Ok(None) => {}
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl<'m> Work<'m> {
    fn new(models: [&'m Model; 2], tolerance: f64) -> Result<Self> {
        let sites = |m: &Model| -> Result<Vec<Site>> {
            (0..m.faces.len()).map(|f| Site::new(m, f)).collect()
        };
        let uses = models.map(|m| {
            let mut all = vec![Vec::new(); m.edges.len()];
            for (f, face) in m.faces.iter().enumerate() {
                for wire in std::iter::once(&face.outer).chain(&face.holes) {
                    for c in &m.loops[*wire].coedges {
                        all[c.edge].push((f, c));
                    }
                }
            }
            all
        });
        Ok(Self {
            models,
            sites: [sites(models[0])?, sites(models[1])?],
            uses,
            snap: 0.1 * tolerance,
            near: 10. * tolerance,
            met: RefCell::default(),
            casters: models.map(Caster::new),
        })
    }

    /// Whether a point of one solid lies inside the other.
    fn inside(&self, side: usize, point: V3) -> Result<bool> {
        decided(&self.casters[1 - side], point)
    }
}

/// How the boundaries of two solids stand to each other.
pub(crate) enum Boundaries {
    /// No point in common: the result consists of whole solids.
    Apart(Box<Model>),
    /// A point in common is known.
    Meet,
}

/// Whether the boundaries of two solids have a point in common; none if this is not known.
pub(crate) fn boundaries(a: &Model, b: &Model, operation: &str) -> Result<Option<Boundaries>> {
    let single = |m: &Model| m.bodies.len() == 1 && m.shells.len() == 1;
    let closed = |m: &Model| m.shells.iter().all(|s| s.closed);
    if !matches!(operation, "union" | "difference" | "intersection") || !closed(a) || !closed(b) {
        return Ok(None);
    }
    let budget = Budget::new(WORK, 8, u64::MAX)?;
    let mut guard = budget.guard("trimmed-boolean");
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    let work = Work::new([a, b], tolerance)?;
    let contacts = match work.contacts(&mut guard) {
        Ok(found) => found,
        Err(e) if patches::is_touching(&e) => return Ok(Some(Boundaries::Meet)),
        Err(e) => return Err(e),
    };
    if !contacts.nodes.is_empty() || !contacts.shared.is_empty() {
        return Ok(Some(Boundaries::Meet));
    }
    match work.sections(&contacts, &mut guard) {
        Ok(found) if found.is_empty() && !(single(a) && single(b)) => Ok(None),
        Ok(found) if found.is_empty() => {
            let whole = work.apart(operation, tolerance)?;
            Ok(Some(Boundaries::Apart(Box::new(whole))))
        }
        Ok(_) => Ok(Some(Boundaries::Meet)),
        Err(e) if patches::is_touching(&e) => Ok(Some(Boundaries::Meet)),
        Err(e) => Err(e),
    }
}

impl<'m> Work<'m> {
    /// Divide the faces of both solids by the sections and by the edges that touch
    /// them.
    fn cut(
        &self,
        operation: &str,
        contacts: &nodes::Contacts,
        found: Vec<Found>,
        tolerance: f64,
        sides: std::ops::Range<usize>,
        guard: &mut BudgetGuard,
    ) -> Result<(Assembler<'m>, parts::Divided)> {
        let mut asm = Assembler::new(self.models[0], self.models[1], operation)?;
        if !asm.specials.is_empty() {
            return Err(unsupported("An edge is used in part by a face"));
        }
        let keys: Vec<VKey> = (contacts.nodes.iter())
            .map(|n| asm.node(n.point, n.on))
            .collect();
        let mut loops: BTreeMap<usize, VKey> = BTreeMap::new();
        let mut cuts: BTreeMap<(usize, usize), Vec<(usize, Curve)>> = BTreeMap::new();
        // A long section may need more pieces than one curve holds; then it is
        // divided, and only then.
        let mut open: Vec<(Found, usize)> = found.into_iter().rev().map(|f| (f, 0)).collect();
        let mut found = Vec::new();
        let mut tips = 2 * open.len();
        while let Some((f, depth)) = open.pop() {
            let ends = [0, 1].map(|k| match f.ends[k] {
                Tip::Node(i) => keys[i],
                Tip::Loop(i) => {
                    *(loops.entry(i)).or_insert_with(|| VKey::Special(asm.special(f.points[k])))
                }
            });
            let points = ends.map(|k| asm.point_of(asm.chart_key(k)));
            let pair = self.pair(f.faces);
            let written = pair.write(&f.spots, points, f.uv, tolerance, guard);
            let (curve, sides) = match written {
                Ok(written) => written,
                Err(e) if e.code == REPLACE_UNSUPPORTED && depth < 4 && f.spots.len() > 8 => {
                    let [first, second] = f.halves(Tip::Loop(tips));
                    tips += 1;
                    open.extend([(second, depth + 1), (first, depth + 1)]);
                    continue;
                }
                Err(e) => {
                    let [f, g] = f.faces;
                    let message = format!("{} (faces {f} and {g})", e.message);
                    return Err(Error::new(e.code, message));
                }
            };
            let k = asm.push_net(ends, curve);
            for (side, mut pcurve) in sides.into_iter().enumerate() {
                self.sites[side][f.faces[side]].settle(&mut pcurve);
                (cuts.entry((side, f.faces[side])).or_default()).push((k, pcurve));
            }
            found.push(f);
        }
        let parts = divided(self, &asm, &cuts, &found, contacts, sides, guard)?;
        Ok((asm, parts))
    }

    /// The result for two solids whose boundaries have no point in common.
    fn apart(&self, operation: &str, tolerance: f64) -> Result<Model> {
        let [a, b] = self.models;
        let relation = if self.inside(0, a.vertices[0].point)? {
            SpatialRelation::BContainsA
        } else if self.inside(1, b.vertices[0].point)? {
            SpatialRelation::AContainsB
        } else {
            SpatialRelation::Disjoint
        };
        let mut whole = regularized_empty_algebra(a, b, operation, relation)?;
        whole.tolerance_mm = whole.tolerance_mm.max(tolerance);
        Ok(whole)
    }
}

/// The result where every face of a solid stays whole or goes; none for a cavity.
fn untouched(
    [a, b]: [&Model; 2],
    taken: [bool; 2],
    operation: &str,
    tolerance: f64,
) -> Result<Option<Model>> {
    let mut whole = match (taken, operation) {
        ([false, false], _) => return Ok(Some(Model::empty(tolerance)?)),
        ([true, false], _) => a.clone(),
        ([false, true], "union" | "intersection") => b.clone(),
        ([true, true], "union") => crate::boolean_support::separated_union(a, b)?,
        _ => return Ok(None),
    };
    whole.tolerance_mm = whole.tolerance_mm.max(tolerance);
    Ok(Some(whole))
}

/// Whether two solids have no room in common; they may touch.
pub(crate) fn clear(a: &Model, b: &Model) -> Result<bool> {
    let bare = |a: &Model, b: &Model| {
        let budget = Budget::new(WORK, 8, u64::MAX)?;
        let mut guard = budget.guard("trimmed-boolean");
        let tolerance = a.tolerance_mm.max(b.tolerance_mm);
        let work = Work::new([a, b], tolerance)?;
        let contacts = work.contacts(&mut guard)?;
        let found = work.sections(&contacts, &mut guard)?;
        let (_, parts) = work.cut(
            "intersection",
            &contacts,
            found,
            tolerance,
            0..2,
            &mut guard,
        )?;
        Ok(parts.whole("intersection") == Some([false, false]))
    };
    let first = bare(a, b);
    if first.is_err()
        && let Some([a, b]) = touch::drawn([a, b], a.tolerance_mm.max(b.tolerance_mm))?
    {
        return bare(&a, &b);
    }
    first
}

pub(crate) fn boolean(a: &Model, b: &Model, operation: &str, limit: f64) -> Result<Model> {
    if !matches!(operation, "union" | "difference" | "intersection") {
        return Err(unsupported(
            "This operation takes union, difference or intersection",
        ));
    }
    // A sheet has no inside.
    let solid = |m: &Model| {
        let owned = m
            .bodies
            .iter()
            .map(|b| 1 + b.inner_shells.len())
            .sum::<usize>();
        owned == m.shells.len() && m.shells.iter().all(|s| s.closed)
    };
    if !solid(a) || !solid(b) {
        return Err(unsupported("This operation takes closed solids"));
    }
    let fine = a.tolerance_mm.max(b.tolerance_mm);
    let first = searched([a, b], operation, [fine, limit]);
    // Solids placed by numbers of their own meet a little beside each other: neither apart
    // nor in contact. The result says how near its edges are, up to the same limit.
    let Err(error) = &first else { return first };
    let undecided = error.code == "BREP_UNSUPPORTED_OPERATION" && !error.message.contains(PINCHED);
    for step in COARSER.into_iter().filter(|_| undecided) {
        if step * fine > limit * (1. + 1e-9) {
            break;
        }
        match searched([a, b], operation, [step * fine, limit]) {
            Err(e) if e.code == "BREP_UNSUPPORTED_OPERATION" => {}
            done => return done,
        }
    }
    first
}

/// Steps of the tolerance to look again with.
const COARSER: [f64; 2] = [3., 10.];
/// What a result is told that no tolerance changes.
pub(super) const PINCHED: &str = "hold together along a line";

fn searched([a, b]: [&Model; 2], operation: &str, [tolerance, limit]: [f64; 2]) -> Result<Model> {
    match combined([a, b], [a, b], operation, [tolerance, limit]) {
        // Faces that touch where they have no edge get one there.
        Err(e) if e.code == "BREP_UNSUPPORTED_OPERATION" => match touch::drawn([a, b], limit) {
            Ok(Some([one, two])) => combined([&one, &two], [a, b], operation, [tolerance, limit]),
            _ => Err(e),
        },
        done => done,
    }
}

/// The result for two solids; where one of them stays whole it is taken from `given`,
/// which has no edges drawn for the search.
fn combined(
    [a, b]: [&Model; 2],
    given: [&Model; 2],
    operation: &str,
    [tolerance, limit]: [f64; 2],
) -> Result<Model> {
    let budget = Budget::new(WORK, 8, u64::MAX)?;
    let mut guard = budget.guard("trimmed-boolean");
    let tolerance = tolerance.max(a.tolerance_mm).max(b.tolerance_mm);
    let work = Work::new([a, b], tolerance)?;
    let contacts = work.contacts(&mut guard)?;
    let found = work.sections(&contacts, &mut guard)?;
    let single = |m: &Model| m.bodies.len() == 1 && m.shells.len() == 1;
    let none = found.is_empty() && contacts.nodes.is_empty() && contacts.shared.is_empty();
    if none && single(a) && single(b) {
        return work.apart(operation, tolerance);
    }
    let (asm, parts) = work.cut(operation, &contacts, found, tolerance, 0..2, &mut guard)?;
    // Solids that only touch, or touch from inside, stay as they are.
    if let Some(taken) = parts.whole(operation)
        && let Some(whole) = untouched(given, taken, operation, tolerance)?
    {
        return Ok(whole);
    }
    let Some(mut model) = assemble(&work, asm, parts, operation, tolerance, limit, &mut guard)?
    else {
        return Model::empty(tolerance);
    };
    // Every curve is cut to its use and no surface here is periodic, so a trim
    // would only repeat the domains; other commands take such bodies as plain.
    for coedge in model.loops.iter_mut().flat_map(|l| &mut l.coedges) {
        *coedge = Coedge::new(coedge.edge, coedge.reversed, coedge.pcurve.clone());
    }
    crate::solid_audit::audit_measured_solid(&model)?;
    Ok(model)
}
