//! The tip of a cone on a flat face of the other solid. The plane meets the cone
//! along its straight lines through the tip, so edges are drawn along these, and
//! the general way finds edges on a face with a common corner.
use super::nodes::{Corner, On, plane_at};
use super::*;
use crate::{Edge, FaceUse, Loop};
use nurbs_core::surface::Axis;

const SAMPLES: usize = 48;

/// Where a face comes to a tip: the place of the closed edge in its outline.
pub(super) struct TipLine {
    pub(super) side: usize,
    pub(super) face: usize,
    slot: usize,
    /// Parameter along the closed edge.
    at: f64,
}

/// A line of a face out of its tip: parameters at the tip and its direction.
type Way = (Uv, V3);

impl Work<'_> {
    /// Direction in which a face leaves its tip at some parameters of it.
    fn ray(&self, side: usize, face: usize, uv: Uv) -> Result<V3> {
        let site = &self.sites[side][face];
        let jet = site.carrier.jet(uv)?;
        let k = usize::from(norm(jet[2]) > norm(jet[1]));
        let [a, b] = site.native[k];
        let sign = if uv[k] > a.midpoint(b) { -1. } else { 1. };
        unit(jet[k + 1])
            .map(|d| scale(d, sign))
            .ok_or_else(|| unsupported("A tip of a face has no direction"))
    }

    /// The lines of a tip in a plane, without those at the edges beside it.
    pub(super) fn tip_ways(
        &self,
        side: usize,
        face: usize,
        [from, to]: [Uv; 2],
        normal: V3,
    ) -> Result<Vec<Way>> {
        let uv = |s: f64| std::array::from_fn(|k| from[k] + s * (to[k] - from[k]));
        let high = |s: f64| Ok::<_, Error>(dot(self.ray(side, face, uv(s))?, normal));
        let size = self.sites[side][face].size();
        let ends = [self.ray(side, face, from)?, self.ray(side, face, to)?];
        let mut out = Vec::new();
        let mut last: (f64, f64) = (0., high(0.)?);
        for i in 1..=SAMPLES {
            let s = i as f64 / SAMPLES as f64;
            let next = (s, high(s)?);
            if last.1 * next.1 <= 0. && (last.1 != 0. || next.1 != 0.) {
                let (mut low, mut top) = (last.0, next.0);
                let rising = next.1 > last.1;
                for _ in 0..60 {
                    let middle = low.midpoint(top);
                    if (high(middle)? > 0.) == rising {
                        top = middle;
                    } else {
                        low = middle;
                    }
                }
                let s = low.midpoint(top);
                let way = self.ray(side, face, uv(s))?;
                let known = (ends.iter().copied())
                    .chain(out.iter().map(|w: &Way| w.1))
                    .any(|d| dist(d, way) * size <= self.near);
                if !known {
                    out.push((uv(s), way));
                }
            }
            last = next;
        }
        Ok(out)
    }

    /// Whether every section through a tip is an edge already.
    pub(super) fn tip_is_drawn(&self, side: usize, tip: [&Corner; 2]) -> Result<bool> {
        let [own, other] = tip;
        let site = &self.sites[1 - side][other.face];
        let Some(range) = own
            .tip
            .filter(|_| other.tip.is_none() && site.carrier.is_plane())
        else {
            return Ok(false);
        };
        let (_, normal) = plane_at(site)?;
        for (_, way) in self.tip_ways(side, own.face, range, normal)? {
            if self.enters(1 - side, other, way)? != Some(false) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The next line to draw out of a tip.
    pub(super) fn tip_line(&self) -> Result<Option<TipLine>> {
        for side in 0..2 {
            let model = self.models[side];
            for (face, record) in model.faces.iter().enumerate() {
                for (slot, c) in model.loops[record.outer].coedges.iter().enumerate() {
                    let edge = &model.edges[c.edge];
                    if !edge.degenerate {
                        continue;
                    }
                    let p = model.vertices[edge.vertices[0]].point;
                    let range = ends_of(c)?;
                    for (g, site) in self.sites[1 - side].iter().enumerate() {
                        if !site.carrier.is_plane() || !site.meets(p, p, self.snap) {
                            continue;
                        }
                        let (o, normal) = plane_at(site)?;
                        let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p)?)?;
                        if dot(sub(p, o), normal).abs() > self.snap {
                            continue;
                        }
                        let Some(on) = self.place_on(1 - side, g, uv, p)? else {
                            continue;
                        };
                        if !self.is_cone(side, face, p)? {
                            continue;
                        }
                        // Beside an edge of the other solid only one half may be there; a
                        // line too many does no harm.
                        if matches!(on, On::Vertex(_)) {
                            continue;
                        }
                        if let Some((at, _)) = self.tip_ways(side, face, range, normal)?.first() {
                            let k = usize::from(range[0][0] == range[1][0]);
                            let [a, b] = c.pcurve.domain();
                            let share = (at[k] - range[0][k]) / (range[1][k] - range[0][k]);
                            return Ok(Some(TipLine {
                                side,
                                face,
                                slot,
                                at: a + share * (b - a),
                            }));
                        }
                    }
                }
            }
        }
        Ok(None)
    }

    fn is_cone(&self, side: usize, face: usize, tip: V3) -> Result<bool> {
        use nurbs_core::analysis::analytic_recognition::AnalyticPrimitive as Figure;
        Ok(match self.figure(side, face)?.map(|f| f.primitive()) {
            Some(Figure::Cone { apex, .. }) => dist(apex, tip) <= self.near,
            _ => false,
        })
    }
}

