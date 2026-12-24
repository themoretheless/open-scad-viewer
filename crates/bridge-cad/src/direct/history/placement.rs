//! Keep authoring coordinates fixed. A placement maps *every* revision,
//! including the redo tail, to world coordinates; it is not a new edit.
use super::*;
pub(super) type Matrix = [[f64; 4]; 4];

fn composed(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}

fn validate(matrix: Matrix) -> Result<Matrix> {
    if matrix[3] != [0., 0., 0., 1.] || !matrix.iter().flatten().all(|x| x.is_finite()) {
        return Err(input("Use a finite affine 4 x 4 matrix in row-major order"));
    }
    Ok(matrix)
}

pub(super) fn source(mut value: Value) -> Result<(Value, Model, Option<Matrix>)> {
    let mut frame = None;
    if value["kind"].as_str() == Some("placed") {
        require_exact_fields(&value, &["kind", "stock", "matrix"], "Placed direct stock")?;
        frame = Some(validate(field(&value, "matrix")?)?);
        value = value["stock"].take();
    }
    let mut v = json!({"model":value});
    let stock = model(&mut v)?;
    if value.get("kind").is_none() {
        value = encode(&stock)?;
    }
    if let Some(matrix) = frame {
        value = json!({"kind":"placed","stock":value,"matrix":matrix});
    }
    Ok((value, stock, frame))
}

pub(super) fn place(m: &Model, frame: Matrix) -> Result<Model> {
    let placed = brep_core::transform::affine(m, frame)?;
    checked(&placed)?;
    Ok(placed)
}

/// The axis of a thread moves with the body. A scaled hole no longer has the sizes of its designation,
/// and a mirrored one turns the other way.
fn move_thread(thread: &mut Value, m: Matrix) -> Result<()> {
    let [origin, direction]: [[f64; 3]; 2] = [field(thread, "originMm")?, field(thread, "direction")?];
    let turned = |v: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum::<f64>() + 0.) };
    let rigid = (0..3).all(|a| {
        (0..3).all(|b| {
            let product: f64 = (0..3).map(|k| m[k][a] * m[k][b]).sum();
            (product - f64::from(u8::from(a == b))).abs() < 1e-9
        })
    });
    let column = |k: usize| [m[0][k], m[1][k], m[2][k]];
    let [a, b, c] = [column(0), column(1), column(2)];
    let handed = a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    let at = turned(origin);
    thread["originMm"] = json!(std::array::from_fn::<f64, 3, _>(|i| at[i] + m[i][3]));
    thread["direction"] = json!(turned(direction));
    if !rigid || handed < 0. {
        thread["present"] = json!(false);
    }
    Ok(())
}

fn revision_hash(m: &Model, frame: Option<Matrix>) -> Result<String> {
    if let Some(matrix) = frame {
        digest::body(&place(m, matrix)?)
    } else {
        digest::body(m)
    }
}

impl Journal {
    pub(super) fn rebuild(&self, plan: &Plan) -> Result<Revision> {
        let mut rev = plan.rebuild(&self.stock)?;
        if let Some(matrix) = self.frame {
            rev.model = place(&rev.model, matrix)?;
            rev.hash = digest::body(&rev.model)?;
            for step in &mut rev.steps {
                if step["report"].get("thread").is_some() {
                    move_thread(&mut step["report"]["thread"], matrix)?;
                }
            }
        }
        Ok(rev)
    }

    pub(super) fn relocate(self, transform: Matrix) -> Result<Value> {
        let matrix = validate(transform)?;
        let frame = if let Some(old) = self.frame {
            validate(composed(matrix, old))?
        } else {
            matrix
        };
        let source = if self.frame.is_some() {
            &self.source["stock"]
        } else {
            &self.source
        };
        let mut next = Journal::new(json!({"kind":"placed","stock":source,"matrix":frame}))?;
        // Verify each old prefix before attaching the new fingerprints.
        // In particular, never sign an unverified future event after undo.
        let mut plan = Plan::default();
        for row in &self.events {
            let change = &row["change"];
            plan.apply(change)?;
            let local = plan.rebuild(&self.stock)?;
            let old_hash = if self.frame.is_some() {
                revision_hash(&local.model, self.frame)?
            } else {
                local.hash
            };
            if row["resultHash"].as_str() != Some(&old_hash) {
                return Err(invalid_record(
                    "Cannot place a journal with a divergent intermediate body",
                ));
            }
            let hash = revision_hash(&local.model, Some(frame))?;
            let parent = next.fingerprint("digest", &next.root);
            let signature = digest::hash(&parent, change, &hash)?;
            next.events
                .push(json!({"change":change,"resultHash":hash,"digest":signature}));
            next.cursor += 1;
        }
        next.cursor = self.cursor;
        let state = next.replay()?;
        next.output(state)
    }
}
