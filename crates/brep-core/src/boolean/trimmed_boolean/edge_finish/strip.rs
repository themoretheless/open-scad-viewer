//! What lies on the walls between an edge and the lines where its new face starts.
use super::ends::Reach;
use super::*;

impl Run {
    /// Place across the run and along it of a point of the body.
    fn place_of(&self, p: V3) -> (Uv, f64) {
        let f = &self.frame;
        let v = sub(p, f.origin);
        if !f.turned {
            let s = dot(v, f.axis);
            let size = self.size_at(s).max(f64::MIN_POSITIVE);
            return (self.sized(f.across.map(|x| dot(v, x)), 1. / size), s);
        }
        let (x, y) = (dot(v, self.start), dot(v, cross(f.axis, self.start)));
        let angle = y.atan2(x).rem_euclid(std::f64::consts::TAU);
        let size = self.size_at(angle).max(f64::MIN_POSITIVE);
        (self.sized([x.hypot(y), dot(v, f.axis)], 1. / size), angle)
    }

    /// Whether a point lies on a wall inside the strip that the size takes.
    fn takes(&self, cut: &Cut, ends: &[Reach; 2], p: V3, near: f64) -> bool {
        let (at, mut s) = self.place_of(p);
        let Some((c, part)) = self.corner.beside(cut, at, near) else {
            return false;
        };
        let edge = near * self.per(cut);
        let [low, high] = [0, 1].map(|k| part * ends[k].contacts[c]);
        if self.frame.turned && s - std::f64::consts::TAU > -low + edge {
            s -= std::f64::consts::TAU;
        }
        self.closed || (s > -low + edge && s < self.extent + high - edge)
    }
}

impl Tool<'_> {
    /// Material that fills an inner corner must not cover an opening or run into a part
    /// that stands there.
    pub(super) fn clear(&self, run: &Run, cut: &Cut, ends: &[Reach; 2]) -> Result<()> {
        if !run.corner.inner {
            return Ok(());
        }
        const N: usize = 24;
        // The edges of the end faces are where the strip ends.
        let own: BTreeSet<usize> = (ends.iter().filter_map(|e| e.face))
            .flat_map(|f| super::super::nodes::boundary(self.model, f).map(|c| c.edge))
            .collect();
        for (e, record) in self.model.edges.iter().enumerate() {
            if record.degenerate || run.edges.contains(&e) || own.contains(&e) {
                continue;
            }
            let [a, b] = record.curve.domain();
            let mut taken = false;
            for i in 0..=N {
                let p = piece_of(&record.curve, a + (b - a) * i as f64 / N as f64)?;
                if run.takes(cut, ends, p, self.near) {
                    taken = true;
                    break;
                }
            }
            if !taken {
                continue;
            }
            // A seam inside of a wall is no obstacle.
            let [x, y] = beside(self.model, e, 0.5)?;
            if norm(sub(x.outward, y.outward)) > SMOOTH {
                return Err(too_far());
            }
        }
        Ok(())
    }
}

/// Some part of every line where a new face starts has to stay.
pub(super) fn apart(runs: &[Run], cuts: &[Cut], near: f64) -> Result<()> {
    const N: usize = 500;
    let mut meet = BTreeSet::new();
    for (i, run) in runs.iter().enumerate() {
        for at in cuts[i].contacts {
            let mut takers = BTreeSet::new();
            let mut gone = |k: usize| {
                let p = Tool::over(run, at, run.extent * (k as f64 + 0.5) / N as f64);
                let taker = (runs.iter().zip(cuts).enumerate()).find(|(j, (other, cut))| {
                    *j != i && other.takes(cut, &Default::default(), p, near)
                });
                takers.extend(taker.map(|t| t.0));
                taker.is_some()
            };
            if (0..N).all(&mut gone) {
                meet.insert(i);
                meet.extend(takers);
            }
        }
    }
    if meet.is_empty() {
        return Ok(());
    }
    let error = refused("The new faces of the edges meet; choose a smaller size");
    let edges = meet.iter().flat_map(|i| runs[*i].edges.iter().copied());
    Err(crate::refusal::at_edges(error, edges.collect::<Vec<_>>()))
}
