//! What lies on the walls between an edge and the lines where its new face starts.
use super::build::Crossed;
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

/// Whether two faces go on smoothly at their edge.
fn smooth(x: &Beside, y: &Beside) -> bool {
    norm(sub(x.outward, y.outward)) <= SMOOTH
}

impl Tool<'_> {
    /// A new face may run out over the far side of a narrow face, or into an opening, where
    /// the material falls away there. It then ends at what follows. Where the face goes on
    /// smoothly into another one, a ball would roll on instead. Nothing may stand on the
    /// strips that go away.
    pub(super) fn runs_out(
        &self,
        run: &Run,
        cut: &Cut,
        ends: (&[Reach; 2], &Crossed),
        over: bool,
    ) -> Result<()> {
        let standing = self.standing(run, cut, ends)?;
        // The faces of both walls: planes may be divided there.
        let mut walls = run.faces.clone();
        loop {
            let known = walls.len();
            for (_, x, y) in &standing {
                if walls.contains(&x.face) != walls.contains(&y.face)
                    && smooth(x, y)
                    && (!over
                        || self.site(x.face)?.carrier.is_plane()
                            && self.site(y.face)?.carrier.is_plane())
                {
                    walls.extend([x.face, y.face]);
                }
            }
            if walls.len() == known {
                break;
            }
        }
        for (e, x, y) in &standing {
            let own = [x, y].map(|side| walls.contains(&side.face));
            if own[0] != own[1] && (smooth(x, y) || dot(x.into, y.outward) > 0.) {
                return Err(crate::refusal::at_edges(too_far(), [*e]));
            }
        }
        Ok(())
    }

    /// Material that fills an inner corner must not cover an opening or run into a part
    /// that stands there.
    pub(super) fn clear(&self, run: &Run, cut: &Cut, ends: (&[Reach; 2], &Crossed)) -> Result<()> {
        // A seam inside of a wall is no obstacle.
        if (self.standing(run, cut, ends)?.iter()).any(|(_, x, y)| !smooth(x, y)) {
            return Err(too_far());
        }
        Ok(())
    }

    /// The material that goes away has to end where the edge does: behind a shallow notch it
    /// would go on, and a tooth would stay between two new faces.
    pub(super) fn ends_whole(&self, run: &Run, cut: &Cut, face: usize) -> Result<()> {
        const N: usize = 24;
        let mut ring = Vec::new();
        for c in outline(&run.corner, cut)? {
            let [a, b] = c.domain();
            for i in 0..N {
                let p = c.evaluate(a + (b - a) * i as f64 / N as f64)?.point;
                ring.push([p[0], p[1]]);
            }
        }
        let inside = |p: Uv| {
            let mut odd = false;
            let mut far = f64::INFINITY;
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                if (a[1] > p[1]) != (b[1] > p[1])
                    && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    odd = !odd;
                }
                let (v, w) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
                let square = (v[0] * v[0] + v[1] * v[1]).max(f64::MIN_POSITIVE);
                let t = ((v[0] * w[0] + v[1] * w[1]) / square).clamp(0., 1.);
                far = far.min((w[0] - t * v[0]).hypot(w[1] - t * v[1]));
            }
            odd && far > 16. * self.near
        };
        for c in super::super::nodes::boundary(self.model, face) {
            let record = &self.model.edges[c.edge];
            if record.degenerate {
                continue;
            }
            let [x, y] = beside(self.model, c.edge, 0.5)?;
            if !smooth(&x, &y) && dot(x.into, y.outward) <= 0. {
                continue;
            }
            let [a, b] = record.curve.domain();
            for i in 0..=N {
                let p = piece_of(&record.curve, a + (b - a) * i as f64 / N as f64)?;
                if inside(run.place_of(p).0) {
                    return Err(crate::refusal::at_edges(
                        refused(SHORT),
                        run.edges
                            .iter()
                            .copied()
                            .chain([c.edge])
                            .collect::<Vec<_>>(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Edges with a part in the strips that a size takes, and the faces beside them.
    fn standing(
        &self,
        run: &Run,
        cut: &Cut,
        (ends, crossed): (&[Reach; 2], &Crossed),
    ) -> Result<Vec<(usize, Beside, Beside)>> {
        const N: usize = 24;
        // The edges of the end faces are where the strip ends, also where they go on
        // smoothly in others.
        let around = |f: usize| super::super::nodes::boundary(self.model, f).map(|c| c.edge);
        let mut open: Vec<usize> = ends.iter().flat_map(|e| &e.faces).copied().collect();
        let mut known: BTreeSet<usize> = open.iter().copied().collect();
        let mut own = BTreeSet::new();
        while let Some(face) = open.pop() {
            for e in around(face) {
                if self.model.edges[e].degenerate || !own.insert(e) {
                    continue;
                }
                let [x, y] = beside(self.model, e, 0.5)?;
                if smooth(&x, &y) {
                    let new = [x.face, y.face].into_iter();
                    open.extend(new.filter(|f| !run.faces.contains(f) && known.insert(*f)));
                }
            }
        }
        let mut out = Vec::new();
        for (e, record) in self.model.edges.iter().enumerate() {
            if record.degenerate || run.edges.contains(&e) || own.contains(&e) {
                continue;
            }
            let [a, b] = record.curve.domain();
            let mut taken = false;
            let mut places: Vec<f64> = (0..=N).map(|i| a + (b - a) * i as f64 / N as f64).collect();
            // A small part of a curved edge may lie between two of them.
            if let Some(met) = crossed.get(&e) {
                let mut met = met.clone();
                met.extend([a, b]);
                met.sort_by(f64::total_cmp);
                places.extend(met.windows(2).map(|w| w[0].midpoint(w[1])));
            }
            for t in places {
                let p = piece_of(&record.curve, t)?;
                if run.takes(cut, ends, p, self.near) {
                    taken = true;
                    break;
                }
            }
            if !taken {
                continue;
            }
            let [x, y] = beside(self.model, e, 0.5)?;
            out.push((e, x, y));
        }
        Ok(out)
    }
}

/// The same for lines of faces that are in the body already.
pub(super) fn leave_lines(
    tool: &Tool,
    runs: &[Run],
    (finish, near): (Finish, f64),
    lines: &[(Vec<usize>, Vec<V3>)],
) -> Result<()> {
    let cuts = pieces::cuts(tool, runs, finish)?;
    for (edges, line) in lines {
        let taker = |p: &V3| {
            (runs.iter().zip(&cuts))
                .find(|(run, cut)| run.takes(cut, &Default::default(), *p, near))
        };
        let Some(takers) = line.iter().map(taker).collect::<Option<Vec<_>>>() else {
            continue;
        };
        let others = takers.iter().flat_map(|t| t.0.edges.iter().copied());
        let all: BTreeSet<usize> = edges.iter().copied().chain(others).collect();
        return Err(crate::refusal::at_edges(
            refused(MEET),
            all.into_iter().collect::<Vec<_>>(),
        ));
    }
    Ok(())
}

pub(super) const SHORT: &str =
    "The size runs past the face at the end of the edge; choose a smaller one";
const MEET: &str = "The new faces of the edges meet; choose a smaller size";

/// Some part of every line where a new face starts has to stay.
pub(super) fn apart(runs: &[Run], cuts: &[Cut], near: f64) -> Result<()> {
    const N: usize = 500;
    let mut meet = BTreeSet::new();
    for (i, run) in runs.iter().enumerate() {
        // So has the edge itself: a size may run past it from the other side of its face.
        for at in cuts[i].contacts.into_iter().chain([run.corner.at]) {
            let mut takers = BTreeSet::new();
            let mut gone = |k: usize| {
                let p = Tool::over(run, at, run.extent * (k as f64 + 0.5) / N as f64);
                let taker = (runs.iter().zip(cuts).enumerate()).find(|(j, (other, cut))| {
                    // At an outer corner the longer face may take all of a narrow side.
                    let corner = !run.corner.inner
                        && !other.corner.inner
                        && run.tips.iter().any(|v| other.tips.contains(v));
                    *j != i && !corner && other.takes(cut, &Default::default(), p, near)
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
    let error = refused(MEET);
    let edges = meet.iter().flat_map(|i| runs[*i].edges.iter().copied());
    Err(crate::refusal::at_edges(error, edges.collect::<Vec<_>>()))
}
