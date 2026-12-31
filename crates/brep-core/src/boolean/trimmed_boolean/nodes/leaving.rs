//! Which way the sections of two faces leave a point they share.
use super::*;

impl Work<'_> {
    /// Whether a direction points into the part of a face next to a node; none along the
    /// boundary of the face.
    pub(in super::super) fn enters(
        &self,
        side: usize,
        corner: &Corner,
        along: V3,
    ) -> Result<Option<bool>> {
        let Some([from, to]) = corner.sector else {
            return Ok(Some(true));
        };
        let [_, du, dv] = self.sites[side][corner.face].carrier.jet(corner.uv)?;
        let normal =
            unit(cross(du, dv)).ok_or_else(|| unsupported("A face has no normal at a corner"))?;
        let turn = |d: V3| {
            let angle = dot(normal, cross(from, d)).atan2(dot(from, d));
            angle.rem_euclid(std::f64::consts::TAU)
        };
        let mut full = turn(to);
        if full < BESIDE || full > std::f64::consts::TAU - BESIDE {
            // A slit in the face, or a tip of the face with no angle at all.
            let site = &self.sites[side][corner.face];
            let back = add(
                site.carrier.point(corner.uv)?,
                scale(from, -STEPS[0] * site.size()),
            );
            let slit = match site.carrier.foot(back, [0.; 3], corner.uv) {
                Ok([uv, _]) => site.holds(uv)? == Some(true),
                Err(_) => false,
            };
            full = if slit { std::f64::consts::TAU } else { 0. };
        }
        let at = turn(along);
        if at > BESIDE && at < full - BESIDE {
            return Ok(Some(true));
        }
        let beside =
            at <= BESIDE || at >= std::f64::consts::TAU - BESIDE || (at - full).abs() <= BESIDE;
        Ok((!beside).then_some(false))
    }

    /// Whether the section of two faces leaves a node into both of them. Where it starts
    /// along an edge, the first point clear of the edge tells.
    pub(in super::super) fn leaves(
        &self,
        contacts: &Contacts,
        point: V3,
        corners: [&Corner; 2],
        (into, touch): (V3, bool),
    ) -> Result<bool> {
        let told = [
            self.enters(0, corners[0], into)?,
            self.enters(1, corners[1], into)?,
        ];
        if told.contains(&Some(false)) {
            return Ok(false);
        }
        if told == [Some(true); 2] {
            return Ok(true);
        }
        let sites = [0, 1].map(|k| &self.sites[k][corners[k].face]);
        let carriers = sites.map(|s| &s.carrier);
        let size = sites[0].size().min(sites[1].size());
        let mut uv = corners.map(|c| c.uv);
        let pair = self.pair(corners.map(|c| c.face));
        let mut touch = touch;
        for step in STEPS {
            let to = add(point, scale(into, step * size));
            if std::mem::take(&mut touch) {
                uv = pair.feet(uv, to)?;
            }
            let Some(next) = Carrier::across(carriers, uv, to, into)? else {
                return Ok(false);
            };
            uv = next;
            let p = carriers[0].point(uv[0])?;
            if dist(p, to) > 0.2 * step * size {
                return Ok(false);
            }
            let mut clear = true;
            for side in (0..2).filter(|&k| told[k].is_none()) {
                let model = self.models[side];
                for c in boundary(model, corners[side].face) {
                    let edge = &model.edges[c.edge];
                    if edge.degenerate || !self.beside(edge, p) {
                        continue;
                    }
                    if nearest(&edge.curve, p)?.1 <= self.near {
                        clear = false;
                        // The edge itself is the section, however short it is.
                        if (contacts.lying).contains(&(side, c.edge, corners[1 - side].face)) {
                            return Ok(false);
                        }
                    }
                }
            }
            if clear {
                return Ok(
                    sites[0].holds(uv[0])? == Some(true) && sites[1].holds(uv[1])? == Some(true)
                );
            }
        }
        // It runs along the edge, which is known to both solids.
        Ok(false)
    }

    /// The sections that leave every node, by pairs of faces, and the nodes where two
    /// faces have one tangent plane.
    pub(in super::super) fn ends(&self, contacts: &Contacts) -> Result<(Leaving, Touches)> {
        let mut out = Leaving::new();
        let mut touches = Touches::new();
        for (i, node) in contacts.nodes.iter().enumerate() {
            let [first, second] = [self.corners(0, node)?, self.corners(1, node)?];
            for a in &first {
                for b in &second {
                    let faces = [a.face, b.face];
                    if contacts.shared.contains_key(&faces) {
                        continue;
                    }
                    if a.tip.is_some() || b.tip.is_some() {
                        let (side, tip) = if a.tip.is_some() {
                            (0, [a, b])
                        } else {
                            (1, [b, a])
                        };
                        if self.tip_is_drawn(side, tip)? {
                            touches.entry(faces).or_default().push(node.point);
                            continue;
                        }
                        return Err(unsupported("The tip of a surface lies on the other solid"));
                    }
                    let n = self.sites[0][a.face].outward(a.uv)?;
                    let m = self.sites[1][b.face].outward(b.uv)?;
                    let across = cross(n, m);
                    let touch = norm(across) < TANGENT;
                    let ways = if touch {
                        if self.sites[0][a.face].carrier.is_plane()
                            && self.sites[1][b.face].carrier.is_plane()
                        {
                            continue;
                        }
                        touches.entry(faces).or_default().push(node.point);
                        self.saddle([a, b], n)?
                    } else {
                        vec![scale(across, 1. / norm(across))]
                    };
                    for into in ways.into_iter().flat_map(|d| [d, scale(d, -1.)]) {
                        if self.leaves(contacts, node.point, [a, b], (into, touch))? {
                            out.entry(faces).or_default().push(End {
                                hit: i,
                                point: node.point,
                                uv: [a.uv, b.uv],
                                into,
                                touch,
                                used: false,
                            });
                        }
                    }
                }
            }
        }
        Ok((out, touches))
    }

    /// The two lines along which faces with one tangent plane cross at a node: there the
    /// surfaces bend alike. None where one stays on one side of the other.
    pub(in super::super) fn saddle(&self, corners: [&Corner; 2], n: V3) -> Result<Vec<V3>> {
        let Some([x, y]) = frame([0.; 3], n, false).map(|f| f.across) else {
            return Ok(Vec::new());
        };
        // How much each surface rises over the plane, as half a quadratic form.
        let mut form = [0.; 3];
        for (side, corner) in corners.into_iter().enumerate() {
            let carrier = &self.sites[side][corner.face].carrier;
            let Some(own) = bending(carrier, corner.uv, n, [x, y])? else {
                return Ok(Vec::new());
            };
            for (f, o) in form.iter_mut().zip(own) {
                *f += if side == 0 { o } else { -o };
            }
        }
        let [a, b, c] = form;
        let middle = a.midpoint(c);
        let spread = (0.5 * (a - c)).hypot(b);
        // Along the main directions it rises by these amounts.
        let (high, low) = (middle + spread, middle - spread);
        let size = self.sites[0][corners[0].face].size();
        let size = size.min(self.sites[1][corners[1].face].size());
        if high.max(-low) * size < ALIKE {
            return self.higher(corners, n, [x, y], size);
        }
        if high <= 0. || low >= 0. || high.min(-low) < SADDLE * high.max(-low) {
            return Ok(Vec::new());
        }
        let first = 0.5 * b.atan2(0.5 * (a - c));
        let aside = (high / -low).sqrt().atan();
        Ok([first + aside, first - aside]
            .map(|angle| add(scale(x, angle.cos()), scale(y, angle.sin())))
            .to_vec())
    }

    /// The same for faces that also bend alike at the node: the height of one over the other
    /// changes its sign there on the way around the node.
    fn higher(&self, corners: [&Corner; 2], n: V3, [x, y]: [V3; 2], size: f64) -> Result<Vec<V3>> {
        const AROUND: usize = 72;
        let carriers = [0, 1].map(|k| &self.sites[k][corners[k].face].carrier);
        let node = carriers[0].point(corners[0].uv)?;
        let way = |angle: f64| add(scale(x, angle.cos()), scale(y, angle.sin()));
        // None beyond the end of a surface.
        let height = |angle: f64, reach: f64| -> Option<f64> {
            let p = add(node, scale(way(angle), reach));
            let ends = [-reach, reach].map(|h| add(p, scale(n, h)));
            let up = Curve {
                degree: 1,
                knots: vec![0., 0., 1., 1.],
                control_points: ends.map(|p| p.to_vec()).to_vec(),
                weights: vec![1.; 2],
                periodic: false,
            };
            let mut over = [0.; 2];
            for k in [0, 1] {
                over[k] = 2. * reach * carriers[k].pierced(&up, (0.5, corners[k].uv)).ok()??.0;
            }
            Some(over[0] - over[1])
        };
        let turn = std::f64::consts::TAU / AROUND as f64;
        // Seen from two distances, the direction at the node itself follows.
        let zeros = |reach: f64| -> Vec<f64> {
            let told: Vec<_> = (0..=AROUND)
                .map(|i| (i as f64 + 0.31) * turn)
                .map(|a| (a, height(a, reach).filter(|h| h.abs() > self.near * 1e-3)))
                .collect();
            let mut out = Vec::new();
            for w in told.windows(2) {
                let ((from, Some(low)), (to, Some(up))) = (w[0], w[1]) else {
                    continue;
                };
                if low * up > 0. {
                    continue;
                }
                let mut range = [from, to];
                for _ in 0..50 {
                    let a = range[0].midpoint(range[1]);
                    let Some(h) = height(a, reach) else { break };
                    range[usize::from(h * low < 0.)] = a;
                }
                out.push(range[0].midpoint(range[1]));
            }
            out
        };
        let (far, close) = (zeros(0.04 * size), zeros(0.02 * size));
        // Along an edge that both faces hold the heights only fall to zero; what changes its
        // sign there at one distance does not at the other.
        let ways: Vec<V3> = (close.iter())
            .filter_map(|c| {
                let f = far.iter().find(|f| (*f - c).abs() < 0.5 * turn)?;
                Some(way(2. * c - f))
            })
            .collect();
        // Every line is walked both ways by the caller.
        let mut lines: Vec<V3> = Vec::new();
        for d in ways {
            if lines.iter().all(|l| dot(*l, d) > -1. + 1e-6) {
                lines.push(d);
            }
        }
        Ok(lines)
    }

    /// Edges of two faces that lie on the carrier of the other one.
    pub(in super::super) fn common(&self, contacts: &Contacts, faces: [usize; 2]) -> Vec<&Curve> {
        let mut out = Vec::new();
        for side in 0..2 {
            for c in boundary(self.models[side], faces[side]) {
                if contacts.lying.contains(&(side, c.edge, faces[1 - side])) {
                    out.push(&self.models[side].edges[c.edge].curve);
                }
            }
        }
        out
    }

    /// Faces of the other solid on the carrier of a face, with their sense.
    pub(in super::super) fn partners(
        contacts: &Contacts,
        side: usize,
        face: usize,
    ) -> Vec<(usize, bool)> {
        (contacts.shared.iter())
            .filter(|(faces, _)| faces[side] == face)
            .map(|(faces, same)| (faces[1 - side], *same))
            .collect()
    }
}

