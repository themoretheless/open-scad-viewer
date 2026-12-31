//! Outlines of the holes of a shell and their sides.
use super::*;
use crate::healing::edge_sew::Use;

/// A side of the hole in the direction of its outline.
pub(super) struct Side<'a> {
    pub(super) edge: usize,
    /// Whether the outline runs against the edge.
    pub(super) against: bool,
    pub(super) curve: &'a Curve,
    /// The neighbour, its line under the edge and whether they run against the outline.
    pub(super) surface: &'a Surface,
    pub(super) pcurve: &'a Curve,
    /// Part of that line that belongs to the edge.
    pub(super) window: Uv,
    pub(super) inward: bool,
}

/// A place on the outline.
pub(super) struct Look {
    pub(super) point: V3,
    pub(super) along: V3,
    /// Out of the shell, from the neighbour.
    pub(super) normal: Option<V3>,
}

impl<'a> Side<'a> {
    pub(super) fn of(model: &'a Model, table: &[Vec<Use>], edge: usize) -> Self {
        let only = &table[edge][0];
        let own = &model.loops[only.wire].coedges[only.slot];
        let curve = &model.edges[edge].curve;
        let trim = own.trim().filter(|t| t.curve_parameter == curve.domain());
        Side {
            edge,
            window: trim.map_or(own.pcurve.domain(), |t| t.pcurve_parameter),
            against: !(own.reversed ^ only.face_reversed),
            curve,
            surface: &model.faces[only.face].surface,
            pcurve: &own.pcurve,
            inward: only.face_reversed,
        }
    }

    /// A place by the share of the way along the outline.
    pub(super) fn look(&self, share: f64) -> Result<Look> {
        let inside = |c: &Curve, s: f64| {
            let [a, b] = c.domain();
            if s >= 1. { b } else { a + s * (b - a) }
        };
        let own = if self.against { 1. - share } else { share };
        let t = inside(self.curve, own);
        let value = self.curve.evaluate_validated(t)?;
        let mut along = value.d1.as_deref().map_or([0.; 3], at);
        if norm(along) == 0. {
            let step = if own > 0.5 { own - 1e-6 } else { own + 1e-6 };
            let next = self.curve.evaluate_validated(inside(self.curve, step))?;
            along = mul(
                sub(at(&next.point), at(&value.point)),
                (step - own).signum(),
            );
        }
        // In the shell the neighbour runs against the hole; one that is turned
        // round in it has its own line along the hole.
        let own = if self.inward { share } else { 1. - share };
        let [a, b] = self.window;
        let t = if own >= 1. { b } else { a + own * (b - a) };
        let uv = self.pcurve.evaluate_validated(t)?.point;
        let ends = [&self.surface.knots_u, &self.surface.knots_v].map(|k| [k[0], k[k.len() - 1]]);
        let normal = |uv: Uv| -> Option<V3> {
            // Rounding may put a place at the rim a little beyond it.
            let uv = [0, 1].map(|k| uv[k].clamp(ends[k][0], ends[k][1]));
            let (du, dv) =
                (self.surface.evaluate_validated(uv[0], uv[1]).ok()?).first_derivatives()?;
            let n = unit(cross(du, dv))?;
            Some(if self.inward { mul(n, -1.) } else { n })
        };
        Ok(Look {
            point: at(&value.point),
            along: mul(along, if self.against { -1. } else { 1. }),
            normal: normal([uv[0], uv[1]]),
        })
    }
}

/// Edges of a hole and its shell. A ring of edges round a piece that stays in the
/// middle comes after the outer one.
pub(super) struct Outline {
    pub(super) shell: usize,
    /// Shells of the rings.
    pub(super) others: BTreeSet<usize>,
    pub(super) rings: Vec<Vec<usize>>,
    /// Whether they come back to where they start.
    pub(super) whole: bool,
}

/// Outlines of the holes, in the direction in which a new face runs round them.
pub(super) fn outlines(model: &Model, wanted: &Wanted<'_>) -> Result<Vec<Outline>> {
    let table = use_table(model)?;
    let mut free = BTreeMap::new();
    for (i, edge) in model.edges.iter().enumerate() {
        let [only] = &table[i][..] else { continue };
        if edge.degenerate || wanted.edges.is_some_and(|p| !p.contains(&i)) {
            continue;
        }
        let against = !(model.loops[only.wire].coedges[only.slot].reversed ^ only.face_reversed);
        let [a, b] = edge.vertices;
        let ends = if against { [b, a] } else { [a, b] };
        free.insert(i, (ends, only.shell));
    }
    let region = |edge: usize| wanted.regions.and_then(|r| r.get(&edge));
    let mut out = Vec::new();
    while let Some((&first, &([start, mut end], shell))) = free.iter().next() {
        free.remove(&first);
        let mut ring = vec![first];
        let mut whole = true;
        while end != start {
            let mut next = (free.iter()).filter(|(e, (ends, s))| {
                ends[0] == end && *s == shell && region(**e) == region(first)
            });
            let (Some((&edge, &(ends, _))), None) = (next.next(), next.next()) else {
                whole = false;
                break;
            };
            free.remove(&edge);
            ring.push(edge);
            end = ends[1];
        }
        out.push(Outline {
            shell,
            others: BTreeSet::from([shell]),
            rings: vec![ring],
            whole,
        });
    }
    Ok(out)
}

