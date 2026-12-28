//! What a driven joint has to move: inertia, weight and friction of the parts behind it.
use super::super::{Matrix, vector};
use super::{Drive, MET, Mechanism, square, unit};
use crate::{Error, Result};
use value_codec::{Value, json};

/// Weight of a gram in newtons.
const WEIGHT: f64 = 9.80665e-3;

pub(super) struct Body<'a> {
    component: &'a str,
    grams: f64,
    /// In the frame of the part.
    center: [f64; 3],
    /// About the center, around the axes of the part.
    inertia: [f64; 3],
}

/// A joint that is not free, at some position.
#[derive(Clone, Copy)]
pub(super) struct Driven<'a> {
    pub id: &'a str,
    pub position: f64,
    pub turns: bool,
}

impl<'a> Driven<'a> {
    fn drive(self) -> Drive<'a> {
        Some((self.id, self.position))
    }
    fn at(self, position: f64) -> Self {
        Self { position, ..self }
    }
}

/// Radians or millimetres per unit of a position.
fn natural(turns: bool) -> f64 {
    if turns { f64::to_radians(1.) } else { 1. }
}

fn turns(joint: &Value) -> bool {
    joint["kind"].as_str() == Some("revolute")
}

fn friction(joint: &Value) -> f64 {
    joint["friction"].as_f64().unwrap_or(0.)
}

/// Whether anything in an assembly has a mass or friction.
pub(super) fn loaded(components: &[Value]) -> bool {
    (components.iter()).any(|c| !c["mass"].is_null() || !c["mate"]["joint"]["friction"].is_null())
}

pub(super) fn bodies<'a>(components: &'a [Value], path: &str) -> Result<Vec<Body<'a>>> {
    let mut out = Vec::new();
    for c in components {
        let component = c["id"].as_str().unwrap_or("");
        let refused = |message: &str| {
            let message = format!("{message} of {component}.");
            Err(Error::new("invalid_assembly", path, message))
        };
        if friction(&c["mate"]["joint"]) < 0. {
            return refused("Friction must not be negative in the joint");
        }
        let mass = &c["mass"];
        if mass.is_null() {
            continue;
        }
        let inertia = &mass["inertia"];
        let body = Body {
            component,
            grams: mass["grams"].as_f64().unwrap_or(0.),
            center: vector(&mass["center"]),
            inertia: if inertia.is_null() {
                [0.; 3]
            } else {
                vector(inertia)
            },
        };
        if body.grams <= 0. {
            return refused("Mass must be positive in the part");
        }
        let [x, y, z] = body.inertia;
        let slack = 1e-9 * (x + y + z);
        if [x, y, z].iter().any(|v| *v < 0.)
            || [[x, y, z], [y, z, x], [z, x, y]]
                .iter()
                .any(|[a, b, c]| *c > a + b + slack)
        {
            return refused("No body has the three moments of inertia");
        }
        out.push(body);
    }
    Ok(out)
}

fn point(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|j| m[4 * i + j] * p[j]).sum::<f64>() + m[4 * i + 3])
}

impl<'a> Mechanism<'a> {
    fn frames(&self, positions: &[f64], drive: Drive<'a>) -> Result<Vec<Matrix>> {
        let mut solver = self.solver(positions, drive);
        (self.bodies.iter())
            .map(|b| solver.solve(b.component))
            .collect()
    }

    /// Inertia at the joint, and the load that holds the parts up.
    fn moved_by(&self, at: &[f64], driven: Driven<'a>, rates: &[f64]) -> Result<[f64; 2]> {
        let half = 1e-5 * self.size;
        let step = half * unit(self.size, driven.turns);
        let shifted = |by: f64| {
            let at: Vec<f64> = at.iter().zip(rates).map(|(p, r)| p + by * r).collect();
            self.frames(&at, driven.at(driven.position + by).drive())
        };
        let (more, less) = (shifted(step)?, shifted(-step)?);
        let now = self.frames(at, driven.drive())?;
        let span = 2. * step * natural(driven.turns);
        let [mut inertia, mut holding] = [0.; 2];
        for (((body, a), b), m) in self.bodies.iter().zip(&more).zip(&less).zip(&now) {
            let (p, q) = (point(a, body.center), point(b, body.center));
            let speed: [f64; 3] = std::array::from_fn(|i| (p[i] - q[i]) / span);
            inertia += body.grams * square(&speed);
            holding += body.grams * WEIGHT * speed[2];
            // The turn from one frame to the other.
            let turn = |i: usize, j: usize| {
                (0..3)
                    .map(|k| a[4 * i + k] * b[4 * j + k] - a[4 * j + k] * b[4 * i + k])
                    .sum::<f64>()
                    / (2. * span)
            };
            let spin = [turn(2, 1), turn(0, 2), turn(1, 0)];
            for (axis, moment) in body.inertia.iter().enumerate() {
                let along: f64 = (0..3).map(|i| spin[i] * m[4 * i + axis]).sum();
                inertia += moment * along * along;
            }
        }
        Ok([inertia, holding])
    }

    /// Inertia with the driven joint a little further and the chains closed again.
    fn inertia_beside(&self, at: &[f64], driven: Driven<'a>) -> Result<Option<f64>> {
        let (at, _) = self.descend(at.to_vec(), driven.drive())?;
        if !(self.gaps(&at, driven.drive())?.iter()).all(|g| g.distance <= MET && g.turn <= MET) {
            return Ok(None);
        }
        let Some(rates) = self.rates(&at, driven)? else {
            return Ok(None);
        };
        Ok(Some(self.moved_by(&at, driven, &rates)?[0]))
    }

    /// What the joint works against, or nothing when it moves nothing that has a mass or friction.
    pub(super) fn load(
        &self,
        at: &[f64],
        driven: Driven<'a>,
        rates: &[f64],
    ) -> Result<Option<Value>> {
        let [inertia, holding] = self.moved_by(at, driven, rates)?;
        let own = natural(driven.turns);
        let mut rubbing = friction(&self.components[driven.id]["mate"]["joint"]);
        for (joint, rate) in self.joints.iter().zip(rates) {
            let joint = &self.components[joint.component]["mate"]["joint"];
            rubbing += friction(joint) * (rate * natural(turns(joint)) / own).abs();
        }
        if inertia == 0. && rubbing == 0. {
            return Ok(None);
        }
        let step = 1e-3 * self.size * unit(self.size, driven.turns);
        let beside = |by: f64| {
            let at: Vec<f64> = at.iter().zip(rates).map(|(p, r)| p + by * r).collect();
            self.inertia_beside(&at, driven.at(driven.position + by))
        };
        let change = match (beside(step)?, beside(-step)?) {
            (Some(more), Some(less)) => {
                let change = (more - less) / (2. * step * own);
                // Less than this is the rounding of the differences.
                Some(if change.abs() < 1e-7 * inertia {
                    0.
                } else {
                    change
                })
            }
            _ => None,
        };
        Ok(Some(json!({
            "inertia": inertia,
            "inertia_change": change,
            "holding": holding,
            "friction": rubbing,
        })))
    }
}
