use super::*;
use brep_core::feature_graph::{Feature, FeatureGraph};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Step {
    pub id: String,
    edit: Value,
    deps: BTreeSet<String>,
    suppressed: bool,
}

#[derive(Default)]
pub(super) struct Plan {
    steps: Vec<Step>,
}

pub(super) struct Revision {
    pub model: Model,
    pub steps: Vec<Value>,
    pub hash: String,
    owners: BTreeMap<String, String>,
}

fn id_of(change: &Value) -> Result<String> {
    let id = field::<String>(change, "id")?;
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(input(
            "Use a 1 to 64 character step ID with letters, digits, dot, underscore or hyphen",
        ));
    }
    Ok(id)
}
fn inputs(op: &Value) -> Result<Vec<String>> {
    let k = fields(op)?;
    if k == "recognize"
        || op["dryRun"].as_bool() == Some(true)
        || op["strategy"].as_str() == Some("cap")
    {
        return Err(input(
            "Analysis, dry runs and opening a sheet are unavailable in solid history",
        ));
    }
    let mut ids = if op.get("faceIds").is_some() {
        field::<Vec<String>>(op, "faceIds")?
    } else {
        vec![]
    };
    if k == "merge-grid"
        && (!(2..=64).contains(&ids.len())
            || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
            || ids.iter().any(|name| !name.starts_with("f:")))
    {
        return Err(input(
            "A tensor grid needs 2 to 64 distinct face identities",
        ));
    }
    if k == "reface" {
        reface::plan(op, &ids)?;
    }
    if k == "resize-round" {
        resize_round::plan(op, &ids)?;
    }
    if k == "tooth" {
        tooth::plan(op)?;
    }
    if k == "lighten" {
        lighten::plan(op)?;
    }
    if k == "hole" {
        hole::plan(op)?;
    }
    if k == "boss-thread" {
        boss_thread::plan(op)?;
    }
    if k == "blend" {
        ids.extend(blend::inputs(op)?);
    }
    if k == "split-face" {
        ids.extend(field::<Vec<String>>(op, "vertices")?);
    }
    for key in ["face", "edge", "vertex"] {
        if op.get(key).is_some() {
            ids.push(field(op, key)?)
        }
    }
    for name in &ids {
        TopoId::parse(name).map_err(input)?;
    }
    Ok(ids)
}

impl Revision {
    pub(super) fn normalize(&self, mut change: Value) -> Result<Value> {
        if change["type"].as_str() == Some("append") {
            let op = canonical(&self.model, &change["edit"])?;
            let mut deps = if change.get("dependsOn").is_some() {
                let ids = field::<Vec<String>>(&change, "dependsOn")?;
                let deps: BTreeSet<_> = ids.iter().cloned().collect();
                if deps.len() != ids.len() || deps.len() > MAX_EVENTS {
                    return Err(input(
                        "Provide distinct dependency IDs within the history limit",
                    ));
                }
                deps
            } else {
                BTreeSet::new()
            };
            for id in inputs(&op)? {
                if let Some(owner) = self.owners.get(&id) {
                    deps.insert(owner.clone());
                }
            }
            change["edit"] = op;
            change["dependsOn"] = json!(deps.into_iter().collect::<Vec<_>>());
        }
        Ok(change)
    }
}

