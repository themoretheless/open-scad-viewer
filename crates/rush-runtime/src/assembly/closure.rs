//! Closed mechanisms: finds the positions of free joints for which chains of parts meet.
use super::{Matrix, Solver, components_by_id, frame_value, multiply};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use value_codec::{Value, json};

#[path = "load.rs"]
mod load;
use load::{Body, Driven};

const MAX_JOINTS: usize = 16;
const MAX_STEPS: usize = 200;
/// Chains meet when their anchors are this close, in millimetres and in radians.
const MET: f64 = 1e-6;

struct Joint<'a> {
    component: &'a str,
    /// Position units per step of the search, so that turning and sliding move parts alike.
    unit: f64,
    low: f64,
    high: f64,
}

struct Closure<'a> {
    id: &'a str,
    kind: &'a str,
    ends: [(&'a str, &'a str); 2],
}

struct Mechanism<'a> {
    components: HashMap<&'a str, &'a Value>,
    joints: Vec<Joint<'a>>,
    closures: Vec<Closure<'a>>,
    bodies: Vec<Body<'a>>,
    /// The size of the parts: how far a turn by one radian moves something.
    size: f64,
    path: &'a str,
}

/// A joint that is not free, and the position it is moved to.
type Drive<'a> = Option<(&'a str, f64)>;

/// How far a closure is open.
struct Gap {
    distance: f64,
    turn: f64,
}

impl Gap {
    fn met(&self) -> bool {
        self.distance <= MET && self.turn <= MET
    }
}

/// Gives every free joint the position that closes the chains, nearest to the one it has.
/// Returns what was found, or nothing when the assembly has neither closures nor masses.
pub fn close(components: &mut [Value], closures: &[Value], path: &str) -> Result<Option<Value>> {
    let refused = |message: &str| Error::new("invalid_assembly", path, message);
    let free = components.iter().filter(|c| is_free(c)).count();
    if closures.is_empty() && free > 0 {
        return Err(refused(
            "A free joint needs a closure that decides its position.",
        ));
    }
    if closures.is_empty() && !load::loaded(components) {
        return Ok(None);
    }
    super::check(components, path)?;
    if !closures.is_empty() && !(1..=MAX_JOINTS).contains(&free) {
        return Err(refused("Closures need from 1 to 16 free joints."));
    }
    let (report, found) = {
        let mechanism = Mechanism::new(components, closures, path)?;
        mechanism.solve()?
    };
    let free = components.iter_mut().filter(|c| is_free(c));
    for (component, position) in free.zip(found) {
        component["mate"]["joint"]["position"] = json!(position);
    }
    Ok(Some(report))
}

/// Position units per step of the search.
fn unit(size: f64, turns: bool) -> f64 {
    if turns { (1. / size).to_degrees() } else { 1. }
}

fn is_free(component: &Value) -> bool {
    component["mate"]["joint"]["free"].as_bool() == Some(true)
}

