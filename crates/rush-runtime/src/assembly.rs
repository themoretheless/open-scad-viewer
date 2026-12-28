use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use value_codec::{Value, json};

#[path = "assembly/closure.rs"]
mod closure;
pub use closure::close;

pub type Matrix = [f64; 16];
pub fn multiply(a: Matrix, b: Matrix) -> Matrix {
    use math_core::affine::{from_row_major, multiply, to_row_major};
    to_row_major(multiply(from_row_major(a), from_row_major(b)))
}
fn vector(v: &Value) -> [f64; 3] {
    [
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
    ]
}
pub fn frame(origin: [f64; 3], rotation: [f64; 3]) -> Matrix {
    math_core::affine::to_row_major(math_core::affine::frame(origin, rotation))
}

fn frame_value(v: &Value) -> Matrix {
    frame(vector(&v["origin"]), vector(&v["rotation"]))
}
fn inverse(m: Matrix) -> Matrix {
    use math_core::affine::{from_row_major, inverse_rigid, to_row_major};
    to_row_major(inverse_rigid(from_row_major(m)))
}

pub fn matrix_json(m: Matrix) -> Value {
    json!([&m[0..4], &m[4..8], &m[8..12], &m[12..16]])
}
struct Solver<'a> {
    components: HashMap<&'a str, &'a Value>,
    /// Joints that take another position than their component states.
    positions: HashMap<&'a str, f64>,
    solved: HashMap<&'a str, Matrix>,
    active: HashSet<&'a str>,
    path: &'a str,
}
impl<'a> Solver<'a> {
    fn new(
        components: HashMap<&'a str, &'a Value>,
        positions: HashMap<&'a str, f64>,
        path: &'a str,
    ) -> Self {
        let solved = HashMap::with_capacity(components.len());
        Self {
            components,
            positions,
            solved,
            active: HashSet::new(),
            path,
        }
    }
    fn err(&self, message: impl Into<String>) -> Error {
        Error::new("invalid_assembly", self.path, message)
    }
    fn anchor(&self, id: &str, name: &str) -> Result<&'a Value> {
        let c = self
            .components
            .get(id)
            .ok_or_else(|| self.err(format!("Unknown component {id}.")))?;
        let a = c["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"].as_str() == Some(name))
            .ok_or_else(|| self.err(format!("Unknown anchor {id}.{name}.")))?;
        Ok(a)
    }
    fn solve(&mut self, id: &'a str) -> Result<Matrix> {
        if let Some(m) = self.solved.get(id) {
            return Ok(*m);
        }
        let c = *self
            .components
            .get(id)
            .ok_or_else(|| self.err(format!("Unknown component {id}.")))?;
        if !self.active.insert(id) {
            return Err(self.err(format!("Cyclic mate through {id}.")));
        }
        let matrix = if !c["placement"].is_null() {
            frame_value(&c["placement"])
        } else {
            let m = &c["mate"];
            let j = &m["joint"];
            let mut position = 0.;
            let kind = j["kind"].as_str().unwrap_or("");
            if !j.is_null() {
                let min = j["min"].as_f64().unwrap();
                let max = j["max"].as_f64().unwrap();
                position = j["position"].as_f64().unwrap();
                if let Some(other) = self.positions.get(id) {
                    position = *other;
                } else if min > max || position < min || position > max {
                    return Err(self.err(format!("Joint {id} is outside its limits.")));
                }
            }
            let offset = frame(
                [0., 0., if kind == "slider" { position } else { 0. }],
                [0., 0., if kind == "revolute" { position } else { 0. }],
            );
            let target = m["component"].as_str().unwrap();
            multiply(
                multiply(
                    multiply(
                        self.solve(target)?,
                        frame_value(self.anchor(target, m["anchor"].as_str().unwrap())?),
                    ),
                    multiply(
                        frame([0., 0., m["gap"].as_f64().unwrap()], vector(&m["rotation"])),
                        offset,
                    ),
                ),
                inverse(frame_value(
                    self.anchor(id, m["own_anchor"].as_str().unwrap())?,
                )),
            )
        };
        if matrix.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
            return Err(self.err("Assembly transform exceeds numeric limits."));
        }
        self.active.remove(id);
        self.solved.insert(id, matrix);
        Ok(matrix)
    }
}
fn components_by_id<'a>(
    components: &'a [Value],
    path: &str,
) -> Result<HashMap<&'a str, &'a Value>> {
    let mut by_id = HashMap::with_capacity(components.len());
    for c in components {
        if by_id.insert(c["id"].as_str().unwrap(), c).is_some() {
            return Err(Error::new(
                "invalid_assembly",
                path,
                "Component IDs must be unique.",
            ));
        }
    }
    Ok(by_id)
}
/// Every component has distinct anchors and one way to stand.
fn check(components: &[Value], path: &str) -> Result<()> {
    let refused = |message: String| Err(Error::new("invalid_assembly", path, message));
    for c in components {
        let id = c["id"].as_str().unwrap();
        let mut anchors = HashSet::new();
        for a in c["anchors"].as_array().unwrap() {
            if !anchors.insert(a["id"].as_str().unwrap()) {
                return refused(format!("Duplicate anchor in {id}."));
            }
        }
        if c["placement"].is_null() == c["mate"].is_null() {
            return refused(format!(
                "Component {id} must have exactly one placement or mate."
            ));
        }
    }
    Ok(())
}
pub fn place(components: &[Value], path: &str) -> Result<Vec<Value>> {
    let mut s = Solver::new(components_by_id(components, path)?, HashMap::new(), path);
    check(components, path)?;
    let mut out = Vec::with_capacity(components.len());
    for c in components {
        let id = c["id"].as_str().unwrap();
        let matrix = s.solve(id)?;
        let anchors: Vec<Value> = c["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| json!({"id":a["id"],"matrix":multiply(matrix,frame_value(a))}))
            .collect();
        out.push(json!({"id":id,"input":c["input"],"joint":c["mate"]["joint"],"matrix":matrix,"anchors":anchors}));
    }
    Ok(out)
}
pub fn read_matrix(v: &Value) -> Matrix {
    let mut m = [0.; 16];
    for (i, x) in v.as_array().unwrap().iter().enumerate() {
        m[i] = x.as_f64().unwrap();
    }
    m
}
