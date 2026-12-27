//! What bodies show in one view, what of it is hidden, and the paths of all that.
use super::*;
use std::collections::{BTreeMap, btree_map::Entry};

const MAX_TRIANGLES: usize = 500_000;
/// Edge spans of exact bodies.
const MAX_CURVES: usize = 20_000;
/// Edges of bodies known by their meshes.
const MAX_FACETS: usize = 100_000;
const MAX_PATHS: usize = 20_000;
/// A surface nearer to a line than this does not hide it.
const BAND: f64 = 1e-5;

/// Lines of one view before anything is hidden.
struct Shown {
    view: String,
    /// Exact bodies are asked by their surfaces and not by their meshes.
    surfaces: bool,
    curves: Vec<Curve>,
    /// Edges of bodies without exact geometry.
    facets: Vec<Curve>,
    tracer: silhouettes::Tracer,
    shades: Vec<faces::Shade>,
    triangles: Vec<meshes::Facet>,
    references: Vec<Value>,
    approximate: bool,
}
impl Shown {
    fn add(&mut self, body: &Value, threads: &[thread_marks::Thread]) -> Result<()> {
        let mesh: Mesh = field(body, "mesh")?;
        mesh.validate()?;
        let model: Option<brep_core::Model> = if body.get("brep").is_some_and(|b| !b.is_null()) { Some(field(body, "brep")?) } else { None };
        if let Some(model) = &model {
            model.validate()?;
        }
        if model.is_none() || !self.surfaces {
            if self.triangles.len() + mesh.indices.len() / 3 > MAX_TRIANGLES {
                return Err(resource(format!("Drawing exceeds {MAX_TRIANGLES} triangles")));
            }
            let planes = model.as_ref().map(|model| faces::planes(model, &self.view));
            self.triangles.extend(meshes::facets(&mesh, &self.view, planes.as_deref()));
        }
        if let Some(model) = model {
            return self.add_exact(&model, body, threads);
        }
        self.approximate = true;
        self.facets.extend(meshes::lines(&mesh, &self.view)?);
        if self.facets.len() > MAX_FACETS {
            return Err(resource(format!("Drawing exceeds {MAX_FACETS} edges of meshes")));
        }
        Ok(())
    }
    fn add_exact(&mut self, model: &brep_core::Model, body: &Value, threads: &[thread_marks::Thread]) -> Result<()> {
        let view = &self.view;
        let vertices: Vec<_> = model.vertices.iter().map(|v| project(&v.point, view)).collect();
        self.references.push(json!({"bodyId":body["id"],"topologySignature":topology_signature(model),"vertices":vertices,"vertexIds":model.1.vertices.clone()}));
        if self.surfaces {
            faces::add(model, view, &mut self.shades)?;
        }
        let modeled = thread_marks::modeled(threads, body);
        let turns: Vec<bool> =
            model.edges.iter().map(|edge| modeled.iter().any(|thread| thread.holds(&edge.curve))).collect();
        // An edge next to its own faces has to stay inside the band of the visibility test.
        let closeness = if self.surfaces { BAND / 2. } else { 1e-3 };
        for ((edge, inner), turn) in model.edges.iter().zip(seams::inner(model, view)).zip(&turns) {
            if inner || *turn {
                continue;
            }
            for segment in edge.curve.decompose()? {
                let mut c = segment.definition().clone();
                for p in &mut c.control_points {
                    *p = project(p, view).to_vec();
                }
                if curve_path(&c).is_ok() {
                    self.curves.push(c);
                } else {
                    self.approximate = true;
                    cubics::fit(&c, closeness, &mut self.curves)?;
                }
            }
            check_curves(&self.curves)?;
        }
        self.tracer.add(model, view, &turns)
    }
}
fn check_curves(curves: &[Curve]) -> Result<()> {
    if curves.len() > MAX_CURVES {
        return Err(resource(format!("Drawing exceeds {MAX_CURVES} edge spans")));
    }
    Ok(())
}

/// Low and high corner of what is drawn.
fn bounds<'a>(curves: impl Iterator<Item = &'a Curve>) -> Result<[f64; 4]> {
    let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for c in curves {
        for k in 0..2 {
            let mut parameters = c.domain().to_vec();
            parameters.extend(nurbs_core::curve_extrema::axis_extrema(c, k)?);
            for t in parameters {
                let value = c.evaluate(t)?.point[k];
                bounds[k] = bounds[k].min(value);
                bounds[k + 2] = bounds[k + 2].max(value);
            }
        }
    }
    Ok(bounds)
}

/// The drawn curves. Of those that lie on each other one is drawn, a visible one if there is one.
struct Paths {
    paths: Vec<Value>,
    places: BTreeMap<[[i64; 2]; 3], usize>,
}
impl Paths {
    /// `kind` names thin lines of threads and outlines.
    fn push(&mut self, c: &Curve, hidden: bool, kind: Option<&str>) -> Result<()> {
        let mut path = json!({"d":curve_path(c)?,"hidden":hidden});
        if let Some(kind) = kind {
            path[kind] = json!(true);
        }
        match self.places.entry(place(c)?) {
            Entry::Vacant(place) => {
                place.insert(self.paths.len());
                self.paths.push(path);
            }
            Entry::Occupied(place) if !hidden && self.paths[*place.get()]["hidden"] == true => {
                self.paths[*place.get()] = path;
            }
            Entry::Occupied(_) => {}
        }
        Ok(())
    }
}

