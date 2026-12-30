//! Edges of one solid that pass through a face of the other or only touch it.
use super::*;

impl Work<'_> {
    /// An edge that turns back beside a node would cross the face there once more, unseen:
    /// its direction at the node then says the opposite of where it goes. So does an edge
    /// that ends there before it has left the face.
    fn touches_there(&self, curve: &Curve, site: &Site, p: V3) -> Result<()> {
        let t = super::contacts::nearest(curve, p)?.0;
        // None beyond the end of a carrier: there is no face to cross there.
        let height = |t: f64| -> Result<Option<f64>> {
            let p = piece_of(curve, t)?;
            let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], site.near(p)?) else {
                return Ok(None);
            };
            let far = dot(sub(p, site.carrier.point(uv)?), site.outward(uv)?);
            Ok(Some(far))
        };
        let [a, b] = curve.domain();
        let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p)?)?;
        let slope = dot(super::contacts::heading(curve, t)?, site.outward(uv)?);
        for way in [-1., 1.] {
            let room = if way < 0. { t - a } else { b - t };
            let mut step = 1e-4 * (b - a);
            while step < room.min(0.05 * (b - a)) {
                match height(t + way * step)? {
                    Some(far) if far.abs() < 100. * self.near => step *= 2.,
                    Some(_) => break,
                    None => {
                        step *= 0.5;
                        break;
                    }
                }
            }
            if step > room {
                let end = piece_of(curve, if way < 0. { a } else { b })?;
                let Ok([uv, _]) = site.carrier.foot(end, [0.; 3], site.near(end)?) else {
                    continue;
                };
                if dist(end, p) > self.snap
                    && height(t + way * room)?.is_some_and(|far| far.abs() <= self.snap)
                    && site.holds(uv)? == Some(true)
                {
                    return Err(unsupported("An edge touches a face instead of crossing it"));
                }
                continue;
            }
            // The rise is a line and a parabola together; they cancel at the other crossing.
            let Some(rise) = height(t + way * step)? else {
                continue;
            };
            let far = dist(piece_of(curve, t + way * step)?, p);
            let line = way * slope * far;
            if rise.abs() > self.near
                && line * rise < 0.
                && far * line.abs() > self.near * (rise - line).abs()
            {
                return Err(unsupported("An edge touches a face instead of crossing it"));
            }
        }
        Ok(())
    }

    /// Nodes of an edge that passes through the carrier of a face.
    pub(super) fn through(
        &self,
        side: usize,
        e: usize,
        g: usize,
        touches: [bool; 2],
        nodes: &mut Vec<Node>,
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let curve = &self.models[side].edges[e].curve;
        let site = &self.sites[1 - side][g];
        let mut range = curve.domain();
        let [a, b] = range;
        // The end itself is a node already.
        for k in 0..2 {
            if touches[k] {
                let speed = dist(piece_of(curve, a)?, piece_of(curve, a.midpoint(b))?).max(1e-9);
                let step = (4. * self.snap / speed).min(0.05) * 0.5 * (b - a);
                range[k] += if k == 0 { step } else { -step };
            }
        }
        let height = 100. * self.near;
        let mut found = piercings((curve, range), site, (&[], height), guard);
        if found.is_err() {
            // It may touch the face where it meets the boundary of that face.
            let mut ends = Vec::new();
            let meetings = self.meetings(side, e, g, guard)?;
            let free = self.free(curve, range, 1 - side, &meetings)?;
            for (s, c, r) in meetings {
                let p = piece_of(curve, s)?;
                let own = self.on_edge(self.models[side], e, s, p);
                let theirs = self.on_edge(self.models[1 - side], c, r, p);
                ends.push((p, own, theirs));
            }
            for (t, uv) in self.grazes(curve, site)? {
                let p = piece_of(curve, t)?;
                let known = ends.iter().any(|x| dist(x.0, p) <= 2. * self.near);
                if !known && let Some(on) = self.place_on(1 - side, g, uv, p)? {
                    ends.push((p, self.on_edge(self.models[side], e, t, p), on));
                }
            }
            let tips = self.models[side].edges[e].vertices;
            let at: Vec<V3> = (ends.iter().map(|x| x.0))
                .chain(
                    (0..2)
                        .filter(|&k| touches[k])
                        .map(|k| self.models[side].vertices[tips[k]].point),
                )
                .collect();
            if !at.is_empty() {
                found = Ok(Vec::new());
                for range in free {
                    let more = piercings((curve, range), site, (&at, height), guard);
                    found = found.and_then(|mut all| {
                        all.extend(more?);
                        Ok(all)
                    });
                }
            }
            if found.is_ok() {
                for (p, ..) in &ends {
                    self.touches_there(curve, site, *p)?;
                }
                for (p, own, theirs) in ends {
                    self.add_node(nodes, p, side, own, theirs)?;
                }
            }
        }
        for (t, uv) in found? {
            let p = piece_of(curve, t)?;
            let own = self.on_edge(self.models[side], e, t, p);
            if let Some(on) = self.place_on(1 - side, g, uv, p)? {
                self.add_node(nodes, p, side, own, on)?;
            }
        }
        Ok(())
    }

    /// Where an edge comes to a face and turns back.
    fn grazes(&self, curve: &Curve, site: &Site) -> Result<Vec<(f64, Uv)>> {
        const PARTS: usize = 64;
        let [a, b] = curve.domain();
        // Its way along the normal of the carrier under it.
        let climb = |t: f64| -> Option<(f64, f64, Uv)> {
            let p = piece_of(curve, t).ok()?;
            let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p).ok()?).ok()?;
            let n = site.outward(uv).ok()?;
            let far = dist(site.carrier.point(uv).ok()?, p);
            Some((dot(super::contacts::heading(curve, t).ok()?, n), far, uv))
        };
        let mut out = Vec::new();
        let mut last = None;
        for i in 0..=PARTS {
            // Off the middle, where an edge is often even.
            let t = a + (b - a) * ((i as f64 + 0.31) / (PARTS as f64 + 0.62));
            let now = climb(t).map(|x| (t, x.0));
            if let (Some((from, up)), Some((to, down))) = (last, now)
                && up * down < 0.
            {
                let mut range = [from, to];
                for _ in 0..60 {
                    let t = range[0].midpoint(range[1]);
                    let Some((slope, ..)) = climb(t) else { break };
                    range[usize::from(slope * up < 0.)] = t;
                }
                let t = range[0].midpoint(range[1]);
                if let Some((_, far, uv)) = climb(t)
                    && far <= self.snap
                {
                    out.push((t, uv));
                }
            }
            last = now;
        }
        Ok(out)
    }

    /// The parts of an edge that do not run along edges of the other solid. Those that do
    /// lie on the face too, and only their ends count.
    fn free(
        &self,
        curve: &Curve,
        range: Uv,
        other: usize,
        meetings: &[(f64, usize, f64)],
    ) -> Result<Vec<Uv>> {
        let mut free = vec![range];
        let edges: BTreeSet<usize> = meetings.iter().map(|m| m.1).collect();
        for edge in edges {
            let along = &self.models[other].edges[edge].curve;
            let mut stops: Vec<f64> = (meetings.iter().filter(|m| m.1 == edge))
                .map(|m| m.0)
                .collect();
            stops.sort_by(f64::total_cmp);
            for w in stops.windows(2) {
                let mut common = w[1] > w[0];
                for part in [0.13, 0.31, 0.5, 0.69, 0.87] {
                    let p = piece_of(curve, w[0] + part * (w[1] - w[0]))?;
                    common = common && nearest(along, p)?.1 <= self.snap;
                }
                if common {
                    free = (free.into_iter())
                        .flat_map(|[a, b]| [[a, b.min(w[0])], [a.max(w[1]), b]])
                        .filter(|[a, b]| a < b)
                        .collect();
                }
            }
        }
        Ok(free)
    }
}
