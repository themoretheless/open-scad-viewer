//! Points inside an edge common to two faces where these have one tangent plane. The faces
//! change places there, so another section of theirs leaves the edge.
use super::*;

/// Parts of an edge that are looked at one by one.
const PARTS: usize = 48;

impl Work<'_> {
    pub(super) fn turnings(&self, contacts: &mut Contacts, guard: &mut BudgetGuard) -> Result<()> {
        let mut nodes = std::mem::take(&mut contacts.nodes);
        for &(side, e, g) in &contacts.lying {
            for &(f, _) in &self.uses[side][e] {
                let pair = if side == 0 { [f, g] } else { [g, f] };
                let flat = |s: usize, face: usize| self.sites[s][face].carrier.is_plane();
                if contacts.shared.contains_key(&pair) || flat(side, f) && flat(1 - side, g) {
                    continue;
                }
                for _ in 0..PARTS / 8 {
                    guard.tick()?;
                }
                for (t, uv) in self.turns(side, e, [f, g])? {
                    let p = piece_of(&self.models[side].edges[e].curve, t)?;
                    if let Some(on) = self.place_on(1 - side, g, uv, p)? {
                        let own = self.on_edge(self.models[side], e, t, p);
                        self.add_node(&mut nodes, p, side, own, on)?;
                    }
                }
            }
        }
        contacts.nodes = nodes;
        Ok(())
    }

    /// Where the angle between a face at an edge and a face that holds the edge changes its
    /// sign: the parameter of the edge and the place on the other face.
    fn turns(&self, side: usize, e: usize, [f, g]: [usize; 2]) -> Result<Vec<(f64, Uv)>> {
        let curve = &self.models[side].edges[e].curve;
        let sites = [&self.sites[side][f], &self.sites[1 - side][g]];
        let [a, b] = curve.domain();
        let mut last: [Option<Uv>; 2] = [None; 2];
        // None where a face ends, or where it has no normal.
        let mut lean = |t: f64| -> Result<Option<(f64, Uv)>> {
            let p = piece_of(curve, t)?;
            let mut normals = [[0.; 3]; 2];
            let mut place = [0.; 2];
            for (k, site) in sites.into_iter().enumerate() {
                let start = match last[k] {
                    Some(uv) => uv,
                    None => site.near(p)?,
                };
                let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], start) else {
                    return Ok(None);
                };
                if dist(site.carrier.point(uv)?, p) > self.snap {
                    last[k] = None;
                    return Ok(None);
                }
                last[k] = Some(uv);
                let Ok(n) = site.outward(uv) else {
                    return Ok(None);
                };
                (normals[k], place) = (n, uv);
            }
            let along = heading(curve, t)?;
            Ok(Some((dot(cross(normals[0], normals[1]), along), place)))
        };
        let mut out = Vec::new();
        let mut before: Option<(f64, f64)> = None;
        for i in 0..=PARTS {
            // Off the middle, where the faces of an even body often touch exactly.
            let t = a + (b - a) * ((i as f64 + 0.31) / (PARTS as f64 + 0.62));
            let now = lean(t)?.map(|x| (t, x.0)).filter(|x| x.1.abs() > TANGENT);
            if let (Some((from, low)), Some((to, high))) = (before, now)
                && low * high < 0.
            {
                let mut range = [from, to];
                for _ in 0..60 {
                    let t = range[0].midpoint(range[1]);
                    let Some((x, _)) = lean(t)? else { break };
                    range[usize::from(x * low < 0.)] = t;
                }
                let t = range[0].midpoint(range[1]);
                if let Some((_, uv)) = lean(t)?.filter(|x| x.0.abs() < 0.1 * TANGENT) {
                    out.push((t, uv));
                }
            }
            if now.is_some() {
                before = now;
            }
        }
        Ok(out)
    }
}