fn point_of(curve: &Curve, t: f64) -> Result<Uv> {
    let [a, b] = curve.domain();
    let p = curve.evaluate(t.clamp(a, b))?.point;
    Ok([p[0], p[1]])
}

/// Parameters at both ends of an edge use.
pub(super) fn ends_of(c: &Coedge) -> Result<[Uv; 2]> {
    let range = (c.trim()).map_or(c.pcurve.domain(), |trim| trim.pcurve_parameter);
    Ok([
        point_of(&c.pcurve, range[0])?,
        point_of(&c.pcurve, range[1])?,
    ])
}

/// Divide a face along the straight line out of its tip.
pub(super) fn parted(model: &Model, line: &TipLine) -> Result<Model> {
    let other_way = || unsupported("The line out of a tip does not divide its face simply");
    let record = &model.faces[line.face];
    let wire = &model.loops[record.outer].coedges;
    let tip = &wire[line.slot];
    let ends = ends_of(tip)?;
    // The closed edge runs along one parameter, the line along the other.
    let k = usize::from(ends[0][0] == ends[1][0]);
    if !record.holes.is_empty() || ends[0][1 - k] != ends[1][1 - k] || tip.trim().is_some() {
        return Err(other_way());
    }
    let start = point_of(&tip.pcurve, line.at)?;
    // The one place where the line leaves the face again.
    let mut found = Vec::new();
    for step in 1..wire.len() {
        let slot = (line.slot + step) % wire.len();
        let c = &wire[slot];
        if c.trim().is_some() {
            return Err(other_way());
        }
        let [a, b] = c.pcurve.domain();
        let over = |i: usize| {
            Ok::<_, Error>({
                let t = a + (b - a) * i as f64 / SAMPLES as f64;
                (t, point_of(&c.pcurve, t)?[k] > start[k])
            })
        };
        let mut last = over(0)?;
        for i in 1..=SAMPLES {
            let next = over(i)?;
            if next.1 != last.1 {
                let [mut low, mut high] = [last.0, next.0];
                for _ in 0..60 {
                    let middle = low.midpoint(high);
                    if (point_of(&c.pcurve, middle)?[k] > start[k]) == last.1 {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                found.push((slot, low.midpoint(high)));
            }
            last = next;
        }
    }
    let &[(slot, t)] = &found[..] else {
        return Err(other_way());
    };
    let c = &wire[slot];
    let end = point_of(&c.pcurve, t)?;
    let foot = record.surface.evaluate(end[0], end[1])?.point;
    let near = model.tolerance_mm;
    let edge = &model.edges[c.edge];
    if let Some(&v) = (edge.vertices.iter()).find(|v| dist(model.vertices[**v].point, foot) <= near)
    {
        return cut(model, line, [start, end], v);
    }
    let [a, b] = c.pcurve.domain();
    let [lo, hi] = edge.curve.domain();
    let share = (t - a) / (b - a);
    let share = if c.reversed { 1. - share } else { share };
    let split = with_vertex(model, c.edge, lo + share * (hi - lo))?;
    let v = split.vertices.len() - 1;
    cut(&split, line, [start, end], v)
}

fn cut(model: &Model, line: &TipLine, [start, end]: [Uv; 2], foot: usize) -> Result<Model> {
    let record = model.faces[line.face].clone();
    let mut wire = model.loops[record.outer].coedges.clone();
    let tip = (wire.iter())
        .position(|c| {
            model.edges[c.edge].degenerate && {
                let [a, b] = c.pcurve.domain();
                line.at > a
                    && line.at < b
                    && ends_of(c).is_ok_and(|e| {
                        (0..2).any(|k| {
                            (start[k] - e[0][k]) * (start[k] - e[1][k]) < 0.
                                && start[1 - k] == e[0][1 - k]
                        })
                    })
            }
        })
        .ok_or_else(|| unsupported("The tip of a face is not found again"))?;
    wire.rotate_left(tip);
    let k =
        usize::from(start[0] == end[0] || (start[0] - end[0]).abs() < (start[1] - end[1]).abs());
    // The line of the surface at one parameter, between the tip and the far edge.
    let across = if k == 0 { Axis::V } else { Axis::U };
    let along = if k == 0 { Axis::U } else { Axis::V };
    let (low, high) = (start[k].min(end[k]), start[k].max(end[k]));
    let domains = crate::direct_edit::replace::section::domains(&record.surface);
    let fixed = start[1 - k];
    let rest = if fixed < domains[1 - k][0].midpoint(domains[1 - k][1]) {
        [fixed, domains[1 - k][1]]
    } else {
        [domains[1 - k][0], fixed]
    };
    let first = rest[0] == fixed;
    let strip = (record
        .surface
        .edit_axis(across, |c| c.trim(rest[0], rest[1])))?
    .edit_axis(along, |c| c.trim(low, high))?;
    let (nu, nv) = (strip.control_points.len(), strip.control_points[0].len());
    let row = |i: usize| match (k, first) {
        (0, true) => (i, 0),
        (0, false) => (i, nv - 1),
        (_, true) => (0, i),
        (_, false) => (nu - 1, i),
    };
    let count = if k == 0 { nu } else { nv };
    let (degree, knots) = if k == 0 {
        (strip.degree_u, strip.knots_u.clone())
    } else {
        (strip.degree_v, strip.knots_v.clone())
    };
    let curve = Curve {
        degree,
        knots,
        control_points: (0..count)
            .map(|i| strip.control_points[row(i).0][row(i).1].clone())
            .collect(),
        weights: (0..count)
            .map(|i| strip.weights[row(i).0][row(i).1])
            .collect(),
        periodic: false,
    };
    let far: Uv = std::array::from_fn(|i| if i == k { end[k] } else { fixed });
    let straight = |a: Uv, b: Uv| Curve {
        degree: 1,
        knots: vec![low, low, high, high],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    };
    let mut out = model.clone();
    let tip = wire[0].clone();
    let closed = out.edges[tip.edge].clone();
    let at_tip = closed.vertices[0];
    let outward = start[k] < end[k];
    let ruled = out.edges.len();
    out.edges.push(Edge {
        degenerate: false,
        vertices: if outward {
            [at_tip, foot]
        } else {
            [foot, at_tip]
        },
        curve,
    });
    out.edges.push(closed);
    let leaves = |c: &Coedge| {
        let edge = &model.edges[c.edge];
        !edge.degenerate && edge.vertices[usize::from(c.reversed)] == foot
    };
    let turn = wire
        .iter()
        .position(leaves)
        .ok_or_else(|| unsupported("The line out of a tip misses the outline of the face"))?;
    let [a, b] = tip.pcurve.domain();
    let mut one = vec![
        Coedge::new(tip.edge, tip.reversed, tip.pcurve.trim(a, line.at)?),
        Coedge::new(ruled, !outward, straight(start, far)),
    ];
    one.extend_from_slice(&wire[turn..]);
    let mut two = vec![Coedge::new(
        ruled + 1,
        tip.reversed,
        tip.pcurve.trim(line.at, b)?,
    )];
    two.extend_from_slice(&wire[1..turn]);
    two.push(Coedge::new(ruled, outward, straight(far, start)));
    out.loops[record.outer].coedges = one;
    out.loops.push(Loop { coedges: two });
    let mut second = record;
    second.outer = out.loops.len() - 1;
    out.faces.push(second);
    let fresh = out.faces.len() - 1;
    for shell in &mut out.shells {
        if let Some(reversed) = (shell.faces.iter())
            .find(|u| u.face == line.face)
            .map(|u| u.reversed)
        {
            shell.faces.push(FaceUse {
                face: fresh,
                reversed,
            });
        }
    }
    out.inherit_topology_ids(&[model]);
    out.validate()?;
    Ok(out)
}

#[cfg(feature = "codec")]
fn with_vertex(model: &Model, edge: usize, at: f64) -> Result<Model> {
    Ok(crate::healing::split_edge(model, edge, at)?.0)
}

/// Edges are divided only together with their reports.
#[cfg(not(feature = "codec"))]
fn with_vertex(_: &Model, _: usize, _: f64) -> Result<Model> {
    Err(unsupported("A line out of a tip divides an edge"))
}
