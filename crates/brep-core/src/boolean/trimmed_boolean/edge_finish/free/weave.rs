//! Put the new face into the body.
use super::*;
use crate::features::direct_edit::replace::reproject::{leading_away, room_for, settle};
use crate::features::direct_edit::suppression::compact;
use brep_topology::{Edge, Face, FaceUse, Loop, Vertex};

mod clear;
pub(crate) use clear::{first_contact, newly_touching, stands_free, tangled};
mod graft;

/// One piece of the new face.
struct Piece {
    /// Its first and last place in the list of splits.
    splits: [usize; 2],
    faces: [usize; 2],
    /// Sides that the ball touches in one point only.
    still: [bool; 2],
    /// The joint after which each side has its face; none from an open start.
    regions: [Option<usize>; 2],
    surface: Surface,
    /// Where the face leaves each side, in the direction of the spine.
    contacts: [Curve; 2],
    /// The same on the faces of the sides.
    trims: [Curve; 2],
}

struct Loom<'a, 'm> {
    chain: &'a Chain<'m>,
    fine: f64,
    splits: Vec<Split>,
    /// The place in the list of splits of each crossing.
    seams: Vec<(usize, &'a Crossing)>,
}

fn straight(from: Uv, to: Uv, [a, b]: Uv) -> Curve {
    Curve {
        degree: 1,
        knots: vec![a, a, b, b],
        control_points: vec![from.to_vec(), to.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// The section of the new face from the left side to the right.
fn arc(row: &[f64]) -> Curve {
    let points = roll::controls(row);
    let degree = points.len() - 1;
    let mut knots = vec![0.; degree + 1];
    knots.extend(vec![1.; degree + 1]);
    Curve {
        degree,
        knots,
        control_points: points.iter().rev().map(|x| x.0.to_vec()).collect(),
        weights: points.iter().rev().map(|x| x.1).collect(),
        periodic: false,
    }
}

/// The surface over the controls of [`Station::row`].
fn surface(sweep: &Curve) -> Surface {
    let rows: Vec<Vec<(V3, f64)>> = (sweep.control_points.iter())
        .map(|r| roll::controls(r))
        .collect();
    let degree = rows[0].len() - 1;
    let mut knots = vec![0.; degree + 1];
    knots.extend(vec![1.; degree + 1]);
    let row = |r: &Vec<(V3, f64)>| r.iter().map(|x| x.0.to_vec()).collect::<Vec<_>>();
    let points = rows.iter().map(row).collect();
    let weights = (rows.iter())
        .map(|r| r.iter().map(|x| x.1).collect())
        .collect();
    Surface {
        degree_u: sweep.degree,
        degree_v: degree,
        knots_u: sweep.knots.clone(),
        knots_v: knots,
        control_points: points,
        weights,
        periodic_u: false,
        periodic_v: false,
    }
}

/// The new body with every fitted curve within `fine`.
pub(super) fn weave(
    chain: &Chain,
    crossings: &[Crossing],
    fine: f64,
    guard: &mut BudgetGuard,
) -> Result<Model> {
    let mut loom = Loom::new(chain, crossings, fine);
    loom.poles()?;
    let mut pieces = Vec::new();
    let count = loom.splits.len() - usize::from(!chain.spine.closed);
    for i in 0..count {
        pieces.push(loom.piece(i, guard)?);
    }
    loom.even(&mut pieces);
    loom.body(crossings, pieces, guard)
}

impl<'a, 'm> Loom<'a, 'm> {
    fn new(chain: &'a Chain<'m>, crossings: &'a [Crossing], fine: f64) -> Self {
        let spine = &chain.spine;
        let ends = |c: &Crossing| !spine.closed && (c.joint == 0 || c.joint == spine.links.len());
        let mut inner: Vec<&Crossing> = crossings.iter().filter(|c| !ends(c)).collect();
        let near = (1e-7 * spine.total).max(30. * spine.model.tolerance_mm);
        let size = chain.finish.sizes()[1];
        let clock = |c: &Crossing| {
            // Where the walls have a tiny bend, both leave it a little beside its joint.
            let joint = spine.clock(c.joint);
            if (c.clock - joint).abs() <= 8. * size * spine.bend(c.joint) {
                return if spine.closed && c.joint == spine.links.len() {
                    0.
                } else {
                    joint
                };
            }
            if !spine.closed {
                return c.clock;
            }
            // Right before the start of a closed chain is the start itself.
            let s = c.clock.rem_euclid(spine.total);
            if s >= spine.total - near { 0. } else { s }
        };
        inner.sort_by(|a, b| clock(a).total_cmp(&clock(b)));
        // Seams of both sides at one place share a section.
        let mut splits: Vec<Split> = Vec::new();
        let mut seams = Vec::new();
        for c in inner {
            let s = clock(c);
            if splits
                .last()
                .is_none_or(|l| s - l.clock > near || l.points[c.side].is_some())
            {
                splits.push(Split {
                    clock: s,
                    points: [None; 2],
                });
            }
            let at = splits.len() - 1;
            splits[at].points[c.side] = Some(c.point);
            seams.push((at, c));
        }
        if spine.closed {
            if splits.is_empty() {
                splits.push(Split {
                    clock: 0.,
                    points: [None; 2],
                });
            }
        } else {
            let end = |joint: usize| Split {
                clock: spine.clock(joint),
                points: [0, 1].map(|k| {
                    (crossings.iter())
                        .find(|c| c.joint == joint && c.side == k)
                        .map(|c| c.point)
                }),
            };
            splits.insert(0, end(0));
            splits.push(end(spine.links.len()));
            seams.iter_mut().for_each(|s| s.0 += 1);
        }
        Self {
            chain,
            fine,
            splits,
            seams,
        }
    }

    /// Divide the new face where the ball begins or ends to turn about one point.
    fn poles(&mut self) -> Result<()> {
        let spine = &self.chain.spine;
        let near = 1e-7 * spine.total;
        for (i, link) in spine.links.iter().enumerate() {
            let to = spine.links.get(i + 1).map_or(spine.total, |l| l.start);
            let roller = self.chain.roller(link.uses.map(|u| u.face));
            let part = to - link.start;
            let inside = [link.start + 0.1 * part, to - 0.1 * part];
            if !self.still(&roller, inside).is_ok_and(|s| s.contains(&true)) {
                continue;
            }
            for clock in [link.start, to] {
                let clock = if spine.closed && clock >= spine.total - near {
                    0.
                } else {
                    clock
                };
                if self.splits.iter().any(|s| (s.clock - clock).abs() <= near) {
                    continue;
                }
                let at = self.splits.partition_point(|s| s.clock < clock);
                self.splits.insert(
                    at,
                    Split {
                        clock,
                        points: [None; 2],
                    },
                );
                self.seams
                    .iter_mut()
                    .filter(|s| s.0 >= at)
                    .for_each(|s| s.0 += 1);
            }
        }
        Ok(())
    }

    /// Pieces on both sides of a tiny bend share the section in the middle of both.
    fn even(&self, pieces: &mut [Piece]) {
        let bends = &self.chain.spine;
        for i in 0..pieces.len() {
            let split = pieces[i].splits[1];
            let Some(j) = pieces.iter().position(|p| p.splits[0] == split) else {
                continue;
            };
            let bend = |s: &&(usize, &Crossing)| s.0 == split && bends.bend(s.1.joint) > 0.;
            if i == j || self.seams.iter().find(bend).is_none() {
                continue;
            }
            let last = pieces[i].surface.control_points.len() - 1;
            let inner = 1..pieces[i].surface.control_points[last].len() - 1;
            for c in inner {
                let [p, q] = [(i, last), (j, 0)].map(|(n, r)| {
                    let s = &pieces[n].surface;
                    (s.control_points[r][c].clone(), s.weights[r][c])
                });
                let point: Vec<f64> = (p.0.iter().zip(&q.0))
                    .map(|(x, y)| f64::midpoint(*x, *y))
                    .collect();
                for (n, r) in [(i, last), (j, 0)] {
                    let s = &mut pieces[n].surface;
                    s.control_points[r][c].clone_from(&point);
                    s.weights[r][c] = f64::midpoint(p.1, q.1);
                }
            }
        }
    }

    /// The face of a side after a split, with the joint where it began.
    fn face(&self, split: usize, side: usize) -> (usize, Option<usize>) {
        let spine = &self.chain.spine;
        let own = || self.seams.iter().filter(|s| s.1.side == side);
        let last = own().rfind(|s| s.0 <= split);
        let joint = if spine.closed {
            last.or_else(|| own().next_back())
        } else {
            last
        }
        .map(|s| s.1.joint);
        let link = joint.unwrap_or(0) % spine.links.len();
        (spine.links[link].uses[side].face, joint)
    }

    /// Crossings at an open end.
    fn end(&self, crossings: &'a [Crossing], joint: usize) -> [&'a Crossing; 2] {
        [0, 1].map(|k| {
            let own = |c: &&Crossing| c.joint == joint && c.side == k;
            (crossings.iter()).find(own).unwrap_or(&crossings[0])
        })
    }

    fn piece(&self, i: usize, guard: &mut BudgetGuard) -> Result<Piece> {
        let spine = &self.chain.spine;
        let j = (i + 1) % self.splits.len();
        let (mut low, mut high) = (self.splits[i].clock, self.splits[j].clock);
        if high <= low {
            high += spine.total;
        }
        let sides = [0, 1].map(|k| self.face(i, k));
        let faces = sides.map(|s| s.0);
        let roller = self.chain.roller(faces);
        // Both sides may leave an open end at different places.
        let mut own = [[low, high]; 2];
        for (end, (split, bound)) in [(i, &mut low), (j, &mut high)].into_iter().enumerate() {
            if spine.closed || (split != 0 && split + 1 != self.splits.len()) {
                continue;
            }
            let mut clocks = [0.; 2];
            for (k, clock) in clocks.iter_mut().enumerate() {
                let p = self.splits[split].points[k].ok_or_else(too_far)?;
                *clock = self.clock_of(&roller, k, p, *bound)?;
                own[k][end] = *clock;
            }
            let more = if (clocks[0] - clocks[1]).abs() <= self.fine {
                0.
            } else {
                0.05 * self.chain.finish.sizes()[1]
            };
            *bound = if end == 0 {
                clocks[0].min(clocks[1]) - more
            } else {
                clocks[0].max(clocks[1]) + more
            };
            if more == 0. {
                own.iter_mut().for_each(|o| o[end] = *bound);
            }
        }
        // A cut right beside a knot would leave a piece with no direction.
        for knot in spine.breaks([low, high])? {
            for clock in own.iter_mut().flatten() {
                if (*clock - knot).abs() <= 1e-10 * spine.total {
                    *clock = knot;
                }
            }
        }
        let still = self.still(&roller, [low, high])?;
        if own.iter().any(|o| o[1] - o[0] <= 16. * self.fine) {
            return Err(refused("The edge is too short for this size"));
        }
        let (mut sweep, known) = roller.sweep([low, high], still, self.fine, guard)?;
        // Pieces beside each other share their sections.
        let last = sweep.control_points.len() - 1;
        for (row, split) in [(0, i), (last, j)] {
            for (k, p) in self.splits[split].points.iter().enumerate() {
                let at = if k == 0 {
                    sweep.control_points[row].len() - 3
                } else {
                    0
                };
                let (Some(p), true) = (
                    p,
                    own[k][usize::from(row != 0)] == [low, high][usize::from(row != 0)],
                ) else {
                    continue;
                };
                sweep.control_points[row][at..at + 3].copy_from_slice(p);
            }
        }
        for k in (0..2).filter(|k| still[*k]) {
            let at = if k == 0 {
                sweep.control_points[0].len() - 3
            } else {
                0
            };
            let p = sweep.control_points[0][at..at + 3].to_vec();
            for row in &mut sweep.control_points {
                row[at..at + 3].copy_from_slice(&p);
            }
        }
        let surface = surface(&sweep);
        let columns = surface.control_points[0].len() - 1;
        let mut contacts = Vec::new();
        let mut trims = Vec::new();
        for k in 0..2 {
            let column = if k == 0 { columns } else { 0 };
            let mut curve = Curve {
                degree: sweep.degree,
                knots: sweep.knots.clone(),
                control_points: (surface.control_points.iter())
                    .map(|r| r[column].clone())
                    .collect(),
                weights: vec![1.; surface.control_points.len()],
                periodic: false,
            };
            if own[k] != [low, high] {
                curve = curve.trim(own[k][0], own[k][1])?;
                let last = curve.control_points.len() - 1;
                for (slot, split) in [(0, i), (last, j)] {
                    if let Some(p) = self.splits[split].points[k] {
                        curve.control_points[slot] = p.to_vec();
                    }
                }
            }
            if still[k] {
                let p = curve.control_points[0].clone();
                curve = straight([0.; 2], [0.; 2], curve.domain());
                curve.control_points = vec![p; 2];
                trims.push(curve.clone());
            } else {
                trims.push(self.trim(&curve, (faces, k), &known, guard)?);
            }
            contacts.push(curve);
        }
        let pair = |v: Vec<Curve>| -> Result<[Curve; 2]> {
            v.try_into().map_err(|_| refused("A side is missing"))
        };
        Ok(Piece {
            splits: [i, j],
            faces,
            still,
            regions: sides.map(|s| s.1),
            surface,
            contacts: pair(contacts)?,
            trims: pair(trims)?,
        })
    }

    /// Sides where a ball turns about one point: beside an arc of its own radius.
    fn still(&self, roller: &Roller, [low, high]: Uv) -> Result<[bool; 2]> {
        let close = 0.5 * self.chain.spine.model.tolerance_mm;
        let mut out = [true; 2];
        let mut first: Option<Station> = None;
        for i in 1..8 {
            let s = low + (high - low) * f64::from(i) / 8.;
            let here = roller.station(s, None)?;
            let from = first.get_or_insert_with(|| here.clone());
            for k in 0..2 {
                out[k] = out[k] && dist(from.contacts[k], here.contacts[k]) <= close;
            }
        }
        if out == [true; 2] {
            return Err(refused("The edge is too short for this size"));
        }
        Ok(out)
    }

    /// The clock at which the new face leaves a side at a point.
    fn clock_of(&self, roller: &Roller, side: usize, p: V3, start: f64) -> Result<f64> {
        let mut s = self.chain.spine.under(p, start)?;
        let mut known: Option<Station> = None;
        // The plane through the center passes the contact; move until its contact is there.
        for _ in 0..40 {
            let here = roller.station(s, known.as_ref())?;
            let along = self.chain.spine.at(s)?.along;
            let by = dot(sub(p, here.contacts[side]), along);
            known = Some(here);
            s += by;
            if by.abs() <= 1e-13 * self.chain.spine.total {
                break;
            }
        }
        Ok(s)
    }

    /// A curve along the new face in the parameters of a face beside it.
    fn trim(
        &self,
        curve: &Curve,
        (faces, side): ([usize; 2], usize),
        known: &[(f64, Station)],
        guard: &mut BudgetGuard,
    ) -> Result<Curve> {
        let carriers = faces.map(|f| &self.chain.carriers[&f]);
        let section = Section {
            carriers,
            old: curve,
            shift: [[0.; 3]; 2],
            common: [0.; 3],
            stations: (known.iter())
                .map(
                    |(t, s)| crate::features::direct_edit::replace::section::Station {
                        t: *t,
                        uv: s.uv,
                    },
                )
                .collect(),
            touches: Vec::new(),
        };
        let mut trim = section.pcurve(curve, side, 2. * self.fine, guard)?;
        // Back onto the one turn that a closed face has.
        let own = &self.chain.spine.model.faces[faces[side]].surface;
        for (axis, around) in closed(own).into_iter().enumerate() {
            if !around {
                continue;
            }
            let [a, b] = domains(own)[axis];
            let values = || trim.control_points.iter().map(|p| p[axis]);
            let (low, high) = (
                values().fold(f64::INFINITY, f64::min),
                values().fold(f64::NEG_INFINITY, f64::max),
            );
            let turns = ((f64::midpoint(low, high) - a) / (b - a)).floor() * (b - a);
            trim.control_points
                .iter_mut()
                .for_each(|p| p[axis] -= turns);
        }
        Ok(trim)
    }
}