impl<'a> Mechanism<'a> {
    fn new(components: &'a [Value], closures: &'a [Value], path: &'a str) -> Result<Self> {
        let anchors = components
            .iter()
            .flat_map(|c| c["anchors"].as_array().into_iter().flatten());
        let reach = |a: &Value| math_core::norm(super::vector(&a["origin"]));
        let size = anchors.map(reach).fold(1., f64::max);
        let joints: Vec<Joint> = components
            .iter()
            .filter(|c| is_free(c))
            .map(|c| {
                let joint = &c["mate"]["joint"];
                let turns = joint["kind"].as_str() == Some("revolute");
                Joint {
                    component: c["id"].as_str().unwrap_or(""),
                    unit: unit(size, turns),
                    low: joint["min"].as_f64().unwrap_or(0.),
                    high: joint["max"].as_f64().unwrap_or(0.),
                }
            })
            .collect();
        let reversed = |j: &&Joint| j.low > j.high;
        if let Some(joint) = joints.iter().find(reversed) {
            let message = format!(
                "The limits of the joint of {} are reversed.",
                joint.component
            );
            return Err(Error::new("invalid_assembly", path, message));
        }
        let end = |v: &'a Value| {
            (
                v["component"].as_str().unwrap_or(""),
                v["anchor"].as_str().unwrap_or(""),
            )
        };
        let closures: Vec<Closure> = closures
            .iter()
            .map(|c| Closure {
                id: c["id"].as_str().unwrap_or(""),
                kind: c["kind"].as_str().unwrap_or(""),
                ends: [end(&c["a"]), end(&c["b"])],
            })
            .collect();
        let mut names = HashSet::new();
        for closure in &closures {
            let refused = |m: String| Err(Error::new("invalid_assembly", path, m));
            if !names.insert(closure.id) {
                return refused(format!("Duplicate closure {}.", closure.id));
            }
            if closure.ends[0].0 == closure.ends[1].0 {
                return refused(format!(
                    "Closure {} joins a component to itself.",
                    closure.id
                ));
            }
        }
        let bodies = load::bodies(components, path)?;
        let components = components_by_id(components, path)?;
        Ok(Self {
            bodies,
            components,
            joints,
            closures,
            size,
            path,
        })
    }

    /// Places parts with the free joints, and maybe a driven one, moved.
    fn solver(&self, positions: &[f64], drive: Drive<'a>) -> Solver<'a> {
        let positions = self
            .joints
            .iter()
            .map(|j| j.component)
            .zip(positions.iter().copied())
            .chain(drive);
        Solver::new(self.components.clone(), positions.collect(), self.path)
    }

    /// World frames of both ends of every closure.
    fn ends(&self, positions: &[f64], drive: Drive<'a>) -> Result<Vec<[Matrix; 2]>> {
        let mut solver = self.solver(positions, drive);
        let mut world = |(component, anchor): (&'a str, &'a str)| -> Result<Matrix> {
            Ok(multiply(
                solver.solve(component)?,
                frame_value(solver.anchor(component, anchor)?),
            ))
        };
        self.closures
            .iter()
            .map(|c| Ok([world(c.ends[0])?, world(c.ends[1])?]))
            .collect()
    }

    /// How far the closures are open, maybe with a joint moved that is not free.
    fn residuals(&self, positions: &[f64], drive: Drive<'a>) -> Result<Vec<f64>> {
        let mut out = Vec::with_capacity(6 * self.closures.len());
        for (closure, [a, b]) in self.closures.iter().zip(self.ends(positions, drive)?) {
            let apart: [f64; 3] = std::array::from_fn(|i| b[4 * i + 3] - a[4 * i + 3]);
            if closure.kind == "slide" {
                // Only what leads away from the axis counts.
                for column in 0..2 {
                    out.push((0..3).map(|i| apart[i] * a[4 * i + column]).sum());
                }
            } else {
                out.extend(apart);
            }
            if closure.kind != "point" {
                out.extend((0..3).map(|i| self.size * (b[4 * i + 2] - a[4 * i + 2])));
            }
        }
        Ok(out)
    }

    fn gaps(&self, positions: &[f64], drive: Drive<'a>) -> Result<Vec<Gap>> {
        let residuals = self.residuals(positions, drive)?;
        let mut rest = residuals.as_slice();
        let mut take = |count: usize| {
            let (now, later) = rest.split_at(count);
            rest = later;
            now.iter().map(|v| v * v).sum::<f64>().sqrt()
        };
        let gap = |closure: &Closure| Gap {
            distance: take(if closure.kind == "slide" { 2 } else { 3 }),
            turn: if closure.kind == "point" {
                0.
            } else {
                take(3) / self.size
            },
        };
        Ok(self.closures.iter().map(gap).collect())
    }

    /// Columns of derivatives by the steps of every joint.
    fn derivatives(&self, positions: &[f64], drive: Drive<'a>) -> Result<Vec<Vec<f64>>> {
        let half = 1e-5 * self.size;
        let moved = |i: usize, by: f64| {
            let mut positions = positions.to_vec();
            positions[i] += by * self.joints[i].unit;
            self.residuals(&positions, drive)
        };
        (0..positions.len())
            .map(|i| {
                let (more, less) = (moved(i, half)?, moved(i, -half)?);
                Ok(more
                    .iter()
                    .zip(less)
                    .map(|(a, b)| (a - b) / (2. * half))
                    .collect())
            })
            .collect()
    }

    fn solve(&self) -> Result<(Value, Vec<f64>)> {
        let mut at: Vec<f64> = Vec::with_capacity(self.joints.len());
        for joint in &self.joints {
            let position = self.components[joint.component]["mate"]["joint"]["position"].as_f64();
            at.push(position.unwrap_or(0.).clamp(joint.low, joint.high));
        }
        let (mut best, mut steps) = self.descend(at.clone(), None)?;
        // Stretched or folded chains pull along themselves only, so a search from there may
        // not start at all. Bent a little to either side they show what is possible.
        for bend in [0.1, -0.1, 0.7, -0.7] {
            if self.met(&best)? {
                break;
            }
            let bent = at
                .iter()
                .zip(&self.joints)
                .enumerate()
                .map(|(i, (position, joint))| {
                    let side = if i % 2 == 0 { bend } else { -bend / 2. };
                    (position + side * self.size * joint.unit).clamp(joint.low, joint.high)
                });
            let (other, more) = self.descend(bent.collect(), None)?;
            steps += more;
            if square(&self.residuals(&other, None)?) < square(&self.residuals(&best, None)?) {
                best = other;
            }
        }
        let at = best;
        let gaps = self.gaps(&at, None)?;
        for (closure, gap) in self.closures.iter().zip(&gaps) {
            if !gap.met() {
                let message = format!(
                    "Closure {} stays open by {:.6} mm and {:.6} degrees. Check the lengths, the joint limits and the positions that the search starts from.",
                    closure.id,
                    gap.distance,
                    gap.turn.to_degrees()
                );
                return Err(Error::new("open_mechanism", self.path, message));
            }
        }
        Ok((self.report(&at, &gaps, steps)?, at))
    }

    fn met(&self, at: &[f64]) -> Result<bool> {
        Ok(self.gaps(at, None)?.iter().all(Gap::met))
    }

    /// Follows the slope down to a place where the chains come no closer.
    fn descend(&self, mut at: Vec<f64>, drive: Drive<'a>) -> Result<(Vec<f64>, usize)> {
        let mut open = self.residuals(&at, drive)?;
        let mut damping = 1e-3;
        let mut steps = 0;
        while steps < MAX_STEPS && square(&open) > (1e-10 * self.size).powi(2) {
            steps += 1;
            let columns = self.derivatives(&at, drive)?;
            let next = self.moved(&at, &columns, &open, damping);
            let left = self.residuals(&next, drive)?;
            if square(&left) < square(&open) {
                let gained = 1. - square(&left) / square(&open);
                (at, open) = (next, left);
                damping = (damping * 0.1).max(1e-14);
                if gained < 1e-12 {
                    break;
                }
            } else {
                damping *= 10.;
                if damping > 1e8 {
                    break;
                }
            }
        }
        Ok((at, steps))
    }

    /// One damped step, stopped at the joint limits.
    fn moved(&self, at: &[f64], columns: &[Vec<f64>], open: &[f64], damping: f64) -> Vec<f64> {
        let slope: Vec<f64> = columns.iter().map(|c| product(c, open)).collect();
        // A joint at its limit does not take part when the search pushes it further.
        let used: Vec<usize> = (0..at.len())
            .filter(|&i| {
                let joint = &self.joints[i];
                let stuck = if slope[i] > 0. {
                    at[i] <= joint.low
                } else {
                    at[i] >= joint.high
                };
                !stuck
            })
            .collect();
        let largest = columns.iter().map(|c| square(c)).fold(1e-30, f64::max);
        let mut system: Vec<Vec<f64>> = used
            .iter()
            .map(|&i| {
                let mut row: Vec<f64> = used
                    .iter()
                    .map(|&j| product(&columns[i], &columns[j]))
                    .collect();
                row.push(-slope[i]);
                row
            })
            .collect();
        for (i, row) in system.iter_mut().enumerate() {
            row[i] += damping * largest;
        }
        let step = eliminated(system);
        let longest = step.iter().fold(0_f64, |m, v| m.max(v.abs()));
        // Short steps keep the search on the side it starts from.
        let share = (0.35 * self.size / longest.max(1e-300)).min(1.);
        let mut next = at.to_vec();
        for (&i, step) in used.iter().zip(step) {
            let joint = &self.joints[i];
            next[i] = (at[i] + share * step * joint.unit).clamp(joint.low, joint.high);
        }
        next
    }

    /// How the ends of the closures move apart when only the driven joint moves.
    fn pull(&self, at: &[f64], driven: Driven<'a>) -> Result<Vec<f64>> {
        let half = 1e-5 * self.size;
        let step = half * unit(self.size, driven.turns);
        let moved = |by: f64| self.residuals(at, Some((driven.id, driven.position + by)));
        Ok(moved(step)?
            .iter()
            .zip(moved(-step)?)
            .map(|(a, b)| (a - b) / (2. * half))
            .collect())
    }

    /// Units of every free joint per unit of the driven one, or nothing when it is locked.
    fn rates(&self, at: &[f64], driven: Driven<'a>) -> Result<Option<Vec<f64>>> {
        let columns = self.derivatives(at, Some((driven.id, driven.position)))?;
        let scale = unit(self.size, driven.turns);
        let steps = self.follow(&columns, &self.pull(at, driven)?);
        let rate = |(joint, step): (&Joint, f64)| step * joint.unit / scale;
        Ok(steps.map(|steps| self.joints.iter().zip(steps).map(rate).collect()))
    }

    /// How fast the free joints follow each of the others, in units of their positions,
    /// and what the masses and the friction ask of it.
    fn drives(&self, at: &[f64], freedom: usize) -> Result<Vec<Value>> {
        let mut drives = Vec::new();
        for (id, component) in &self.components {
            let joint = &component["mate"]["joint"];
            let Some(position) = joint["position"].as_f64().filter(|_| !is_free(component)) else {
                continue;
            };
            let kind = &joint["kind"];
            let driven = Driven {
                id,
                position,
                turns: kind.as_str() == Some("revolute"),
            };
            let rates = if freedom == 0 {
                self.rates(at, driven)?
            } else {
                None
            };
            let load = match &rates {
                Some(rates) => self.load(at, driven, rates)?,
                None => None,
            };
            // The joint is not part of the closed chains and carries nothing.
            if load.is_none() && square(&self.pull(at, driven)?) < 1e-16 {
                continue;
            }
            let status = match (&rates, freedom) {
                (Some(_), _) => "moves",
                (None, 0) => "locked",
                _ => "undecided",
            };
            let rate =
                |(joint, rate): (&Joint, f64)| json!({"component": joint.component, "rate": rate});
            let rates: Vec<Value> = (self.joints.iter())
                .zip(rates.unwrap_or_default())
                .map(rate)
                .collect();
            let mut drive =
                json!({"component": id, "kind": kind, "status": status, "rates": rates});
            if let Some(load) = load {
                drive["load"] = load;
            }
            drives.push((*id, drive));
        }
        drives.sort_by_key(|(id, _)| *id);
        Ok(drives.into_iter().map(|(_, drive)| drive).collect())
    }

    /// Steps of the free joints that keep the chains closed while they are pulled apart,
    /// or nothing when no steps can.
    fn follow(&self, columns: &[Vec<f64>], pull: &[f64]) -> Option<Vec<f64>> {
        let rows = columns.iter().map(|a| {
            let row = columns.iter().map(|b| product(a, b));
            row.chain([-product(a, pull)]).collect()
        });
        let steps = eliminated(rows.collect());
        let left = pull.iter().enumerate().map(|(i, pull)| {
            let kept: f64 = columns
                .iter()
                .zip(&steps)
                .map(|(c, step)| c[i] * step)
                .sum();
            (pull + kept).powi(2)
        });
        let closed = left.sum::<f64>() <= 1e-10 * square(pull);
        (closed && steps.iter().all(|step| step.is_finite())).then_some(steps)
    }

    /// Directions in which the closed mechanism can still move.
    fn freedom(&self, at: &[f64]) -> Result<usize> {
        let columns = self.derivatives(at, None)?;
        let mut normal = [[0.; MAX_JOINTS]; MAX_JOINTS];
        for (i, a) in columns.iter().enumerate() {
            for (j, b) in columns.iter().enumerate() {
                normal[i][j] = product(a, b);
            }
        }
        let (values, _) = math_core::eigen(normal);
        let largest = values.iter().copied().fold(0., f64::max);
        let held = values.iter().filter(|v| **v > 1e-10 * largest).count();
        Ok(columns.len() - held)
    }

    fn report(&self, at: &[f64], gaps: &[Gap], steps: usize) -> Result<Value> {
        let freedom = self.freedom(at)?;
        let joint = |(joint, position): (&Joint, &f64)| {
            let kind = &self.components[joint.component]["mate"]["joint"]["kind"];
            let at_limit = *position <= joint.low || *position >= joint.high;
            json!({"component": joint.component, "kind": kind, "position": position, "at_limit": at_limit})
        };
        let closure = |(closure, gap): (&Closure, &Gap)| {
            json!({
                "id": closure.id, "kind": closure.kind,
                "gap_mm": gap.distance, "gap_degrees": gap.turn.to_degrees(),
            })
        };
        Ok(json!({
            "path": self.path,
            "status": if freedom == 0 { "solved" } else { "movable" },
            "remaining_freedom": freedom,
            "steps": steps,
            "joints": self.joints.iter().zip(at).map(joint).collect::<Vec<_>>(),
            "drives": self.drives(at, freedom)?,
            "closures": self.closures.iter().zip(gaps).map(closure).collect::<Vec<_>>(),
        }))
    }
}

fn product(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn square(a: &[f64]) -> f64 {
    product(a, a)
}

/// Solves a positive definite system whose rows end with the right side.
fn eliminated(mut rows: Vec<Vec<f64>>) -> Vec<f64> {
    let n = rows.len();
    for i in 0..n {
        let (done, rest) = rows.split_at_mut(i + 1);
        let pivot = &done[i];
        for row in rest {
            let share = row[i] / pivot[i];
            for (value, above) in row.iter_mut().zip(pivot).skip(i) {
                *value -= share * above;
            }
        }
    }
    let mut out = vec![0.; n];
    for i in (0..n).rev() {
        let known: f64 = (i + 1..n).map(|j| rows[i][j] * out[j]).sum();
        out[i] = (rows[i][n] - known) / rows[i][i];
    }
    out
}