impl Plan {
    fn graph(&self) -> Result<FeatureGraph> {
        let g = FeatureGraph::new(
            self.steps
                .iter()
                .map(|s| {
                    Feature::new(s.id.clone(), s.id.clone())
                        .with_dependencies(s.deps.iter().cloned())
                        .with_suppressed(s.suppressed)
                })
                .collect(),
        )?;
        g.validate_order(g.order())?;
        Ok(g)
    }
    /// Every step in order: its ID and its edit.
    pub(super) fn edits(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.steps.iter().map(|s| (s.id.as_str(), &s.edit))
    }
    pub(super) fn apply(&mut self, change: &Value) -> Result<()> {
        let id = id_of(change)?;
        let check = |extra: &[&str]| {
            let mut keys = vec!["type", "id"];
            keys.extend_from_slice(extra);
            require_exact_fields(change, &keys, "Direct history change")
        };
        let pos = || {
            self.steps
                .iter()
                .position(|s| s.id == id)
                .ok_or_else(|| input("Unknown direct step"))
        };
        match change["type"].as_str() {
            Some("append") => {
                check(&["dependsOn", "edit"])?;
                let mut deps = BTreeSet::new();
                for dep in field::<Vec<String>>(change, "dependsOn")? {
                    if !deps.insert(dep) {
                        return Err(input("Repeated feature dependency"));
                    }
                }
                inputs(&change["edit"])?;
                self.steps.push(Step {
                    id,
                    edit: change["edit"].clone(),
                    deps,
                    suppressed: false,
                })
            }
            Some("revise") => {
                let moved = change.get("dependents");
                check(if moved.is_some() { &["edit", "dependents"] } else { &["edit"] })?;
                inputs(&change["edit"])?;
                let i = pos()?;
                self.steps[i].edit = change["edit"].clone();
                if moved.is_some() {
                    self.rebind(i, &field::<Vec<Value>>(change, "dependents")?)?;
                }
            }
            Some("suppress") => {
                check(&["suppressed"])?;
                let i = pos()?;
                self.steps[i].suppressed = field(change, "suppressed")?;
            }
            Some("reorder") => {
                check(&["index"])?;
                let to = field(change, "index")?;
                let r = self.graph()?.reorder(&id, to)?;
                let s = self.steps.remove(r.previous_position);
                self.steps.insert(r.new_position, s)
            }
            Some("remove") => {
                check(&[])?;
                let i = pos()?;
                self.steps.remove(i);
            }
            _ => return Err(input("Choose append, revise, suppress, reorder or remove")),
        }
        self.graph()?;
        Ok(())
    }

    /// Give later steps the new names of what they start from; nothing else about them may change.
    fn rebind(&mut self, revised: usize, moved: &[Value]) -> Result<()> {
        let mut from = revised + 1;
        for row in moved {
            require_exact_fields(row, &["id", "edit"], "Rebound direct step")?;
            let found = self.steps[from..].iter().position(|s| row["id"].as_str() == Some(&s.id));
            let i = from + found.ok_or_else(|| input("A rebound step must follow the revised one"))?;
            let old = inputs(&self.steps[i].edit)?;
            let new = inputs(&row["edit"])?;
            if old.len() != new.len() || row["edit"]["kind"] != self.steps[i].edit["kind"] {
                return Err(input("A rebound step may only change its references"));
            }
            self.steps[i].edit = row["edit"].clone();
            from = i + 1;
        }
        Ok(())
    }

    pub(super) fn rebuild(&self, stock: &Model) -> Result<Revision> {
        let g = self.graph()?;
        let mut owners = BTreeMap::new();
        let mut reports = BTreeMap::new();
        let rebuilt = g.trial_rebuild(g.order(), stock, |ctx| {
            let s = self
                .steps
                .iter()
                .find(|s| s.id == ctx.feature().id)
                .ok_or_else(|| input("Missing feature"))?;
            for id in inputs(&s.edit)? {
                if let Some(owner) = owners.get(&id)
                    && !s.deps.contains(owner)
                {
                    return Err(input("A reference changed its producing feature"));
                }
            }
            let old = ctx.model();
            let (next, report) = perform(old, &s.edit)?;
            if !report["closed"].as_bool().unwrap_or(false)
                || next.bodies.len() != 1
                || next.faces.len() > 4096
                || next.edges.len() > 16384
            {
                return Err(input(
                    "A direct history step must produce one closed solid within the topology limit",
                ));
            }
            let before: BTreeSet<_> = old
                .1
                .faces
                .iter()
                .chain(&old.1.edges)
                .chain(&old.1.vertices)
                .copied()
                .collect();
            let mut newer = BTreeMap::new();
            for addr in next
                .1
                .faces
                .iter()
                .chain(&next.1.edges)
                .chain(&next.1.vertices)
            {
                let key = addr.to_string();
                if !before.contains(addr) {
                    newer.insert(key, s.id.clone());
                } else if let Some(owner) = owners.remove(&key) {
                    newer.insert(key, owner);
                }
            }
            owners = newer;
            reports.insert(s.id.clone(), report);
            Ok(next)
        })?;
        for s in &self.steps {
            let Some(report) = reports.get_mut(&s.id) else { continue };
            if report.get("thread").is_some() {
                // Later steps may fill or cut away the hole: only walls that are still there count.
                let model = &rebuilt.model;
                let mut faces = vec![];
                // A designation on a boss makes no faces of its own.
                let named = report["thread"]["external"] == true && report["thread"]["modeled"] == false;
                for (i, name) in model.1.faces.iter().enumerate() {
                    if (named || owners.get(&name.to_string()) == Some(&s.id))
                        && thread_wall(&model.faces[i].surface, &report["thread"], &s.edit)?
                    {
                        faces.push(i);
                    }
                }
                report["thread"]["present"] = json!(!faces.is_empty());
                report["thread"]["faces"] = json!(faces);
            }
        }
        let mut steps = vec![];
        for s in &self.steps {
            let positions = g.allowed_positions(&s.id)?.positions;
            let skipped = rebuilt.suppression.is_skipped(&s.id);
            steps.push(
                json!({"id":s.id,"edit":s.edit,"dependsOn":s.deps.iter().collect::<Vec<_>>(),
                "suppressed":s.suppressed,"dangling":skipped&&!s.suppressed,
                "allowed":[*positions.start(),*positions.end()],"report":reports.remove(&s.id)}),
            );
        }
        let hash = digest::body(&rebuilt.model)?;
        Ok(Revision {
            model: rebuilt.model,
            hash,
            steps,
            owners,
        })
    }
}

