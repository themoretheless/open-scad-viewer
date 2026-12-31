//! Meetings along an edge: a cavity whose seam lies in a wall stands half outside, though
//! each of its faces stays on one side; and flat faces that share only a corner of theirs.
use super::*;

/// Places of an edge at which it is looked at.
const PLACES: [f64; 7] = [0.5, 0.21, 0.79, 0.07, 0.93, 0.36, 0.64];
/// How many pairs of pieces are cut before faces are told apart another way.
const PARTS: usize = 256;
/// The largest sine of the angle between faces that go on into each other.
const SMOOTH: f64 = 1e-2;
/// The farthest look aside of an edge, as a part of its length.
const ASIDE: f64 = 0.05;

impl Pair<'_> {
    /// Where a part of the outline of one face runs inside of the other, for faces on one
    /// figure or on parallel planes. The faces lie on each other beside it.
    pub(super) fn rim_lying(&self, face: usize, guard: &mut BudgetGuard) -> Result<Option<V3>> {
        let (own, other) = (self.faces[1 - face], self.faces[face]);
        let near = self.tolerance;
        for e in own.edges.difference(&other.edges) {
            let edge = &self.model.edges[*e];
            let (from, to) = nodes::reach(&edge.curve);
            if edge.degenerate || !other.site.meets(from, to, near) {
                continue;
            }
            let mut marks = edge.curve.domain().to_vec();
            for f in &other.edges {
                let rim = &self.model.edges[*f];
                let (low, high) = nodes::reach(&rim.curve);
                let far = (0..3).any(|k| low[k] > to[k] + near || high[k] < from[k] - near);
                if !far && !rim.degenerate {
                    let met = contacts(&edge.curve, &rim.curve, near, guard)?;
                    marks.extend(met.iter().map(|x| x[0]));
                }
            }
            marks.sort_by(f64::total_cmp);
            for w in marks.windows(2) {
                let p = moving(&edge.curve, w[0].midpoint(w[1]))?.0;
                let (foot, far) = other.site.closest(p)?;
                if far <= near && other.site.holds(foot)? == Some(true) && self.away(p)? {
                    return Ok(Some(p));
                }
            }
        }
        Ok(None)
    }

    /// Whether faces without anything in common are told apart piece by piece.
    pub(super) fn apart(&self) -> bool {
        if !self.ends.is_empty() || !self.curves.is_empty() {
            return false;
        }
        let [a, b] = self.faces.map(|f| &f.site.patches);
        let mut open: Vec<(Patch, Patch)> = (a.iter())
            .flat_map(|p| b.iter().map(|q| (p.clone(), q.clone())))
            .filter(|(p, q)| !apart(p, q, 0.))
            .collect();
        for _ in 0..PARTS {
            let Some((p, q)) = open.pop() else {
                return true;
            };
            let parts = if p.size() > q.size() {
                p.split().map(|p| (p, q.clone()))
            } else {
                q.split().map(|q| (p.clone(), q))
            };
            open.extend(parts.into_iter().filter(|(p, q)| !apart(p, q, 0.)));
        }
        false
    }

    /// Whether the faces have a common edge with one tangent plane along it.
    pub(super) fn goes_on(&self) -> Result<bool> {
        'edges: for curve in &self.curves {
            let [a, b] = curve.domain();
            for share in [0.1, 0.5, 0.9] {
                let p = moving(curve, a + share * (b - a))?.0;
                let mut normals = [[0.; 3]; 2];
                for (n, face) in normals.iter_mut().zip(self.faces) {
                    let uv = face.site.closest(p)?.0;
                    // The start of an involute has no normal, a place next to it has.
                    let inside = std::array::from_fn(|k| {
                        let [a, b] = face.site.native[k];
                        uv[k] + 1e-4 * (a.midpoint(b) - uv[k])
                    });
                    *n = face.site.outward(inside)?;
                }
                if norm(cross(normals[0], normals[1])) > SMOOTH {
                    continue 'edges;
                }
            }
            return Ok(true);
        }
        Ok(false)
    }
}

/// Edges that lie inside of a face with their two faces on both sides of it.
pub(super) fn edges_on_faces(
    model: &Model,
    (faces, known): (&[usize], &[Face]),
    tolerance: f64,
    report: &mut Report,
) -> Result<()> {
    let mut uses: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, face) in known.iter().enumerate() {
        for e in &face.edges {
            uses.entry(*e).or_default().push(i);
        }
    }
    for (e, both) in uses {
        let edge = &model.edges[e];
        let [a, b] = both[..] else { continue };
        if edge.degenerate {
            continue;
        }
        let (from, to) = nodes::reach(&edge.curve);
        for (k, face) in known.iter().enumerate() {
            let told = |i: usize| {
                let pair = [faces[i], faces[k]];
                (report.found.iter())
                    .any(|f| pair.contains(&f.faces[0]) && pair.contains(&f.faces[1]))
            };
            if k == a || k == b || !face.site.meets(from, to, tolerance) || told(a) || told(b) {
                continue;
            }
            let pairs = [a, b].map(|i| Pair::new(model, [&known[i], face], tolerance));
            if let Some(point) = split_there(&edge.curve, &pairs)? {
                report.found.push(FaceMeeting {
                    faces: [faces[a].min(faces[k]), faces[a].max(faces[k])],
                    point,
                    how: Meeting::Through,
                });
                if report.found.len() >= NAMED {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

/// A place of an edge in the last face of both pairs, with their first faces on both sides.
fn split_there(curve: &Curve, pairs: &[Pair<'_>; 2]) -> Result<Option<V3>> {
    let wall = &pairs[0].faces[1].site;
    let [a, b] = curve.domain();
    let long = dist(moving(curve, a)?.0, moving(curve, a.midpoint(b))?.0);
    for share in PLACES {
        let (p, speed) = moving(curve, a + share * (b - a))?;
        if !wall.meets(p, p, pairs[0].tolerance) {
            continue;
        }
        let (foot, far) = wall.closest(p)?;
        let held = far <= pairs[0].tolerance && wall.holds(foot)? == Some(true);
        if !held || !pairs[0].away(p)? || !pairs[1].away(p)? {
            continue;
        }
        let mut heights = [0f64; 2];
        for (height, pair) in heights.iter_mut().zip(pairs) {
            *height = aside(pair, p, speed, ASIDE * long)?;
        }
        let least = DEEP * pairs[0].tolerance;
        if heights[0].abs().min(heights[1].abs()) > least && heights[0] * heights[1] < 0. {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// Height over the second face of a pair at a place of the first one beside its edge.
fn aside(pair: &Pair<'_>, p: V3, along: V3, most: f64) -> Result<f64> {
    let site = &pair.faces[0].site;
    let (uv, _) = site.closest(p)?;
    let Some(way) = unit(cross(site.outward(uv)?, along)) else {
        return Ok(0.);
    };
    let mut step = 4. * DEEP * pair.tolerance;
    while step <= most {
        for sign in [1., -1.] {
            let q = add(p, scale(way, sign * step));
            let (uv, off) = site.closest(q)?;
            // The way that leaves the face comes back to its edge.
            if off > 0.5 * step || site.holds(uv)? != Some(true) {
                continue;
            }
            let height = pair.height(1, site.carrier.point(uv)?)?.unwrap_or(0.);
            if height.abs() > DEEP * pair.tolerance {
                return Ok(height);
            }
        }
        step *= 2.;
    }
    Ok(0.)
}