pub fn drawing(v: &Value) -> Result<Value> {
    let bodies: Vec<Value> = field(v, "bodies")?;
    let view: String = field(v, "view")?;
    let hidden: String = field(v, "hidden")?;
    if bodies.is_empty()
        || bodies.len() > 200
        || !matches!(view.as_str(), "top" | "front" | "right")
        || !matches!(hidden.as_str(), "show" | "hide" | "dash")
    {
        return Err(input("Invalid drawing projection options"));
    }
    let occlusion = v.get("occlusion").and_then(Value::as_str).unwrap_or("mesh");
    if !matches!(occlusion, "mesh" | "brep") {
        return Err(input("Invalid drawing occlusion mode"));
    }
    let surfaces = occlusion == "brep";
    let dimensions = linked_dimensions(v, &bodies, &view)?;
    let threads = thread_marks::read(v)?;
    let mut stages = Stage::new(STAGE, 10);
    stages.step()?;
    let mut shown = Shown {
        view,
        surfaces,
        curves: vec![],
        facets: vec![],
        tracer: silhouettes::Tracer::new(),
        shades: vec![],
        triangles: vec![],
        references: vec![],
        approximate: false,
    };
    let mut stage = Stage::new(STAGE, bodies.len());
    for body in &bodies {
        stage.step()?;
        shown.add(body, &threads)?;
    }
    drop(stage);
    let Shown { view, mut curves, facets, tracer, mut shades, triangles, references, mut approximate, .. } = shown;
    curves.extend(threads.iter().filter(|t| t.modeled).flat_map(|t| t.bore(&view)));
    check_curves(&curves)?;
    let exact = curves.len();
    curves.extend(facets);
    let plain = curves.len();
    // Meshes stand for the surfaces of exact bodies only when asked to.
    let coarse = !surfaces && !references.is_empty();
    let geometry = match (triangles.is_empty(), coarse || references.is_empty()) {
        (true, _) => "brep",
        (_, true) => "mesh",
        _ => "mixed",
    };
    faces::sort(&mut shades);
    let meshes = meshes::Meshes::new(triangles);
    let slack = meshes.slack().unwrap_or(BAND);
    // Outlines have a work budget of their own.
    let work = std::cell::Cell::new(0);
    let covered = |point, along| {
        let mut own = work.get();
        let state = faces::covered(point, along, &meshes, &shades, BAND, &mut own);
        work.set(own);
        state
    };
    let show = hidden == "show";
    stages.steps(4)?;
    let marks: Vec<Curve> = threads.iter().flat_map(|t| t.marks(&view)).collect();
    let lines = silhouettes::Lines::new(&tracer, &curves, if coarse { 0.05 } else { 1e-4 }, !show)?;
    let (outlines, precise) = tracer.draw(&lines, covered, show)?;
    approximate |= !precise;
    let bounds = bounds(curves.iter().chain(outlines.iter().map(|(c, _)| c)))?;
    curves.extend(marks);
    stages.steps(5)?;
    let mut drawn = Paths { paths: vec![], places: BTreeMap::new() };
    // Straight pieces, of which the visible ones of exact bodies are drawn already.
    let (mut known, mut pieces) = (vec![], vec![]);
    let mut stage = Stage::new(STAGE, curves.len());
    for (index, source) in curves.iter().enumerate() {
        stage.step()?;
        let [start, end] = source.domain();
        let ranges = if show { vec![(start, end, false)] } else { lines.split(index, source, covered)? };
        for (a, b, is_hidden) in ranges {
            let c = if [a, b] == [start, end] { source.clone() } else { source.trim(a, b)? };
            let size = thread_marks::reach(&c);
            if index >= plain {
                // Next to a coarse mesh crumbs of the thin lines are left.
                if size > if coarse { 0.1 } else { segments::NEAR } {
                    drawn.push(&c, is_hidden, Some("thread"))?;
                }
                continue;
            }
            // Seen end-on it is a point.
            if size <= segments::NEAR {
                continue;
            }
            let ends = segments::straight(&c)?;
            known.extend(ends.map(|ends| (ends, is_hidden)));
            match ends {
                Some(_) if is_hidden => {}
                Some(ends) if index >= exact => pieces.push((ends, false)),
                _ => drawn.push(&c, is_hidden, None)?,
            }
        }
    }
    for (c, is_hidden) in &outlines {
        let ends = segments::straight(c)?;
        known.extend(ends.map(|ends| (ends, *is_hidden)));
        if !(*is_hidden && ends.is_some()) {
            drawn.push(c, *is_hidden, Some("outline"))?;
        }
    }
    pieces.extend(segments::hidden(&known).into_iter().map(|ends| (ends, true)));
    for (chain, is_hidden) in segments::joined(&pieces) {
        let mut d = String::new();
        for (i, [x, y]) in chain.iter().enumerate() {
            let _ = write!(d, "{}{x} {y} ", if i == 0 { 'M' } else { 'L' });
        }
        drawn.paths.push(json!({"d":d.trim_end(),"hidden":is_hidden}));
    }
    let mut paths = drawn.paths;
    if hidden == "hide" {
        paths.retain(|path| path["hidden"] == false);
    }
    if paths.len() > MAX_PATHS {
        return Err(resource(format!("Drawing exceeds {MAX_PATHS} path fragments")));
    }
    Ok(
        json!({"paths":paths,"bounds":bounds,"approximate":approximate,"occlusionToleranceMm":slack,"occlusionGeometry":geometry,"dimensions":dimensions,"references":references}),
    )
}

/// Both ends and the middle of a projected curve in nanometres, the same for either direction.
fn place(c: &Curve) -> Result<[[i64; 2]; 3]> {
    let [a, b] = c.domain();
    let at = |t: f64| -> Result<[i64; 2]> {
        let p = c.evaluate(t)?.point;
        Ok([p[0], p[1]].map(|x| (x * 1e6).round() as i64))
    };
    let (start, end) = (at(a)?, at(b)?);
    Ok([start.min(end), at((a + b) / 2.)?, start.max(end)])
}