/// A wall of the drilled cylinder that a designated thread is cut in, or one of the turns of a modeled thread.
fn thread_wall(surface: &nurbs_core::surface::Surface, thread: &Value, edit: &Value) -> Result<bool> {
    if surface.degree_u.max(surface.degree_v) < 2 {
        return Ok(false);
    }
    let [origin, axis]: [[f64; 3]; 2] = [field(thread, "originMm")?, field(thread, "direction")?];
    let [start, end]: [f64; 2] = field(thread, "spanMm")?;
    let external = thread["external"].as_bool() == Some(true);
    // The hole of a designated thread, or the narrowest circle of a modeled one.
    let drilled: f64 = field(if external { thread } else { edit }, "diameterMm")?;
    let minor: f64 = field(thread, "minorDiameterMm")?;
    let nominal = if external { minor } else { minor.max(drilled) } / 2.;
    let modeled: bool = field(thread, "modeled")?;
    let lead = field::<f64>(thread, "lengthMm")? / field::<f64>(thread, "turns")?;
    let [us, vs] = [(&surface.knots_u, surface.degree_u), (&surface.knots_v, surface.degree_v)]
        .map(|(knots, degree)| [knots[degree], knots[knots.len() - degree - 1]]);
    if modeled {
        // The faces of a lead-in cone go around the axis at one height, the turns climb.
        let height = |v: f64| -> Result<f64> {
            let p = surface.evaluate((us[0] + us[1]) / 2., vs[0] + (vs[1] - vs[0]) * v)?.point;
            Ok((0..3).map(|i| p[i] * axis[i]).sum())
        };
        if (height(0.8)? - height(0.2)?).abs() < lead * 1e-3 {
            return Ok(false);
        }
    }
    // Modeled walls keep to the ideal ones within a thousandth of the diameter.
    for part in [0.2, 0.5, 0.7] {
        let at = |[a, b]: [f64; 2], part: f64| a + (b - a) * part;
        let p = surface.evaluate(at(us, part), at(vs, 1. - part))?.point;
        let v: [f64; 3] = std::array::from_fn(|i| p[i] - origin[i]);
        let along: f64 = (0..3).map(|i| v[i] * axis[i]).sum();
        let radius = (0..3).map(|i| (v[i] - along * axis[i]).powi(2)).sum::<f64>().sqrt();
        let wall = if modeled {
            // The surface of a wall that the end of the thread cuts goes on for up to a turn.
            along > start - lead && along < end + lead && radius > nominal * 0.997 && (!external || radius < drilled / 2.)
        } else {
            // Another boss of the same diameter may stand on the same axis.
            let beside = external && !(0. ..=field::<f64>(thread, "bossHeightMm")?).contains(&along);
            (radius - drilled / 2.).abs() < 1e-6 && !beside
        };
        if !wall {
            return Ok(false);
        }
    }
    Ok(true)
}