/// Second derivatives of a surface over its tangent plane, in the directions `across`.
fn bending(carrier: &Carrier, uv: Uv, n: V3, across: [V3; 2]) -> Result<Option<[f64; 3]>> {
    const STEP: f64 = 1e-5;
    let [_, du, dv] = carrier.jet(uv)?;
    let (a, b, c) = (dot(du, du), dot(du, dv), dot(dv, dv));
    let det = a * c - b * b;
    let normal = |uv: Uv| -> Option<V3> {
        let [_, du, dv] = carrier.jet(uv).ok()?;
        let m = unit(cross(du, dv))?;
        Some(if dot(m, n) < 0. { scale(m, -1.) } else { m })
    };
    let Some(here) = normal(uv).filter(|_| det > 0.) else {
        return Ok(None);
    };
    let size = STEP * a.max(c).sqrt();
    let mut rows = [[0.; 2]; 2];
    for (row, d) in rows.iter_mut().zip(across) {
        let (r, s) = (dot(du, d), dot(dv, d));
        let w = [(r * c - s * b) / det, (s * a - r * b) / det];
        let to = |h: f64| normal([uv[0] + h * w[0], uv[1] + h * w[1]]);
        // At the end of the carrier only one side is left.
        let turned = match (to(size), to(-size)) {
            (Some(p), Some(m)) => scale(sub(p, m), 0.5 / size),
            (Some(p), None) => scale(sub(p, here), 1. / size),
            (None, Some(m)) => scale(sub(here, m), 1. / size),
            (None, None) => return Ok(None),
        };
        *row = across.map(|e| -dot(turned, e));
    }
    Ok(Some([
        rows[0][0],
        rows[0][1].midpoint(rows[1][0]),
        rows[1][1],
    ]))
}
