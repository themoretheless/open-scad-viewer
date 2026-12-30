//! All sections of two solids, one pair of faces after another.
use super::contacts::nearest;
use super::nodes::Contacts;
use super::*;

/// An end of a followed section: a node, or a point put on a closed section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tip {
    Node(usize),
    Loop(usize),
}

/// A followed section with its ends.
pub(super) struct Found {
    pub(super) faces: [usize; 2],
    pub(super) ends: [Tip; 2],
    pub(super) points: [V3; 2],
    pub(super) uv: [[Uv; 2]; 2],
    pub(super) spots: Vec<Spot>,
}

impl Found {
    /// The same section in two parts with a point between them.
    pub(super) fn halves(&self, tip: Tip) -> [Self; 2] {
        let k = self.spots.len() / 2;
        let middle = self.spots[k];
        [0, 1].map(|half| {
            let mut out = Self {
                faces: self.faces,
                ends: self.ends,
                points: self.points,
                uv: self.uv,
                spots: if half == 0 {
                    self.spots[..=k].to_vec()
                } else {
                    self.spots[k..].to_vec()
                },
            };
            out.ends[1 - half] = tip;
            out.points[1 - half] = middle.point;
            out.uv[1 - half] = middle.uv;
            out
        })
    }
}

impl Work<'_> {
    pub(super) fn pair(&self, faces: [usize; 2]) -> Pair<'_> {
        let both = [&self.sites[0][faces[0]], &self.sites[1][faces[1]]];
        Pair {
            carriers: both.map(|s| &s.carrier),
            stride: both[0].size().min(both[1].size()) / 8.,
            near: self.near,
        }
    }

    pub(super) fn sections(
        &self,
        contacts: &Contacts,
        guard: &mut BudgetGuard,
    ) -> Result<Vec<Found>> {
        let (mut ends, touches) = self.ends(contacts)?;
        let mut out = Vec::new();
        for (f, first) in self.sites[0].iter().enumerate() {
            for (g, second) in self.sites[1].iter().enumerate() {
                guard.tick()?;
                let mut list = ends.remove(&[f, g]).unwrap_or_default();
                let apart = !first.meets(second.low, second.high, 0.) && list.is_empty();
                if apart || contacts.shared.contains_key(&[f, g]) {
                    continue;
                }
                let touches = touches.get(&[f, g]).map_or(&[][..], Vec::as_slice);
                self.pair_sections([f, g], (contacts, touches), &mut list, &mut out, guard)
                    .map_err(|e| {
                        Error::new(e.code, format!("{} (faces {f} and {g})", e.message))
                    })?;
            }
        }
        Ok(out)
    }

    fn pair_sections(
        &self,
        faces: [usize; 2],
        (contacts, touches): (&Contacts, &[V3]),
        ends: &mut [End],
        out: &mut Vec<Found>,
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let pair = self.pair(faces);
        let sites = [&self.sites[0][faces[0]], &self.sites[1][faces[1]]];
        if ends.is_empty() && self.settled(contacts, faces, guard)? {
            return Ok(());
        }
        let mut traces = Vec::new();
        while let Some(i) = ends.iter().position(|e| !e.used) {
            ends[i].used = true;
            let begin = ends[i].clone();
            let start = if begin.touch {
                begin.start()
            } else {
                // A node on a seam may lie a rounding error past the end of the
                // parameters; its own places on both faces are as good then.
                let uv = Carrier::across(pair.carriers, begin.uv, begin.point, begin.into)?;
                let uv = uv.unwrap_or(begin.uv);
                if dist(pair.carriers[1].point(uv[1])?, begin.point) > self.near {
                    return Err(unsupported("A section has no start on an edge"));
                }
                pair.spot(uv, Some(begin.into))?
            };
            if dist(start.point, begin.point) > self.near {
                return Err(unsupported("An edge lies too far from the faces it joins"));
            }
            let trace = pair.follow(start, Some(i), ends, guard)?;
            let Some([_, j]) = trace.ends else { continue };
            let last = &ends[j];
            out.push(Found {
                faces,
                ends: [begin.hit, last.hit].map(Tip::Node),
                points: [begin.point, last.point],
                uv: [begin.uv, last.uv],
                spots: trace.spots.clone(),
            });
            traces.push(trace);
        }
        let common = self.common(contacts, faces);
        let cells = crossings(
            [sites[0], sites[1]],
            (&common, touches),
            &|start, at| {
                for trace in &traces {
                    if let Some(there) = pair.beside_trace(trace, start, at)? {
                        return Ok(Some(there));
                    }
                }
                Ok(None)
            },
            100. * self.near,
            guard,
        )?;
        'cells: for cell in cells {
            guard.tick()?;
            for trace in &traces {
                if pair.on(trace, cell.uv)? {
                    continue 'cells;
                }
            }
            let p = sites[0].carrier.point(cell.uv[0])?;
            for curve in &common {
                if nearest(curve, p)?.1 <= self.near {
                    continue 'cells;
                }
            }
            // Every section through a node has started or ended there already.
            if (contacts.nodes.iter()).any(|n| dist(n.point, p) <= self.near) {
                continue;
            }
            // Clearly outside one face, a point may lie on an edge of the other.
            let held = [sites[0].holds(cell.uv[0])?, sites[1].holds(cell.uv[1])?];
            if held.contains(&Some(false)) {
                continue;
            }
            if held.contains(&None) {
                return Err(unsupported("A section runs along an edge"));
            }
            let start = pair.spot(cell.uv, None)?;
            let trace = pair.follow(start, None, ends, guard)?;
            if trace.ends.is_some() || trace.spots.len() < 5 {
                return Err(unsupported("A section inside two faces does not close"));
            }
            let middle = trace.spots.len() / 2;
            let tips = [2 * out.len(), 2 * out.len() + 1].map(Tip::Loop);
            for (part, ends) in [
                (&trace.spots[..=middle], tips),
                (&trace.spots[middle..], [tips[1], tips[0]]),
            ] {
                let (a, b) = (part[0], part[part.len() - 1]);
                out.push(Found {
                    faces,
                    ends,
                    points: [a.point, b.point],
                    uv: [a.uv, b.uv],
                    spots: part.to_vec(),
                });
            }
            traces.push(trace);
        }
        Ok(())
    }
}