fn turn(a: Uv, b: Uv, c: Uv) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether a place lies in a closed line of places.
pub(super) fn inside(ring: &[Uv], p: Uv) -> bool {
    let n = ring.len();
    let mut out = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            out ^= (turn(a, b, p) > 0.) == (b[1] > a[1]);
        }
    }
    out
}

/// Whether closed lines bound one region: none crosses itself or another one, the first
/// runs round it and the others lie in the first, side by side and the other way round.
pub(super) fn lies(rings: &[Vec<Uv>]) -> bool {
    let all: Vec<(usize, usize, [Uv; 2])> = (rings.iter().enumerate())
        .flat_map(|(r, ring)| {
            (0..ring.len()).map(move |i| (r, i, [ring[i], ring[(i + 1) % ring.len()]]))
        })
        .collect();
    for (n, &(r, i, [a, b])) in all.iter().enumerate() {
        for &(q, j, [c, d]) in &all[n + 1..] {
            if r == q && (j == i + 1 || i == 0 && j == rings[r].len() - 1) {
                continue;
            }
            // Pieces of one straight line lie apart along it.
            let apart =
                |k: usize| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k]);
            let clear = apart(0)
                || apart(1)
                || turn(a, b, c) * turn(a, b, d) > 0.
                || turn(c, d, a) * turn(c, d, b) > 0.;
            if !clear {
                return false;
            }
        }
    }
    let area = |ring: &[Uv]| -> f64 {
        (0..ring.len())
            .map(|i| turn(ring[0], ring[i], ring[(i + 1) % ring.len()]))
            .sum()
    };
    area(&rings[0]) > 0.
        && (1..rings.len()).all(|r| {
            area(&rings[r]) < 0.
                && (0..rings.len()).all(|q| q == r || inside(&rings[q], rings[r][0]) == (q == 0))
        })
}

/// Outlines in one plane, one inside the other, are the edges of one face with holes.
/// Those around one region may be asked to be.
pub(super) fn together(
    model: &Model,
    found: Vec<Outline>,
    wanted: &Wanted<'_>,
) -> Result<Vec<Outline>> {
    let table = use_table(model)?;
    // Places along each outline and twice its area.
    let mut known = Vec::new();
    for outline in &found {
        let mut points = Vec::new();
        for &edge in &outline.rings[0] {
            let side = Side::of(model, &table, edge);
            for i in 0..LOOKS {
                points.push(side.look(i as f64 / LOOKS as f64)?.point);
            }
        }
        let round = (0..points.len()).fold([0.; 3], |m, i| {
            let [a, b] = [points[i], points[(i + 1) % points.len()]];
            add(m, cross(sub(a, points[0]), sub(b, points[0])))
        });
        known.push((points, round));
    }
    let near = 10. * model.tolerance_mm;
    let owned: BTreeSet<usize> = (model.bodies.iter())
        .flat_map(|b| std::iter::once(b.outer_shell).chain(b.inner_shells.iter().copied()))
        .collect();
    let holds = |outer: usize, inner: usize| -> bool {
        let ((points, round), (own, back)) = (&known[outer], &known[inner]);
        // A pocket whose top is open is a sheet of its own.
        let loose = |x: &Outline| wanted.regions.is_none() && !owned.contains(&x.shell);
        let same = |x: &Outline, y: &Outline| {
            x.whole && y.whole && (x.shell == y.shell || (loose(x) && loose(y)))
        };
        if outer == inner || !same(&found[outer], &found[inner]) || norm(*round) <= norm(*back) {
            return false;
        }
        if let (true, Some(regions)) = (wanted.round, wanted.regions) {
            let of = |o: usize| regions.get(&found[o].rings[0][0]);
            return of(outer).is_some() && of(outer) == of(inner);
        }
        let (Some(z), Some(x)) = (unit(*round), unit(sub(points[1], points[0]))) else {
            return false;
        };
        let level = |p: &V3| dot(z, sub(*p, points[0])).abs() <= near;
        let y = cross(z, x);
        let place =
            |all: &[V3]| -> Vec<Uv> { all.iter().map(|p| [dot(x, *p), dot(y, *p)]).collect() };
        points.iter().chain(own).all(level) && lies(&[place(points), place(own)])
    };
    let of: Vec<Option<usize>> = (0..found.len())
        .map(|i| {
            (0..found.len()).filter(|o| holds(*o, i)).min_by(|a, b| {
                let size = |o: usize| norm(known[o].1);
                // The next one around it in a plane; the largest of a region.
                let order = size(*a).total_cmp(&size(*b));
                if wanted.round { order.reverse() } else { order }
            })
        })
        .collect();
    // What lies in a hole of a face is a face of its own, such as the top of a pin.
    let size = |o: usize| norm(known[o].1);
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|a, b| size(*b).total_cmp(&size(*a)));
    let mut hole = vec![false; found.len()];
    for &i in &order {
        hole[i] = of[i].is_some_and(|o| !hole[o]);
    }
    let mut out: Vec<Option<Outline>> = found.into_iter().map(Some).collect();
    for (i, outer) in of.into_iter().enumerate() {
        if hole[i]
            && let Some(outer) = outer
            && let Some(inner) = out[i].take()
            && let Some(outer) = &mut out[outer]
        {
            outer.rings.extend(inner.rings);
            outer.others.insert(inner.shell);
        }
    }
    Ok(out.into_iter().flatten().collect())
}
