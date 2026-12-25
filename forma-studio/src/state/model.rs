#[path = "../modeling/face_edit.rs"]
pub(crate) mod face_edit;
#[path = "../scene/group_transform.rs"]
mod group_transform;
#[path = "../modeling/subtract.rs"]
mod subtract;
use crate::{
    history::{Change, Entry, History, SourceRevision},
    sketch_document::Sketch,
};
use openscad_core::{
    eval::{evaluate_source, EvaluatorOptions},
    LanguageProfile,
};
use planar_geometry::{sketch_shapes::CurveKind, sketch_transform::AnalyticCurve};
use polygon_core::Mesh;
use serde_json::{json, Value};
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
pub const ACTIONS: &[&str] = include!(concat!(env!("OUT_DIR"), "/actions.rs"));

pub fn transform_fields() -> &'static [Value] {
    static FIELDS: std::sync::LazyLock<Vec<Value>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(project_json!("scene/transform-fields.json")).unwrap()
    });
    &FIELDS
}

pub const DEFAULT_SPINNER_SOURCE: &str = "// @rush/1
// Шевронный спиннер (вариант 2 — по отверстию и толщинам бортиков без конфликтов радиусов).
// Радиусы шестерён вычисляются автоматически из отверстия hole и толщин бортиков inner_rim / outer_rim.
param hole = 38mm range 10mm..100mm
param inner_rim = 0.6mm range 0.4mm..20mm
param outer_rim = 0.6mm range 0.4mm..20mm
param gap = 0.25mm range 0mm..0.6mm
param height = 6mm range 2mm..30mm
param helix = 35deg range 0deg..45deg

sun_teeth = 32
planet_teeth = 4
ring_teeth = 40
planet_count = 18

// Корень зуба солнца = hole / 2 + inner_rim => модуль шестерён автоматически подстраивается под отверстие и внутренний бортик
sun_root_radius = hole / 2 + inner_rim
gear_scale = sun_root_radius / 22.4mm
gear_module = 1.5mm * gear_scale
// Радиальный зазор (между вершиной одного зуба и впадиной другого) растёт вместе с gap, чтобы верхушки зубьев не приваривались при FDM-печати
clearance = 0.12mm * gear_scale + gap
planet_backlash = gap * 0.45
orbit_radius = gear_module * (sun_teeth + planet_teeth) / 2
ring_rim = outer_rim

validate gap.atMost(0.65mm * gear_scale).message(\"Уменьшите gap: слишком большой боковой зазор для текущего размера зубьев\")
validate inner_rim.atLeast(0.4mm * gear_scale).message(\"Увеличьте inner_rim: слишком тонкий внутренний бортик солнца\")
validate outer_rim.atLeast(0.4mm * gear_scale).message(\"Увеличьте outer_rim: слишком тонкий наружный бортик кольца\")

// Солнце и сателлиты - противоположного наклона, сателлиты и венец - одного.
sun = gear(teeth: sun_teeth, module: gear_module, thickness: height, helix_angle: -helix, herringbone: true,
  bore: hole, clearance: clearance, backlash: gap)
ring = gear(teeth: ring_teeth, module: gear_module, thickness: height, helix_angle: helix, herringbone: true,
  internal: true, rim_width: ring_rim, clearance: clearance, backlash: gap)
planet = gear(teeth: planet_teeth, module: gear_module, thickness: height, helix_angle: helix, herringbone: true,
  clearance: clearance, backlash: planet_backlash)

// Фаза зацепления несмещённого эвольвентного ряда при солнце в нуле.
planets = [for i in 0..<planet_count
  let orbit = i * 360deg / planet_count
  let phase = (1 + sun_teeth / planet_teeth) * orbit + 180deg - 180deg / planet_teeth
  => planet.rotate(z: phase - orbit).translate(x: orbit_radius).rotate(z: orbit)]

show [sun, ring, planets]
";

pub fn is_rush_source(source: &str) -> bool {
    let trimmed = source.trim_start();
    trimmed.strip_prefix("//").is_some_and(|rest| {
        let rest = rest.trim_start();
        rest.strip_prefix("@rush").is_some_and(|tail| {
            tail.is_empty()
                || tail.starts_with(char::is_whitespace)
                || tail
                    .strip_prefix("/1")
                    .is_some_and(|t| t.is_empty() || t.starts_with(char::is_whitespace))
        })
    })
}

fn compile_rush_to_scad(source: &str) -> Result<String, String> {
    let mut graph = rush_frontend::compile_document(source).map_err(|e| e.message)?;
    let nodes = graph["nodes"].take();
    let mut document = value_codec::Map::new();
    document.insert("language".into(), value_codec::json!("rush/ir-1"));
    document.insert("units".into(), value_codec::json!("mm"));
    document.insert("nodes".into(), nodes);
    for key in ["parameters", "root"] {
        document.insert(key.into(), graph[key].take());
    }
    if let Some(segments) = graph.get_mut("segments") {
        document.insert("segments".into(), segments.take());
    }
    for (src_key, dst_key) in [
        ("constraints", "constraints"),
        ("checks", "geometry_assertions"),
    ] {
        if graph[src_key].as_array().is_some_and(|items| !items.is_empty()) {
            document.insert(dst_key.into(), graph[src_key].take());
        }
    }
    let compiled = rush_runtime::compile(value_codec::Value::Object(document))
        .map_err(|e| {
            if e.path.is_empty() {
                e.message
            } else {
                format!("{}: {}", e.path, e.message)
            }
        })?;
    compiled["source"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "Rush runtime did not emit SCAD source".to_owned())
}

pub const AUTO_PALETTE: [[f32; 4]; 8] = [
    [0.26, 0.52, 0.96, 1.0],
    [0.96, 0.52, 0.26, 1.0],
    [0.26, 0.86, 0.56, 1.0],
    [0.86, 0.26, 0.66, 1.0],
    [0.96, 0.86, 0.26, 1.0],
    [0.46, 0.76, 0.86, 1.0],
    [0.76, 0.56, 0.96, 1.0],
    [0.56, 0.86, 0.36, 1.0],
];

pub struct Model {
    pub groups: Arc<crate::scene_groups::SceneGroups>,
    pub curve_match: crate::curve_match::Draft,
    pub loft: crate::loft::Draft,
    pub selected_nurbs: Option<usize>,
    pub active_group: u32,
    pub state: Value,
    sketches: Vec<Sketch>,
    pub extrude_profiles: Vec<usize>,
    pub slot_draft: crate::slot_draft::SlotDraft,
    pub draft: Vec<[f64; 2]>,
    selected_sketch: Option<usize>,
    pub source: String,
    built_source: Arc<str>,
    history: History,
    pub meshes: Vec<Mesh>,
    pub scene_meshes: Vec<Mesh>,
    pub part_meshes: Vec<Mesh>,
    pub part_colors: Vec<[f32; 4]>,
    pub part_body_index: Vec<usize>,
    pub build_program: Option<geometry_ops::solid_program::Program>,
    pub body_sources: Vec<std::ops::Range<usize>>,
    pub scene_part_roots: Vec<usize>,
    pub camera: [f64; 3],
    pub view_center: [f64; 2],
    pub sketch_zoom: f64,
    pub sketch_center: [f64; 2],
    previous: Option<([f64; 3], [f64; 2])>,
    pub selected: Option<usize>,
    edge_cache: std::cell::OnceCell<Result<Vec<crate::body_edges::Edge>, String>>,
    pub face_preview: Option<Mesh>,
    pub split_preview: Option<Mesh>,
    pub dialog: String,
    pub name: String,
    pub dirty: bool,
}

impl Model {
    pub fn new() -> Self {
        let mut model = Self {
            groups: Default::default(),
            curve_match: Default::default(),
            loft: Default::default(),
            selected_nurbs: None,
            active_group: 0,
            state: serde_json::from_str(project_json!("shell/initial-state.json")).unwrap(),
            source: String::new(),
            built_source: Arc::from(""),
            history: History::default(),
            sketches: Vec::new(),
            draft: Vec::new(),
            slot_draft: crate::slot_draft::SlotDraft::new(5.),
            extrude_profiles: Vec::new(),
            selected_sketch: None,
            meshes: vec![],
            scene_meshes: vec![],
            part_meshes: vec![],
            part_colors: vec![],
            part_body_index: vec![],
            build_program: None,
            scene_part_roots: Vec::new(),
            body_sources: Vec::new(),
            camera: crate::viewport::isometric_camera(),
            view_center: [0.; 2],
            sketch_zoom: 1.,
            sketch_center: [0.; 2],
            previous: None,
            selected: None,
            edge_cache: Default::default(),
            face_preview: None,
            split_preview: None,
            dialog: String::new(),
            name: "model.scad".into(),
            dirty: true,
        };
        model.state["splitPercent"] = crate::workbench::project()["splitPercent"].clone();
        if let Err(e) = model.build() {
            model.state["statusSummary"] = json!(e);
        }
        model
    }

    pub fn load_initial_spinner(&mut self) {
        self.name = "spinner.r".into();
        self.source = DEFAULT_SPINNER_SOURCE.into();
        self.built_source = Arc::from("");
        self.history = History::default();
        if let Err(e) = self.build() {
            self.dirty = true;
            self.state["statusSummary"] = json!(e);
        } else {
            let _ = self.dispatch("fitView", &[]);
            self.previous = None;
            self.state["canPreviousView"] = json!(false);
        }
    }

    pub fn brep_bodies(&self) -> impl Iterator<Item = (&Value, &Mesh)> {
        self.groups
            .nurbs
            .iter()
            .filter_map(|(_, object)| match &object.display {
                crate::nurbs::Display::Body(mesh) => Some((&object.definition["brep"], mesh)),
                _ => None,
            })
    }
    pub fn can_export(&self) -> bool {
        !self.dirty && (!self.meshes.is_empty() || self.brep_bodies().next().is_some())
    }

    pub fn sketches(&self) -> &[Sketch] {
        &self.sketches
    }

    pub fn selected_sketch(&self) -> Option<usize> {
        self.selected_sketch
    }

    fn select_sketch(&mut self, index: usize) -> Result<(), String> {
        let snapshot = self.sketches.get(index).ok_or("Unknown sketch")?.snapshot();
        self.select(None);
        self.state["slotEditError"] = json!("");
        self.state["sketch"] = snapshot;
        self.state["selectedSketch"] = json!(index);
        self.state["sketchCount"] = json!(self.sketches.len());
        self.selected_sketch = Some(index);
        Ok(())
    }

    fn commit_sketch(
        &mut self,
        points: Vec<[f64; 2]>,
        closed: bool,
        analytic: Option<AnalyticCurve>,
    ) -> Result<(), String> {
        let sketch = Sketch {
            elevation: 0.,
            kind: self.state["sketchTool"]
                .as_str()
                .ok_or("Expected sketch tool")?
                .to_owned(),
            points,
            closed,
            analytic,
            slot: None,
        };
        self.insert_sketch(sketch)
    }

    fn source_revision(&self) -> SourceRevision {
        SourceRevision {
            built: self.built_source.clone(),
            draft: self.dirty.then(|| self.source.clone()),
            status: self.state["statusSummary"].as_str().unwrap_or("").into(),
            file: self.name.clone(),
        }
    }

    fn selected_edge_indices(&self) -> Vec<usize> {
        self.state["selectedEdges"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i.as_u64().map(|n| n as usize))
            .collect()
    }

    fn history_entry(&self, change: Change) -> Entry {
        Entry {
            active_edge: self.state["selectedEdge"].as_u64(),
            selected_edges: self.selected_edge_indices(),
            face_triangle: self.selected_face_triangle(),
            moved_sketches: Vec::new(),
            groups: self.groups.clone(),
            change,
            nurbs: self.selected_nurbs,
            sketch: self.selected_sketch,
            body: self.selected,
        }
    }

    fn sync_history(&mut self) {
        self.state["canUndo"] = json!(self.history.can_undo());
        self.state["canRedo"] = json!(self.history.can_redo());
    }

    fn record(&mut self, entry: Entry) {
        self.history.record(entry);
        self.sync_history();
    }

    fn change_sketches(&mut self, start: usize, count: usize, next: Vec<Sketch>) {
        let added = next.len();
        let previous = self.sketches.splice(start..start + count, next).collect();
        let entry = self.history_entry(Change::Sketches {
            start,
            count: added,
            previous,
        });
        let group = if count > 0 {
            self.groups.sketches[start]
        } else {
            self.active_group
        };
        Arc::make_mut(&mut self.groups)
            .sketches
            .splice(start..start + count, std::iter::repeat_n(group, added));
        self.record(entry);
    }

    fn restore_history(&mut self, redo: bool) -> Result<(), String> {
        let entry = self.history.take(redo).ok_or("Нет сохранённой правки")?;
        let (from_body, from_sketch) = (self.selected, self.selected_sketch);
        let from_nurbs = self.selected_nurbs;
        let inverse_groups = self.groups.clone();
        let inverse_active_edge = self.state["selectedEdge"].as_u64();
        let inverse_edges = self.selected_edge_indices();
        let inverse_face = self.selected_face_triangle();
        let inverse = match entry.change {
            Change::Groups => Change::Groups,
            Change::Sketches {
                start,
                count,
                previous,
            } => {
                let restored = previous.len();
                let replaced = self
                    .sketches
                    .splice(start..start + count, previous)
                    .collect();
                Change::Sketches {
                    start,
                    count: restored,
                    previous: replaced,
                }
            }
            Change::Source(revision) => {
                let current = self.source_revision();
                if self.built_source != revision.built {
                    let old = std::mem::replace(&mut self.source, revision.built.to_string());
                    if let Err(error) = self.build() {
                        self.source = old;
                        self.history.rollback(
                            redo,
                            Entry {
                                active_edge: entry.active_edge,
                                selected_edges: entry.selected_edges,
                                face_triangle: entry.face_triangle,
                                moved_sketches: entry.moved_sketches,
                                groups: entry.groups,
                                change: Change::Source(revision),
                                nurbs: entry.nurbs,
                                sketch: entry.sketch,
                                body: entry.body,
                            },
                        );
                        return Err(error);
                    }
                }
                self.dirty = revision.draft.is_some();
                self.source = revision.draft.unwrap_or_else(|| revision.built.to_string());
                self.name = revision.file;
                self.state["statusSummary"] = json!(revision.status);
                Change::Source(current)
            }
        };
        let moved_sketches = entry
            .moved_sketches
            .into_iter()
            .map(|(i, s)| (i, std::mem::replace(&mut self.sketches[i], s)))
            .collect();
        let active = self.groups.name(self.active_group).to_owned();
        self.groups = entry.groups;
        self.active_group = self.groups.id(&active).unwrap_or(0);
        self.history.finish(
            redo,
            Entry {
                active_edge: inverse_active_edge,
                selected_edges: inverse_edges,
                face_triangle: inverse_face,
                moved_sketches,
                groups: inverse_groups,
                change: inverse,
                nurbs: from_nurbs,
                sketch: from_sketch,
                body: from_body,
            },
        );
        self.sync_history();
        self.draft.clear();
        self.dialog.clear();
        self.extrude_profiles.clear();
        self.state["extrudeProfiles"] = json!([]);
        self.state["sketchTool"] = json!("select");
        self.clear_sketch_selection();
        self.select(entry.body.filter(|&i| i < self.scene_meshes.len()));
        if let Some(i) = entry.sketch.filter(|&i| i < self.sketches.len()) {
            self.select_sketch(i)?;
        }
        if let Some(i) = entry.nurbs {
            self.select_nurbs(i)?;
        }
        if self.state["pickMode"] == "edge" && !entry.selected_edges.is_empty() {
            self.select_edges(entry.selected_edges)?;
            self.state["selectedEdge"] = json!(entry.active_edge);
        }
        if self.state["pickMode"] == "face" {
            if let (Some(triangle), Some(index)) =
                (entry.face_triangle, self.selected_nurbs.or(self.selected))
            {
                if let Some(face) =
                    self.picked_face(self.selected_nurbs.is_some(), index, triangle)?
                {
                    self.state["pickedTriangle"] = json!(triangle);
                    self.state["selectedFace"] = face;
                }
            }
        }
        self.state["sketchCount"] = json!(self.sketches.len());
        Ok(())
    }

    fn insert_sketch(&mut self, sketch: Sketch) -> Result<(), String> {
        sketch.validate()?;
        self.draft.clear();
        self.change_sketches(self.sketches.len(), 0, vec![sketch]);
        self.select_sketch(self.sketches.len() - 1)?;
        self.state["sketchTool"] = json!("select");
        Ok(())
    }

    #[cfg(feature = "native")]
    pub fn slot_outline(&self, a: [f64; 2], b: [f64; 2]) -> Result<Vec<[f64; 2]>, String> {
        planar_geometry::sketch_shapes::slot(
            a,
            b,
            self.state["slotWidth"]
                .as_f64()
                .ok_or("Missing slot width")?,
        )
        .map_err(|e| e.message)
    }

    pub fn closed_profile(&self) -> Option<&[[f64; 2]]> {
        let sketch = self.sketches.get(self.selected_sketch?)?;
        sketch.closed.then_some(sketch.points.as_slice())
    }

    fn profile_elevation(&self) -> f64 {
        let profile = if self.dialog == "extrude" {
            self.extrude_profiles.first().copied()
        } else {
            self.selected_sketch
        };
        profile.map_or(0., |i| self.sketches[i].elevation)
    }

    fn profile_polygon(&self) -> Result<String, String> {
        let rings = self
            .extrude_profiles
            .iter()
            .map(|&i| {
                self.sketches
                    .get(i)
                    .filter(|s| s.closed && (s.elevation - self.profile_elevation()).abs() < 1e-8)
                    .map(|s| s.points.clone())
                    .ok_or("Выберите замкнутый эскиз")
            })
            .collect::<Result<Vec<_>, _>>()?;
        if rings.is_empty() {
            return Err("Выберите замкнутый эскиз".into());
        }
        if rings.len() == 1 {
            return Ok(format!("polygon({})", json!(rings[0])));
        }
        planar_geometry::rings::validate_contours(&rings).map_err(|e| e.message)?;
        let mut points = Vec::new();
        let mut paths = Vec::new();
        for ring in rings {
            let start = points.len();
            points.extend(ring);
            paths.push((start..points.len()).collect::<Vec<_>>());
        }
        Ok(format!(
            "polygon(points={}, paths={})",
            json!(points),
            json!(paths)
        ))
    }

    pub fn profile_command(&self) -> bool {
        matches!(self.dialog.as_str(), "extrude" | "revolve")
    }

    pub fn extrusion_blocked_reason(&self) -> &str {
        if self.extrude_profiles.is_empty() {
            return "Выберите замкнутый эскиз";
        }
        if self.dialog == "extrude"
            && self
                .extrude_profiles
                .iter()
                .any(|&i| (self.sketches[i].elevation - self.profile_elevation()).abs() >= 1e-8)
        {
            return "Выберите эскизы в одной плоскости";
        }
        if self.state["extrudeMode"] != "new" {
            if self.dirty {
                return "Для операции нужна актуальная сборка";
            }
            if self.state["extrudeTargets"]
                .as_array()
                .is_none_or(Vec::is_empty)
            {
                return "Выберите тело";
            }
        }
        ""
    }

    fn combine_extrusion(&self, mode: &str, tool: &str) -> Result<String, String> {
        if self.dirty {
            return Err("Для операции нужна актуальная сборка".into());
        }
        let targets: Vec<usize> = serde_json::from_value(self.state["extrudeTargets"].clone())
            .map_err(|e| e.to_string())?;
        if targets.is_empty() {
            return Err("Выберите тело".into());
        }
        let source: Vec<u16> = self.source.encode_utf16().collect();
        let mut output = String::new();
        let mut start = 0;
        for i in targets {
            let span = self
                .body_sources
                .get(i)
                .ok_or("Выбранное тело недоступно")?;
            let decode = |range: std::ops::Range<usize>| {
                String::from_utf16(source.get(range).ok_or("Invalid body span")?)
                    .map_err(|e| e.to_string())
            };
            output.push_str(&decode(start..span.start)?);
            let body = decode(span.clone())?;
            output.push_str(&format!("{mode}() {{\nunion() {{\n{body}\n}}\n{tool}\n}}"));
            start = span.end;
        }
        output.push_str(&String::from_utf16(&source[start..]).map_err(|e| e.to_string())?);
        Ok(output)
    }

    fn replace_and_build(&mut self, next: String) -> Result<(), String> {
        self.replace_and_build_count(next, None)
    }
    fn replace_and_build_count(
        &mut self,
        next: String,
        expected: Option<usize>,
    ) -> Result<(), String> {
        let entry = self.history_entry(Change::Source(self.source_revision()));
        let old = std::mem::replace(&mut self.source, next);
        if let Err(error) = self.build_count(expected) {
            self.source = old;
            return Err(error);
        }
        if self.source != old {
            self.record(entry);
        }
        Ok(())
    }

    fn build(&mut self) -> Result<(), String> {
        self.build_count(None)
    }
    fn build_count(&mut self, expected: Option<usize>) -> Result<(), String> {
        let gear_cache: std::cell::RefCell<
            std::collections::HashMap<
                ([u64; 9], usize, usize, bool, bool),
                geometry_ops::Triangles,
            >,
        > = std::cell::RefCell::new(std::collections::HashMap::new());
        let gear_cb =
            |call: &openscad_core::eval::GearCall| -> Result<geometry_ops::Triangles, String> {
                let key = (
                    [
                        call.module.to_bits(),
                        call.height.to_bits(),
                        call.pressure_angle.to_bits(),
                        call.helix_angle.to_bits(),
                        call.bore.to_bits(),
                        call.rim_width.to_bits(),
                        call.clearance.to_bits(),
                        call.backlash.to_bits(),
                        0,
                    ],
                    call.teeth,
                    call.detail,
                    call.herringbone,
                    call.internal,
                );
                if let Some(hit) = gear_cache.borrow().get(&key) {
                    return Ok(hit.clone());
                }
                let brep = crate::sweep_body::geometry(json!({
                    "op": "brep_nurbs_gear",
                    "module": call.module,
                    "teeth": call.teeth,
                    "pressureAngle": call.pressure_angle,
                    "height": call.height,
                    "helixAngle": call.helix_angle,
                    "herringbone": call.herringbone,
                    "bore": call.bore,
                    "internal": call.internal,
                    "rimWidth": call.rim_width,
                    "clearance": call.clearance,
                    "backlash": call.backlash,
                }))?;
                let mesh = crate::nurbs::body_mesh(&brep, call.detail)?;
                let tris = geometry_ops::Triangles {
                    positions: mesh.positions,
                    indices: mesh.indices,
                };
                gear_cache.borrow_mut().insert(key, tris.clone());
                Ok(tris)
            };
        let voronoi_cb = |call: &openscad_core::eval::VoronoiCall| -> Result<Vec<Vec<[f64; 2]>>, String> {
            use polygon_core::lattice_tools::{
                CoupleWallsSpec, GradientMode, RimNotchSpec, ViewerVoronoiOptions,
                generate_viewer_voronoi,
            };
            let gradient_mode = match call.gradient_mode.as_str() {
                "vertical" => GradientMode::Vertical,
                "radial" => GradientMode::Radial,
                _ => GradientMode::None,
            };
            let notches = call
                .notches
                .iter()
                .map(|v| RimNotchSpec {
                    u_center: v[0],
                    top_y: v[1],
                    nw: v[2],
                    nd: v[3],
                    pad: v[4],
                })
                .collect();
            let couple_walls = call.couple_walls.as_ref().map(|v| CoupleWallsSpec {
                perimeter: v[0],
                s_shift: v[1],
                span_x: v[2],
                side_span: v[3],
                corner_arc: v[4],
                inner_r: v[5],
                cx: v[6],
                cy_back: v[7],
                cy_front: v[8],
                wall_overhang: v[9],
                wall_cell: v[10],
                wall_rib: v[11],
                wall_jitter: v[12],
                wall_seed: v[13],
                wall_height: v.get(14).copied(),
                wall_radius: v.get(15).copied(),
            });
            generate_viewer_voronoi(&ViewerVoronoiOptions {
                min: call.min,
                max: call.max,
                pattern: call.pattern.clone(),
                cell: call.cell,
                rib: call.rib,
                seed: call.seed,
                jitter: call.jitter,
                overhang: call.overhang,
                gradient: call.gradient,
                gradient_mode,
                radius: call.radius,
                slope: call.slope,
                frame: call.frame,
                max_sites: call.max_sites,
                seam_offset: call.seam_offset,
                seam_dir: call.seam_dir,
                perimeter: call.perimeter,
                open_left: call.open_left,
                open_right: call.open_right,
                open_bottom: call.open_bottom,
                keep_out: call.keep_out.clone(),
                clip_out: call.clip_out.clone(),
                notches,
                couple_walls,
            })
            .map_err(|e| e.message)
        };
        let rush_scad = if is_rush_source(&self.source) {
            Some(compile_rush_to_scad(&self.source)?)
        } else {
            None
        };
        let eval_src = rush_scad.as_deref().unwrap_or(&self.source);
        let report = evaluate_source(
            eval_src,
            LanguageProfile::Stable2021,
            EvaluatorOptions {
                record_geometry: true,
                allow_viewer_extensions: true,
                external_gear: Some(&gear_cb),
                external_voronoi: Some(&voronoi_cb),
                ..Default::default()
            },
        )
        .map_err(|e| format!("{}:{} {}", e.line, e.column, e.message))?;
        let program = report
            .geometry
            .ok_or("Отсутствует геометрическая программа")?;
        let meshes = match polygon_core::solid::program::execute(&program, 1_000_000) {
            Ok(m) => m,
            Err(_) if report.scene_part_roots.len() > 1 => {
                let mut separate = program.clone();
                separate.roots.clone_from(&report.scene_part_roots);
                polygon_core::solid::program::execute(&separate, 1_000_000)
                    .map_err(|e| e.message)?
            }
            Err(err) => return Err(err.message),
        };
        let (scene_meshes, raw_spans) = crate::scene_bodies::evaluate(
            &program,
            &report.scene_part_roots,
            &report.scene_call_counts,
            &report.scene_part_spans,
            &meshes,
        )?;
        let spans = if rush_scad.is_some() {
            vec![0..0; scene_meshes.len()]
        } else {
            raw_spans.clone()
        };
        if expected.is_some_and(|count| count != scene_meshes.len()) {
            return Err("Сборка изменила число тел вне редактируемого вызова".into());
        }
        let (part_meshes, part_colors, part_body_index) = if report.scene_part_roots.is_empty() {
            (
                scene_meshes.clone(),
                (0..scene_meshes.len())
                    .map(|i| AUTO_PALETTE[i % AUTO_PALETTE.len()])
                    .collect(),
                (0..scene_meshes.len()).collect(),
            )
        } else if report.scene_part_roots.len() == scene_meshes.len()
            && report.scene_call_counts.iter().all(|&n| n == 1)
        {
            let colors = (0..scene_meshes.len())
                .map(|i| {
                    report
                        .scene_part_colors
                        .get(i)
                        .copied()
                        .flatten()
                        .unwrap_or(AUTO_PALETTE[i % AUTO_PALETTE.len()])
                })
                .collect();
            (
                scene_meshes.clone(),
                colors,
                (0..scene_meshes.len()).collect(),
            )
        } else {
            let mut root_to_call = Vec::with_capacity(report.scene_part_roots.len());
            for (call_idx, &count) in report.scene_call_counts.iter().enumerate() {
                root_to_call.extend(std::iter::repeat_n(call_idx, count));
            }
            let mut call_to_body = vec![0usize; report.scene_part_spans.len().max(1)];
            for (body_idx, body_span) in raw_spans.iter().enumerate() {
                if let Some(call_idx) = report.scene_part_spans.iter().position(|s| s == body_span)
                {
                    call_to_body[call_idx] = body_idx;
                }
            }
            let mut parts_prog = program.clone();
            parts_prog.roots.clone_from(&report.scene_part_roots);
            match polygon_core::solid::program::execute_report(&parts_prog, 1_000_000) {
                Ok(pr) if !pr.meshes.is_empty() => {
                    let mut colors = Vec::with_capacity(pr.meshes.len());
                    let mut owners = Vec::with_capacity(pr.meshes.len());
                    for &out_idx in &pr.output_indices {
                        let c = report
                            .scene_part_colors
                            .get(out_idx)
                            .copied()
                            .flatten()
                            .unwrap_or(AUTO_PALETTE[out_idx % AUTO_PALETTE.len()]);
                        colors.push(c);
                        let call_idx = root_to_call.get(out_idx).copied().unwrap_or(0);
                        let body_idx = call_to_body
                            .get(call_idx)
                            .copied()
                            .unwrap_or(0)
                            .min(scene_meshes.len().saturating_sub(1));
                        owners.push(body_idx);
                    }
                    (pr.meshes, colors, owners)
                }
                _ => (
                    scene_meshes.clone(),
                    (0..scene_meshes.len())
                        .map(|i| AUTO_PALETTE[i % AUTO_PALETTE.len()])
                        .collect(),
                    (0..scene_meshes.len()).collect(),
                ),
            }
        };
        self.state["meshesValue"] = json!(part_meshes.len().max(meshes.len()));
        self.state["trianglesValue"] =
            json!(meshes.iter().map(|m| m.indices.len() / 3).sum::<usize>());
        self.state["volumeValue"] = json!(format!(
            "{:.2} мм³",
            meshes.iter().map(Mesh::volume).sum::<f64>()
        ));
        self.state["areaValue"] = json!(format!(
            "{:.2} мм²",
            meshes.iter().map(Mesh::surface_area).sum::<f64>()
        ));
        self.state["hasMeshes"] = json!(!meshes.is_empty());
        self.state["statusSummary"] = json!(if report.warnings.is_empty() {
            "Собрано".into()
        } else {
            report.warnings.join(" · ")
        });
        crate::scene_groups::rebuild(
            &mut self.groups,
            self.active_group,
            &self.built_source,
            &self.source,
            &self.body_sources,
            &spans,
        );
        self.built_source = Arc::from(self.source.as_str());
        self.build_program = Some(program);
        self.body_sources = spans;
        self.scene_meshes = scene_meshes;
        self.part_meshes = part_meshes;
        self.part_colors = part_colors;
        self.part_body_index = part_body_index;
        self.scene_part_roots = report.scene_part_roots;
        self.meshes = meshes;
        self.dirty = false;
        self.select(None);
        Ok(())
    }

    pub fn load_imported_mesh(&mut self, name: String, mesh: Mesh) -> Result<(), String> {
        mesh.validate().map_err(|e| e.message)?;
        let tris = geometry_ops::Triangles {
            positions: mesh.positions.clone(),
            indices: mesh.indices.clone(),
        };
        let program = geometry_ops::solid_program::Program {
            nodes: vec![geometry_ops::solid_program::Node::Mesh {
                mesh: tris,
                empty_on_failure: false,
            }],
            roots: vec![0],
        };
        self.name = name;
        self.source.clear();
        self.built_source = Arc::from("");
        self.body_sources.clear();
        self.scene_part_roots = vec![0];
        self.build_program = Some(program);
        self.state["meshesValue"] = json!(1);
        self.state["trianglesValue"] = json!(mesh.indices.len() / 3);
        self.state["volumeValue"] = json!(format!("{:.2} мм³", mesh.volume()));
        self.state["areaValue"] = json!(format!("{:.2} мм²", mesh.surface_area()));
        self.state["hasMeshes"] = json!(true);
        self.state["statusSummary"] = json!("Импортировано");
        let groups = Arc::make_mut(&mut self.groups);
        groups.bodies = vec![0];
        groups.materials = vec![None];
        self.part_meshes = vec![mesh.clone()];
        self.part_colors = vec![AUTO_PALETTE[0]];
        self.part_body_index = vec![0];
        self.scene_meshes = vec![mesh.clone()];
        self.meshes = vec![mesh];
        self.dirty = false;
        self.select(None);
        let _ = self.dispatch("fitView", &[]);
        Ok(())
    }

    pub fn can_edit_selection(&self) -> bool {
        (self.dialog.is_empty() || self.dialog == "openCommandPalette")
            && self.draft.is_empty()
            && (self.selected_sketch.is_some()
                || (!self.dirty
                    && !is_rush_source(&self.source)
                    && self
                        .selected
                        .is_some_and(|i| i < self.body_sources.len() && !self.body_sources[i].is_empty())))
    }

    fn edit_selection(&mut self, duplicate: bool) -> Result<(), String> {
        if !self.can_edit_selection() {
            return Err("Завершите текущую команду и выберите тело или эскиз".into());
        }
        if let Some(i) = self.selected_sketch {
            if duplicate {
                let copy = self.sketches[i].transform(&json!({
                    "delta": [10, 10], "angle": 0, "scale": 1
                }))?;
                let group = self.groups.sketches[i];
                self.insert_sketch(copy)?;
                *Arc::make_mut(&mut self.groups).sketches.last_mut().unwrap() = group;
                return Ok(());
            }
            self.change_sketches(i, 1, vec![]);
            self.clear_sketch_selection();
            self.extrude_profiles.clear();
            self.state["extrudeProfiles"] = json!([]);
            self.state["sketchCount"] = json!(self.sketches.len());
            return Ok(());
        }

        let i = self.selected.ok_or("Выберите тело")?;
        let span = self.body_sources[i].clone();
        let source: Vec<u16> = self.source.encode_utf16().collect();
        let mut edited = source;
        if duplicate {
            let call = String::from_utf16(&edited[span.clone()]).map_err(|e| e.to_string())?;
            let copy = format!("\ntranslate([10,10,0]) {{\n{call}\n}}\n");
            edited.splice(span.end..span.end, copy.encode_utf16());
        } else {
            edited.drain(span);
        }
        let mut materials = self.groups.materials.clone();
        let mut groups = self.groups.bodies.clone();
        self.replace_and_build(String::from_utf16(&edited).map_err(|e| e.to_string())?)?;
        if duplicate {
            materials.insert(i + 1, materials[i].clone());
            groups.insert(i + 1, groups[i]);
        } else {
            materials.remove(i);
            groups.remove(i);
        }
        if groups.len() == self.scene_meshes.len() {
            let scene = Arc::make_mut(&mut self.groups);
            scene.materials = materials;
            scene.bodies = groups;
        }
        if duplicate && i + 1 < self.scene_meshes.len() {
            self.select(Some(i + 1));
        }
        Ok(())
    }

    fn clear_sketch_selection(&mut self) {
        self.selected_sketch = None;
        self.state["sketch"] = Value::Null;
        self.state["selectedSketch"] = Value::Null;
    }

    pub fn can_loft(&self) -> bool {
        self.groups.nurbs.len() < 128 && self.has_curve_pair()
    }

    pub fn has_curve_pair(&self) -> bool {
        self.groups
            .nurbs
            .iter()
            .filter(|(_, object)| object.definition.get("curve").is_some())
            .take(2)
            .count()
            == 2
    }

    fn select_nurbs(&mut self, i: usize) -> Result<(), String> {
        let name = self
            .groups
            .nurbs
            .get(i)
            .ok_or("Unknown NURBS object")?
            .1
            .name()
            .to_owned();
        self.clear_sketch_selection();
        self.select(None);
        self.selected_nurbs = Some(i);
        self.state["selectedNurbs"] = json!(i);
        self.state["selectedSummary"] = json!(name);
        Ok(())
    }

    fn select(&mut self, index: Option<usize>) {
        if matches!(
            self.dialog.as_str(),
            "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
        ) {
            self.dialog.clear();
        }
        self.edge_cache.take();
        self.state["selectedEdge"] = Value::Null;
        self.state["selectedEdges"] = json!([]);
        self.state["additionalEdge"] = Value::Null;
        self.face_preview = None;
        self.split_preview = None;
        self.state["pickedTriangle"] = Value::Null;
        self.state["selectedFace"] = Value::Null;
        self.selected_nurbs = None;
        self.state["selectedNurbs"] = Value::Null;
        if index.is_some() {
            self.clear_sketch_selection();
        }
        self.state["transformError"] = Value::Null;
        self.state["materialError"] = Value::Null;
        self.selected = index;
        for key in ["hasSelectedMesh", "canRunCompute", "showHud"] {
            self.state[key] = json!(index.is_some() && !self.dirty);
        }
        self.state["hasResult"] = json!(false);
        self.state["isolated"] = json!(false);
        self.state["selectedSummary"] = json!(index
            .map(|i| format!("Объект {}", i + 1))
            .unwrap_or_default());
    }

    pub fn edit(&mut self) {
        if self.profile_command() {
            self.dialog.clear();
        }

        self.dirty = true;
        self.select(None);
        self.state["statusSummary"] = json!("Требуется сборка");
    }

    pub fn move_camera(&mut self, camera: [f64; 3]) {
        self.previous = Some((self.camera, self.view_center));
        self.camera = camera;
        self.state["canPreviousView"] = json!(true);
    }

    fn picked_face(
        &self,
        nurbs: bool,
        index: usize,
        triangle: usize,
    ) -> Result<Option<Value>, String> {
        let mesh = if nurbs {
            match &self.groups.nurbs[index].1.display {
                crate::nurbs::Display::Surface(m) | crate::nurbs::Display::Body(m) => m,
                _ => return Err("Picked object has no surface".into()),
            }
        } else {
            &self.scene_meshes[index]
        };
        let topology = mesh_topology::planar::topology(mesh.view()).map_err(|e| e.message)?;
        Ok(topology
            .faces
            .into_iter()
            .enumerate()
            .find(|(_, face)| face.triangles.contains(&triangle))
            .map(|(index, f)| {
                json!({"index":index, "triangles":f.triangles,
                        "vertices":f.vertices, "center":f.center, "normal":f.normal})
            }))
    }

    fn selected_face_triangle(&self) -> Option<usize> {
        self.state["selectedFace"]["index"].as_u64()?;
        usize::try_from(self.state["pickedTriangle"].as_u64()?).ok()
    }

    pub fn selected_edges(&self) -> Result<&[crate::body_edges::Edge], String> {
        self.edge_cache
            .get_or_init(|| {
                if let Some(i) = self.selected {
                    crate::body_edges::edges(&format!("body-{i}"), &self.scene_meshes[i], None)
                } else if let Some(i) = self.selected_nurbs {
                    let item = &self.groups.nurbs[i].1;
                    if let crate::nurbs::Display::Body(mesh) = &item.display {
                        return crate::body_edges::edges(
                            item.definition["id"].as_str().unwrap_or_default(),
                            mesh,
                            item.definition.get("brep"),
                        );
                    }
                    Ok(Vec::new())
                } else {
                    Ok(Vec::new())
                }
            })
            .as_deref()
            .map_err(Clone::clone)
    }

    #[cfg(feature = "native")]
    pub fn pick_edge_at(
        &mut self,
        point: [f64; 2],
        radius: f64,
        extend: bool,
    ) -> Result<bool, String> {
        let Some(index) =
            crate::body_edges::nearest(self.selected_edges()?, self.camera, point, radius)
        else {
            return Ok(false);
        };
        if matches!(self.dialog.as_str(), "chamfer" | "edge-fillet") {
            self.dialog.clear();
            self.face_preview = None;
            self.split_preview = None;
        }
        let mut ids = self.selected_edge_indices();
        crate::edge_selection::update(&mut ids, Some(index), extend, extend);
        self.select_edges(ids)?;
        Ok(true)
    }

    fn select_edges(&mut self, ids: Vec<usize>) -> Result<(), String> {
        let count = self.selected_edges()?.len();
        if ids.iter().any(|&i| i >= count) {
            return Err("Неизвестное ребро".into());
        }
        let mut seen = std::collections::HashSet::new();
        let ids = ids
            .into_iter()
            .filter(|i| seen.insert(*i))
            .collect::<Vec<_>>();
        self.state["selectedEdge"] = json!(ids.last());
        self.state["selectedEdges"] = json!(ids);
        if matches!(self.dialog.as_str(), "chamfer" | "edge-fillet") {
            self.refresh_face_preview();
        }
        Ok(())
    }

    pub fn pick_body_at(&mut self, point: [f64; 2]) -> Result<(), String> {
        self.pick_body_with_modifiers(point, false)
    }
    pub fn pick_body_with_modifiers(
        &mut self,
        point: [f64; 2],
        extend: bool,
    ) -> Result<(), String> {
        let [yaw, pitch, _] = self.camera;
        let hit = |mesh: &Mesh| {
            let vertices = mesh.positions.as_chunks::<3>().0;
            crate::body_pick::nearest(
                mesh.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|face| face.map(|i| vertices[i])),
                yaw,
                pitch,
                point,
            )
        };
        let isolated = self.state["isolated"] == true;
        let bodies = self
            .scene_meshes
            .iter()
            .enumerate()
            .filter(|(i, _)| !isolated || self.selected == Some(*i))
            .filter_map(|(i, m)| hit(m).map(|(tri, d)| (d, false, i, tri)));
        let nurbs = self
            .groups
            .nurbs
            .iter()
            .enumerate()
            .filter(|_| !isolated)
            .filter_map(|(i, (_, o))| {
                let mesh = match &o.display {
                    crate::nurbs::Display::Surface(m) | crate::nurbs::Display::Body(m) => m,
                    _ => return None,
                };
                hit(mesh).map(|(tri, d)| (d, true, i, tri))
            });
        if let Some((_, nurbs, index, triangle)) =
            bodies.chain(nurbs).min_by(|a, b| a.0.total_cmp(&b.0))
        {
            if self.dialog == "subtract" {
                let id = if nurbs {
                    self.scene_meshes.len() + index
                } else {
                    index
                };
                if self.subtract_group_id(id).is_some() {
                    self.pick_subtract(id, extend)?;
                }
                return Ok(());
            }
            if self.dialog == "shell" {
                if !nurbs && self.selected == Some(index) {
                    if let Some(face) = self.picked_face(false, index, triangle)? {
                        let mut openings = self.state["shellOpenings"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        let id = &face["index"];
                        if let Some(at) = openings.iter().position(|v| v == id) {
                            openings.remove(at);
                        } else {
                            openings.push(id.clone());
                        }
                        self.set_shell_openings(
                            serde_json::from_value(json!(openings)).map_err(|e| e.to_string())?,
                        )?;
                    }
                }
                return Ok(());
            }
            let face = if self.state["pickMode"] == "face" {
                self.picked_face(nurbs, index, triangle)?
            } else {
                None
            };
            if nurbs {
                self.select_nurbs(index)?;
            } else if self.selected != Some(index) {
                self.select(Some(index));
            }
            self.state["pickedTriangle"] = json!(triangle);
            self.state["selectedFace"] = face.unwrap_or(Value::Null);
        }
        Ok(())
    }

    pub fn has_view_selection(&self) -> bool {
        self.selected.is_some() || self.selected_nurbs.is_some() || self.selected_sketch().is_some()
    }
    fn fit_view(&mut self, angles: [f64; 2], selected_only: bool) {
        let (center, size) = crate::view_fit::scene(self, angles, selected_only);
        self.move_camera([angles[0], angles[1], 160. / size]);
        self.view_center = center;
    }

    pub fn zoom_sketch_step(&mut self, dir: &str) {
        let factor = if dir == "in" { 1.2 } else { 1. / 1.2 };
        self.sketch_zoom = (self.sketch_zoom * factor).clamp(0.02, 200.);
    }

    pub fn fit_sketch(&mut self) {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        let mut any = false;
        for p in self
            .sketches
            .iter()
            .flat_map(|s| s.points.iter().copied())
            .chain(self.draft.iter().copied())
        {
            if p[0].is_finite() && p[1].is_finite() {
                min = [min[0].min(p[0]), min[1].min(p[1])];
                max = [max[0].max(p[0]), max[1].max(p[1])];
                any = true;
            }
        }
        if !any {
            self.sketch_zoom = 1.;
            self.sketch_center = [0.; 2];
            return;
        }
        self.sketch_center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
        let span = (max[0] - min[0]).max(max[1] - min[1]).max(10.) * 1.25;
        self.sketch_zoom = (160. / span).clamp(0.02, 200.);
    }

    pub fn dispatch(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        let arg = args.first().and_then(Value::as_str).unwrap_or("");
        let toggle = |state: &mut Value, key: &str| {
            state[key] = json!(!state[key].as_bool().unwrap_or(false))
        };
        match name {
            "inspect" => {}
            "setBodyMaterial" | "resetBodyMaterial" => {
                let index = self
                    .selected
                    .filter(|_| !self.dirty)
                    .ok_or("Выберите тело")?;
                let material = if name == "resetBodyMaterial" {
                    None
                } else {
                    let input = args.first().ok_or("Введите свойства материала")?;
                    if ["metallic", "roughness", "opacity"]
                        .iter()
                        .any(|key| input.get(key).is_some_and(Value::is_null))
                    {
                        return Err("Недопустимый материал тела".into());
                    }
                    let material: crate::material::Material =
                        serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
                    material.validate()?;
                    Some(material)
                };
                if self.groups.materials[index] != material {
                    self.record(self.history_entry(Change::Groups));
                    Arc::make_mut(&mut self.groups).materials[index] = material;
                }
                self.state["materialError"] = Value::Null;
            }
            "addEmptyGroup" => {
                if self.groups.names.len() >= 64 {
                    return Err("Достигнут предел в 64 группы".into());
                }
                let name = (1..)
                    .map(|i| format!("Группа {i}"))
                    .find(|s| self.groups.id(s).is_none())
                    .unwrap();
                crate::group_edit::create_valid(
                    name.encode_utf16().count(),
                    self.groups.id(&name).is_some(),
                )?;
                self.record(self.history_entry(Change::Groups));
                let groups = Arc::make_mut(&mut self.groups);
                groups.names.push(name);
                groups.parents.push(0);
                groups.frames.push(math_core::affine::IDENTITY);
                self.active_group = self.groups.names.len() as u32;
                self.dialog.clear();
            }
            "transformActiveGroup" => {
                self.transform_group(args.first().ok_or("Введите параметры преобразования")?)?
            }
            "chooseGroupParent" if self.active_group != 0 => self.dialog = name.into(),
            "setGroupParent" => {
                let parent = self
                    .groups
                    .id(arg)
                    .ok_or("Родительская группа не найдена")?;
                if self.active_group == 0 {
                    return Err("Выберите группу".into());
                }
                let mut parents = self.groups.parents.clone();
                if !crate::group_edit::change_parent(&mut parents, self.active_group, parent) {
                    return Err("Группу нельзя перенести внутрь себя или дочерней группы".into());
                }
                if parents != self.groups.parents {
                    let local = self
                        .groups
                        .local_frame(parent, self.groups.world_frame(self.active_group))?;
                    self.record(self.history_entry(Change::Groups));
                    let groups = Arc::make_mut(&mut self.groups);
                    groups.frames[self.active_group as usize - 1] = local;
                    groups.parents = parents;
                }
                self.dialog.clear();
            }
            "chooseGroup" => self.dialog = "chooseGroup".into(),
            "selectGroup" => {
                self.active_group = self.groups.id(arg).ok_or("Группа не найдена")?;
                self.dialog.clear();
            }
            "moveSelectionToGroup" if self.selected_nurbs.is_some() => {
                let i = self.selected_nurbs.unwrap();
                if self.groups.nurbs[i].0 != self.active_group {
                    self.record(self.history_entry(Change::Groups));
                    Arc::make_mut(&mut self.groups).nurbs[i].0 = self.active_group;
                }
            }
            "moveSelectionToGroup" => {
                let (body, i) = if let Some(i) = self.selected_sketch {
                    (false, i)
                } else {
                    (
                        true,
                        self.selected
                            .filter(|_| !self.dirty)
                            .ok_or("Выберите тело или эскиз")?,
                    )
                };
                let previous = if body {
                    self.groups.bodies[i]
                } else {
                    self.groups.sketches[i]
                };
                if previous != self.active_group {
                    self.record(self.history_entry(Change::Groups));
                    let groups = Arc::make_mut(&mut self.groups);
                    let membership = if body {
                        &mut groups.bodies[i]
                    } else {
                        &mut groups.sketches[i]
                    };
                    crate::group_edit::move_members(
                        std::slice::from_mut(membership),
                        &[1],
                        self.active_group,
                    );
                }
            }
            "beginCurveMatch" | "beginSurfaceMatch" | "beginSurfacePreparation" => {
                let surface = name != "beginCurveMatch";
                let kind = if surface { "surface" } else { "curve" };
                let objects: Vec<_> = self
                    .groups
                    .nurbs
                    .iter()
                    .filter(|(_, o)| o.definition.get(kind).is_some())
                    .filter_map(|(_, o)| o.definition["id"].as_str())
                    .collect();
                if objects.len() < 2 {
                    return Err(if surface {
                        "Выберите две NURBS-поверхности"
                    } else {
                        "Выберите две NURBS-кривые"
                    }
                    .into());
                }
                let edited = self
                    .selected_nurbs
                    .and_then(|i| {
                        self.groups.nurbs[i]
                            .1
                            .definition
                            .get(kind)
                            .and(self.groups.nurbs[i].1.definition["id"].as_str())
                    })
                    .unwrap_or(objects[1]);
                let reference = objects
                    .iter()
                    .find(|id| **id != edited)
                    .ok_or("Выберите опорный объект")?;
                self.curve_match.options.prepare = name == "beginSurfacePreparation";
                self.curve_match.surface = surface;
                self.curve_match.ids = [reference.to_string(), edited.to_string()];
                self.curve_match.refresh(&self.groups);
                self.dialog = if self.curve_match.options.prepare {
                    "surfacePreparation"
                } else if surface {
                    "surfaceMatch"
                } else {
                    "curveMatch"
                }
                .into();
            }
            "setMatchCurve" | "toggleMatchEnd" | "setMatchAngle" if self.dialog == "curveMatch" => {
                self.curve_match.update(name, arg, &self.groups)?;
            }
            "setMatchSurface" | "setSurfaceBoundary" | "setMatchOrder" | "toggleMatchReverse"
            | "setMatchScale" | "setMatchTolerance"
                if matches!(self.dialog.as_str(), "surfaceMatch" | "surfacePreparation") =>
            {
                self.curve_match.update(name, arg, &self.groups)?;
            }
            "togglePreparePeriodic" if self.dialog == "surfacePreparation" => {
                self.curve_match.update(name, arg, &self.groups)?;
            }
            "applyCurveMatch" | "applySurfaceMatch" | "applySurfacePreparation"
                if (self.dialog == "surfacePreparation" && name == "applySurfacePreparation")
                    || (self.dialog == "surfaceMatch" && name == "applySurfaceMatch")
                    || (self.dialog == "curveMatch" && name == "applyCurveMatch") =>
            {
                let replacements = self.curve_match.finish(&self.groups)?;
                let i = replacements.last().unwrap().0;
                self.record(self.history_entry(Change::Groups));
                let groups = Arc::make_mut(&mut self.groups);
                for (index, object) in replacements {
                    groups.nurbs[index].1 = Arc::new(object);
                }
                if self.curve_match.options.prepare {
                    self.curve_match.options.reverse = false;
                }
                self.select_nurbs(i)?;
                self.dialog.clear();
            }
            "beginLoft" | "beginSweep" => {
                if !self.has_curve_pair() || (name == "beginLoft" && !self.can_loft()) {
                    return Err("Нужны как минимум две NURBS-кривые".into());
                }
                self.loft = Default::default();
                if name == "beginSweep" {
                    self.loft.sweep = Some(Default::default());
                }
                if let Some(i) = self.selected_nurbs {
                    let object = &self.groups.nurbs[i].1;
                    if let Some(id) = object.definition["id"]
                        .as_str()
                        .filter(|_| object.definition.get("curve").is_some())
                    {
                        self.loft.sections.push((id.to_owned(), false));
                    }
                }
                self.dialog = if name == "beginSweep" {
                    "sweep"
                } else {
                    "loft"
                }
                .into();
            }
            "toggleLoftSection" | "reverseSection" | "reverseSectionOrder"
                if matches!(self.dialog.as_str(), "loft" | "sweep") =>
            {
                self.loft.update(name, arg, &self.groups)?;
                self.loft.refresh(&self.groups);
            }
            "editSweepField" | "setSweepMode" | "setSweepResult" | "toggleSweepTarget"
                if self.dialog == "sweep" =>
            {
                let settings = self.loft.sweep.as_mut().ok_or("Нет активной протяжки")?;
                if name == "setSweepResult" {
                    settings.set_result(arg, &self.groups)?;
                } else if name == "toggleSweepTarget" {
                    settings.toggle_target(arg, &self.groups)?;
                } else if name == "setSweepMode" {
                    settings.framed = match arg {
                        "framed" => true,
                        "translation" => false,
                        _ => return Err("Неизвестная ориентация профиля".into()),
                    };
                } else {
                    settings.edit(args.first().ok_or("Ожидается параметр протяжки")?)?;
                }
                self.loft.refresh(&self.groups);
            }
            "applyLoft" | "applySweep"
                if (name == "applyLoft" && self.dialog == "loft")
                    || (name == "applySweep" && self.dialog == "sweep") =>
            {
                if self.groups.nurbs.len() >= 128
                    && !self.loft.sweep.as_ref().is_some_and(|s| s.combines())
                {
                    return Err("Solid NURBS object limit exceeded".into());
                }
                let object = self.loft.finish(&self.groups)?;
                self.record(self.history_entry(Change::Groups));
                let replacements = self
                    .loft
                    .sweep
                    .as_mut()
                    .map(|s| std::mem::take(&mut s.replacements))
                    .unwrap_or_default();
                let members = &mut Arc::make_mut(&mut self.groups).nurbs;
                let selected = if replacements.is_empty() {
                    members.push((self.active_group, Arc::new(object)));
                    Some(members.len() - 1)
                } else {
                    let selected_id = replacements
                        .iter()
                        .find(|(_, o)| o.is_some())
                        .map(|(id, _)| id.clone());
                    let mut changes: std::collections::HashMap<_, _> =
                        replacements.into_iter().collect();
                    members.retain_mut(|(_, o)| {
                        match changes.remove(o.definition["id"].as_str().unwrap_or_default()) {
                            Some(Some(next)) => {
                                *o = next;
                                true
                            }
                            Some(None) => false,
                            None => true,
                        }
                    });
                    selected_id
                        .and_then(|id| members.iter().position(|(_, o)| o.definition["id"] == id))
                };
                self.dialog.clear();
                self.loft = Default::default();
                if let Some(i) = selected {
                    self.select_nurbs(i)?;
                } else {
                    self.select(None);
                }
            }
            "insertNurbsCurve" => {
                if self.groups.nurbs.len() >= 128 {
                    return Err("Solid NURBS object limit exceeded".into());
                }
                let input = args.first().ok_or("Ожидается NURBS-кривая")?;
                let name = input["name"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .ok_or("Ожидается имя кривой")?;
                let id = input["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .ok_or("Ожидается ID кривой")?;
                if self
                    .groups
                    .nurbs
                    .iter()
                    .any(|(_, o)| o.definition["id"] == id)
                {
                    return Err("Повторный ID объекта".into());
                }
                let object = crate::nurbs::Object::from_definition(
                    "curve",
                    json!({"name":name,"id":id,"curve":input["curve"]}),
                )?;
                self.record(self.history_entry(Change::Groups));
                let i = self.groups.nurbs.len();
                Arc::make_mut(&mut self.groups)
                    .nurbs
                    .push((self.active_group, Arc::new(object)));
                self.select_nurbs(i)?;
            }
            "addNurbs" => {
                let index = self.groups.nurbs.len();
                if index >= 128 {
                    return Err("Solid NURBS object limit exceeded".into());
                }
                let object = crate::nurbs::Object::new(arg)?;
                self.record(self.history_entry(Change::Groups));
                Arc::make_mut(&mut self.groups)
                    .nurbs
                    .push((self.active_group, Arc::new(object)));
                self.select_nurbs(index)?;
                self.move_camera(crate::viewport::isometric_camera());
            }
            "editNurbsControlPoint" => {
                let i = self.selected_nurbs.ok_or("Выберите NURBS-объект")?;
                let next = self.groups.nurbs[i]
                    .1
                    .edit_point(args.first().ok_or("Expected control point edit")?)?;
                self.record(self.history_entry(Change::Groups));
                Arc::make_mut(&mut self.groups).nurbs[i].1 = Arc::new(next);
            }
            "selectNurbs" => {
                self.select_nurbs(
                    args.first()
                        .and_then(Value::as_u64)
                        .and_then(|i| usize::try_from(i).ok())
                        .ok_or("Expected NURBS index")?,
                )?;
            }
            "deleteSelected" if self.selected_nurbs.is_some() => {
                self.record(self.history_entry(Change::Groups));
                Arc::make_mut(&mut self.groups)
                    .nurbs
                    .remove(self.selected_nurbs.unwrap());
                self.select(None);
            }
            "duplicateSelected" | "deleteSelected" => {
                self.edit_selection(name == "duplicateSelected")?
            }
            "undo" | "redo" => self.restore_history(name == "redo")?,
            "renderWindow" => {
                return crate::viewport::window_snapshot(
                    self,
                    args.first().ok_or("Expected window dimensions")?,
                )
            }
            "renderWorkspace" => {
                return crate::viewport::snapshot(
                    self,
                    args.first().ok_or("Expected viewport dimensions")?,
                )
            }

            "inspectCommandPanel" | "clickCommandPanel" if self.dialog == "openCommandPalette" => {
                let mut view = crate::palette::ListView::from_model(self)?;
                if name == "inspectCommandPanel" {
                    return Ok(crate::command_panel::controls(&view.ui));
                }
                let point = serde_json::from_value(args.first().cloned().ok_or("Expected point")?)
                    .map_err(|e| e.to_string())?;
                let id = view.click(point)?;
                return self.dispatch("executeCommand", &[json!(id)]);
            }
            "inspectCommandPanel" | "clickCommandPanel" if self.profile_command() => {
                let reason = self.extrusion_blocked_reason();
                let mut ui = crate::command_panel::runtime(reason.is_empty(), reason)?;
                if name == "inspectCommandPanel" {
                    return Ok(crate::command_panel::controls(&ui));
                }
                let at: [f32; 2] =
                    serde_json::from_value(args.first().cloned().ok_or("Expected point")?)
                        .map_err(|e| e.to_string())?;
                let command = crate::command_panel::click(&mut ui, at[0], at[1])?;
                return self.dispatch(&command, &[]);
            }
            "moveSplitter" => {
                let input = args.first().ok_or("Expected divider input")?;
                let view = crate::viewport::Workspace::new(self, input)?;
                let x = input["x"].as_f64().ok_or("Expected pointer position")?;
                self.state["splitPercent"] = json!(view.split_at(x)?);
            }
            "stepSplitter" => {
                let direction = match arg {
                    "left" => -1,
                    "right" => 1,
                    "reset" => 0,
                    _ => return Err("Unknown divider step".into()),
                };
                let current = self.state["splitPercent"]
                    .as_f64()
                    .ok_or("Invalid split percentage")?;
                self.state["splitPercent"] =
                    json!(crate::workbench::split_step(current, direction));
            }
            "workbenchLayout" => {
                return crate::workbench::from_json(args.first().ok_or("Missing layout input")?)
            }
            "openCommandPalette" => {
                self.dialog = name.into();
                self.state["paletteQuery"] = json!("");
                self.state["paletteIndex"] = json!(0);
            }
            "searchCommands" => {
                self.state["paletteQuery"] = json!(arg);
                let commands = crate::palette::results(arg, self);
                self.state["paletteIndex"] =
                    json!(commands.iter().position(|c| c["enabled"] == true));
                return Ok(json!({"commands":commands}));
            }
            "navigatePalette" if self.dialog == "openCommandPalette" => {
                let rows = crate::palette::results(
                    self.state["paletteQuery"].as_str().unwrap_or_default(),
                    self,
                );
                let enabled: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r["enabled"] == true)
                    .map(|(i, _)| i)
                    .collect();
                let current = self.state["paletteIndex"]
                    .as_u64()
                    .and_then(|i| enabled.iter().position(|&n| n == i as usize));
                if !enabled.is_empty() {
                    let pos = match arg {
                        "down" => current.map_or(0, |p| (p + 1) % enabled.len()),
                        "up" => current.map_or(enabled.len() - 1, |p| {
                            (p + enabled.len() - 1) % enabled.len()
                        }),
                        _ => return Err("Invalid palette direction".into()),
                    };
                    self.state["paletteIndex"] = json!(enabled[pos]);
                }
            }
            "executeCommand" => {
                let (action, arguments) =
                    crate::palette::binding(arg, self).ok_or("Команда недоступна")?;
                self.dispatch(action, &arguments)?;
                if self.dialog == "openCommandPalette" {
                    self.dialog.clear();
                }
            }
            "beginRevolve" | "beginExtrude" if self.closed_profile().is_some() => {
                self.state["extrudeMode"] = json!("new");
                self.state["extrudeTargets"] = if !self.dirty && !self.body_sources.is_empty() {
                    json!([0])
                } else {
                    json!([])
                };
                self.extrude_profiles = self.selected_sketch.into_iter().collect();
                self.state["extrudeProfiles"] = json!(self.extrude_profiles);
                self.dialog = if name == "beginRevolve" {
                    "revolve"
                } else {
                    "extrude"
                }
                .into();
                self.state["extrudeHeight"] = json!(10.);
                self.state["extrudeOffset"] = json!(0.);
            }
            "extrudeUpToPlane" | "extrudeUpToBody" if self.dialog == "extrude" => {
                use crate::extrusion::{to_body, to_plane, SketchPlane};
                let target = args.first().ok_or("Missing extrusion target")?;
                let offset =
                    self.profile_elevation() + self.state["extrudeOffset"].as_f64().unwrap_or(0.);
                let distance = if name == "extrudeUpToPlane" {
                    let origin = serde_json::from_value(target["origin"].clone())
                        .map_err(|e| e.to_string())?;
                    let normal = serde_json::from_value(target["normal"].clone())
                        .map_err(|e| e.to_string())?;
                    to_plane(SketchPlane::XY, offset, origin, normal)
                } else {
                    let index = target["index"]
                        .as_u64()
                        .and_then(|i| usize::try_from(i).ok())
                        .ok_or("Invalid body index")?;
                    let body = self
                        .scene_meshes
                        .get(index)
                        .filter(|_| !self.dirty)
                        .ok_or("Body unavailable")?;
                    let far = match target["side"].as_str() {
                        Some("far") => true,
                        Some("near") => false,
                        _ => return Err("Invalid target side".into()),
                    };
                    to_body(SketchPlane::XY, offset, &body.positions, far)
                }
                .map_err(|e| format!("Extrusion target: {e:?}"))?;
                self.state["extrudeHeight"] = json!(distance);
            }
            "setExtrudeMode" if self.profile_command() => {
                if !matches!(arg, "new" | "union" | "difference" | "intersection") {
                    return Err("Неизвестный режим выдавливания".into());
                }
                self.state["extrudeMode"] = json!(arg);
            }
            "setExtrudeTargets" if self.profile_command() => {
                let mut targets: Vec<usize> =
                    serde_json::from_value(args.first().cloned().ok_or("Expected body indices")?)
                        .map_err(|e| e.to_string())?;
                if self.dirty || targets.iter().any(|&i| i >= self.body_sources.len()) {
                    return Err("Выбранное тело недоступно".into());
                }
                targets.sort_unstable();
                targets.dedup();
                self.state["extrudeTargets"] = json!(targets);
            }
            "setExtrudeProfile" if self.dialog == "extrude" => {
                let input = args.first().ok_or("Missing profile choice")?;
                let index = input["index"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or("Invalid sketch index")?;
                let enabled = input["enabled"].as_bool().ok_or("Expected enabled flag")?;
                self.sketches
                    .get(index)
                    .filter(|sketch| sketch.closed)
                    .ok_or("Выберите замкнутый эскиз")?;
                if enabled {
                    if !self.extrude_profiles.contains(&index) {
                        self.extrude_profiles.push(index);
                    }
                } else {
                    self.extrude_profiles.retain(|&i| i != index);
                }
                self.state["extrudeProfiles"] = json!(self.extrude_profiles);
            }
            "setExtrudeOffset" if self.dialog == "extrude" => {
                let offset = args
                    .first()
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or("Нужно конечное смещение")?;
                self.state["extrudeOffset"] = json!(offset);
            }
            "setExtrudeHeight" if self.dialog == "extrude" => {
                let height = args
                    .first()
                    .and_then(Value::as_f64)
                    .filter(|h| h.is_finite() && h.abs() >= crate::extrusion::MIN_HEIGHT)
                    .ok_or("Нужна конечная ненулевая высота")?;
                self.state["extrudeHeight"] = json!(height);
            }
            "setRevolveAxis" if self.dialog == "revolve" && matches!(arg, "x" | "y") => {
                self.state["revolveAxis"] = json!(arg);
            }
            "setRevolveOffset" | "setRevolveAngle" | "setRevolveSegments"
                if self.dialog == "revolve" =>
            {
                let value = args
                    .first()
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or("Expected a finite number")?;
                match name {
                    "setRevolveOffset" => self.state["revolveOffset"] = json!(value),
                    "setRevolveAngle" if value != 0. && value.abs() <= 360. => {
                        self.state["revolveAngle"] = json!(value)
                    }
                    "setRevolveSegments"
                        if (8. ..=128.).contains(&value) && value.fract() == 0. =>
                    {
                        self.state["revolveSegments"] = json!(value as u64)
                    }
                    _ => return Err("Недопустимые параметры вращения".into()),
                }
            }
            "applyCommand" if self.dialog == "revolve" => {
                let points = self.closed_profile().ok_or("Выберите замкнутый эскиз")?;
                let tool = crate::revolution::tool_source(
                    points,
                    self.state["revolveAxis"].as_str().ok_or("Missing axis")?,
                    self.state["revolveOffset"]
                        .as_f64()
                        .ok_or("Missing offset")?,
                    self.state["revolveAngle"].as_f64().ok_or("Missing angle")?,
                    self.state["revolveSegments"]
                        .as_u64()
                        .ok_or("Missing segments")?,
                )?;
                let tool = if self.profile_elevation() != 0. {
                    format!("translate([0,0,{}]) {{ {tool} }}", self.profile_elevation())
                } else {
                    tool
                };
                let mode = self.state["extrudeMode"]
                    .as_str()
                    .ok_or("Missing result mode")?;
                let next = if mode == "new" {
                    format!("{}\n{tool}", self.source)
                } else {
                    self.combine_extrusion(mode, &tool)?
                };
                self.replace_and_build(next)?;
                self.dialog.clear();
            }
            "applyCommand" if self.dialog == "extrude" => {
                let height = self.state["extrudeHeight"].clone();
                self.dispatch("extrude", &[height])?;
                self.dialog.clear();
            }
            "cancelCommand" => self.dialog.clear(),
            "setExportQuality" if crate::export::presets().get(arg).is_some() => {
                self.state["exportQuality"] = json!(arg)
            }
            "setExportSplit" | "setExportZip" => {
                let on = args
                    .first()
                    .and_then(Value::as_bool)
                    .ok_or("Expected boolean")?;
                self.state[if name == "setExportZip" {
                    "exportZip"
                } else {
                    "exportSplit"
                }] = json!(on);
            }
            "setExportFormat" => {
                let spec: Value = serde_json::from_str(project_json!("commands/actions.json")).unwrap();
                if !spec["setExportFormat"]["type"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|x| x == arg)
                {
                    return Err("Неизвестный формат".into());
                }
                self.state["exportFormat"] = json!(arg);
            }
            "exportMesh" => {
                use base64::Engine;
                let files = crate::export::artifacts(self)?
                    .into_iter()
                    .map(|file| {
                        json!({
                            "name":file.name, "extension":file.extension,
                            "base64":base64::engine::general_purpose::STANDARD.encode(file.data)
                        })
                    })
                    .collect::<Vec<_>>();
                if files.len() == 1 {
                    return Ok(files.into_iter().next().unwrap());
                }
                return Ok(json!({"files":files}));
            }
            "beginSketch"
                if [
                    "select",
                    "rectangle",
                    "circle",
                    "arc",
                    "slot",
                    "trim",
                    "polyline",
                ]
                .contains(&arg) =>
            {
                self.dialog.clear();
                self.draft.clear();
                self.state["sketchTool"] = json!(arg);
                if arg == "slot" {
                    self.slot_draft = crate::slot_draft::SlotDraft::new(
                        self.state["slotWidth"].as_f64().unwrap_or(5.),
                    );
                }
                self.state["rectangleError"] = Value::Null;
                self.state["sketchPaneOpen"] = json!(true);
            }
            "setPickMode" if ["body", "vertex", "face", "edge"].contains(&arg) => {
                if arg != "edge" {
                    self.state["selectedEdge"] = Value::Null;
                    self.state["selectedEdges"] = json!([]);
                    self.state["additionalEdge"] = Value::Null;
                }
                if arg != "face" {
                    self.state["selectedFace"] = Value::Null;
                }
                self.state["pickMode"] = json!(arg)
            }
            "beginChamfer" | "beginFillet"
                if self.state["selectedEdge"].is_u64() && !self.dirty =>
            {
                self.dialog = if name == "beginChamfer" {
                    "chamfer"
                } else {
                    "edge-fillet"
                }
                .into();
                self.state["faceDistanceInput"] = json!("2");
                self.refresh_face_preview();
            }
            "setFilletMode" if self.dialog == "edge-fillet" && self.selected_nurbs.is_some() => {
                let mode = args
                    .first()
                    .and_then(Value::as_str)
                    .filter(|m| {
                        matches!(
                            *m,
                            "constant"
                                | "variable"
                                | "corner"
                                | "open-rim-g2-body"
                                | "rounded-rim-g2-body"
                                | "open-rim-g2-preview"
                                | "partial-preview"
                                | "rounded-rim-g2-preview"
                        )
                    })
                    .ok_or("Выберите тип скругления")?;
                self.state["filletMode"] = json!(mode);
                self.refresh_face_preview();
            }
            "editFilletEndRadius" if matches!(self.rim_mode(), "variable" | "open-rim-g2-body") => {
                self.state["filletEndRadius"] = json!(args
                    .first()
                    .and_then(Value::as_str)
                    .ok_or("Введите радиус B")?);
                self.refresh_face_preview();
            }
            "setFilletSegments" => {
                let value = args
                    .first()
                    .and_then(Value::as_u64)
                    .filter(|n| (2..=32).contains(n))
                    .ok_or("Введите число сегментов от 2 до 32")?;
                self.state["filletSegments"] = json!(value);
                if self.dialog == "edge-fillet" {
                    self.refresh_face_preview();
                }
            }
            "chamferEdges" | "filletEdges" => self.edit_selected_edges(
                name == "filletEdges",
                args.first()
                    .and_then(Value::as_f64)
                    .ok_or("Укажите размер")?,
            )?,
            "extendEdgeChain"
                if self.state["pickMode"] == "edge" && self.state["selectedEdge"].is_u64() =>
            {
                let endpoints = self
                    .selected_edges()?
                    .iter()
                    .map(|e| [e.a, e.b])
                    .collect::<Vec<_>>();
                let chain =
                    crate::body_edges::connected_chain(&endpoints, &self.selected_edge_indices());
                let active = self.state["selectedEdge"].clone();
                self.select_edges(chain)?;
                self.state["selectedEdge"] = active;
            }
            "selectEdges" if self.state["pickMode"] == "edge" => self.select_edges(
                serde_json::from_value(args.first().cloned().unwrap_or(Value::Null))
                    .map_err(|e| e.to_string())?,
            )?,
            "beginSplit" => {
                if crate::palette::binding("split", self).is_none() {
                    return Err("Выберите тело".into());
                }
                self.dialog = "split".into();
                self.state["splitAxis"] = json!("z");
                self.state["faceDistanceInput"] = json!("2");
                self.refresh_face_preview();
            }
            "setSplitAxis" if self.dialog == "split" && ["x", "y", "z"].contains(&arg) => {
                self.state["splitAxis"] = json!(arg);
                self.refresh_face_preview();
            }
            "splitBody" if self.dialog == "split" => self.split_selected(
                args.first()
                    .and_then(Value::as_f64)
                    .ok_or("Укажите смещение плоскости")?,
            )?,
            "beginPushPull" | "beginShell" => {
                let shell = name == "beginShell";
                if crate::palette::binding(if shell { "shell" } else { "push" }, self).is_none() {
                    return Err("Выберите грань твёрдого тела".into());
                }
                self.dialog = if shell { "shell" } else { "pushPull" }.into();
                self.state["faceDistanceInput"] = json!("2");
                if shell {
                    self.set_shell_openings(vec![self.state["selectedFace"]["index"]
                        .as_u64()
                        .unwrap() as usize])?;
                } else {
                    self.refresh_face_preview();
                }
            }
            "editFaceDistance"
                if matches!(
                    self.dialog.as_str(),
                    "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
                ) =>
            {
                self.state["faceDistanceInput"] = json!(args
                    .first()
                    .and_then(Value::as_str)
                    .ok_or("Укажите расстояние")?);
                self.refresh_face_preview();
            }
            "setShellOpenings" if self.dialog == "shell" => {
                self.set_shell_openings(
                    serde_json::from_value(args.first().cloned().unwrap_or(Value::Null))
                        .map_err(|e| e.to_string())?,
                )?;
            }
            "pushPullFace" | "shellFaces" => self.edit_selected_faces(
                name == "shellFaces",
                args.first()
                    .and_then(Value::as_f64)
                    .ok_or("Укажите расстояние")?,
            )?,
            "toggleSketchPane" => toggle(&mut self.state, "sketchPaneOpen"),
            "toggleTools" => toggle(&mut self.state, "toolsOpen"),
            "toggleCreate" => toggle(&mut self.state, "createOpen"),
            "toggleSnap" => toggle(&mut self.state, "snapEnabled"),
            "toggleBoxSelect" => toggle(&mut self.state, "boxSelect"),
            "toggleSmooth" => toggle(&mut self.state, "smoothDisplay"),
            "setAntiAliasing"
                if ["off", "msaa2", "msaa4", "fxaa", "msaa4_fxaa"].contains(&arg) =>
            {
                self.state["antiAliasing"] = json!(arg);
                if self.dialog == "openSettingsMenu" {
                    self.dialog.clear();
                }
            }
            "resetWorkplane" => self.state["workplane"] = json!("XY"),
            "openSketchDimensions" => {
                self.state["dockOpen"] = json!(true);
                self.state["dockTab"] = json!("props");
            }
            "setGizmoMode" if ["move", "rotate", "scale"].contains(&arg) => {
                self.state["gizmoMode"] = json!(arg);
            }
            "setNavigationMode" if ["orbit", "grip"].contains(&arg) => {
                self.state["navigationMode"] = json!(arg);
            }
            "zoomView" if ["in", "out"].contains(&arg) => {
                let factor = if arg == "in" { 1.2 } else { 1. / 1.2 };
                self.camera[2] = (self.camera[2] * factor).clamp(0.02, 200.);
            }
            "trimSketch" => {
                let input = args.first().ok_or("Expected sketch and point")?;
                let index = input["index"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or("Invalid sketch index")?;
                let p =
                    serde_json::from_value(input["point"].clone()).map_err(|e| e.to_string())?;
                let sketch = self.sketches.get(index).ok_or("Unknown sketch")?;
                let (edge, t, _) = crate::sketch_pick::nearest(&sketch.points, sketch.closed, p)
                    .ok_or("Select an edge to trim")?;
                let bounds = self
                    .sketches
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| (s.elevation - sketch.elevation).abs() < 1e-8)
                    .map(|(i, s)| planar_geometry::sketch_trim::Boundary {
                        id: i.to_string(),
                        points: s.points.clone(),
                        closed: s.closed,
                    })
                    .collect::<Vec<_>>();
                let chains = planar_geometry::sketch_trim::trim(
                    &sketch.points,
                    sketch.closed,
                    &index.to_string(),
                    edge,
                    t,
                    &bounds,
                )
                .map_err(|e| e.message)?;
                let pieces = chains
                    .into_iter()
                    .map(|points| Sketch {
                        elevation: sketch.elevation,
                        kind: "polyline".into(),
                        points,
                        closed: false,
                        slot: None,
                        analytic: None,
                    })
                    .collect::<Vec<_>>();
                let have_piece = !pieces.is_empty();
                self.change_sketches(index, 1, pieces);
                if have_piece {
                    self.select_sketch(index)?;
                } else {
                    self.selected_sketch = None;
                    self.state["selectedSketch"] = Value::Null;
                    self.state["sketch"] = Value::Null;
                    self.state["sketchCount"] = json!(self.sketches.len());
                }
                self.extrude_profiles.clear();
                self.dialog.clear();
            }
            "resizeSlot" => {
                let index = self.selected_sketch.ok_or("Choose a slot")?;
                let slot = self.sketches[index].slot.ok_or("Choose a slot")?;
                let change = args
                    .first()
                    .and_then(Value::as_object)
                    .ok_or("Expected slot dimensions")?;
                let dimension = |key: &str| {
                    change
                        .get(key)
                        .map(|v| v.as_f64().ok_or("Expected numeric dimension"))
                        .transpose()
                };
                let length = dimension("length")?;
                let width = dimension("width")?;
                if length.is_none() && width.is_none() {
                    return Err("Expected length or width".into());
                }
                let next = Sketch::from_slot(
                    slot.resize(length, width)
                        .ok_or("Invalid slot dimensions")?,
                    self.sketches[index].elevation,
                )?;
                next.validate()?;
                self.change_sketches(index, 1, vec![next]);
                self.select_sketch(index)?;
            }
            "setSlotWidth" => {
                let width = args
                    .first()
                    .and_then(Value::as_f64)
                    .filter(|w| (0.02..=1e6).contains(w))
                    .ok_or("Недопустимая ширина паза")?;
                if self.state["sketchTool"] == "slot" {
                    self.slot_draft.edit("width", &width.to_string())?;
                }
                self.state["slotWidth"] = json!(width);
            }
            "selectSceneObject" => {
                let (kind, index) = arg.split_once('-').ok_or("Expected scene object")?;
                let index: usize = index.parse().map_err(|_| "Invalid object index")?;
                let action = match kind {
                    "nurbs" => "selectNurbs",
                    "body" => "selectMesh",
                    "sketch" => "selectSketch",
                    _ => return Err("Объект недоступен".into()),
                };
                return self.dispatch(action, &[json!(index)]);
            }
            "selectSketch" => {
                let index = args
                    .first()
                    .and_then(Value::as_u64)
                    .and_then(|i| usize::try_from(i).ok())
                    .ok_or("Expected sketch index")?;
                self.select_sketch(index)?;
            }
            "transformSelected" => {
                let input = args.first().ok_or("Expected transform parameters")?;
                let delta: [f64; 3] =
                    serde_json::from_value(input["delta"].clone()).map_err(|e| e.to_string())?;
                let angle = input["angle"].as_f64().ok_or("Expected rotation")?;
                let scale = input["scale"]
                    .as_f64()
                    .filter(|v| *v >= 0.001)
                    .ok_or("Scale must be at least 0.001")?;
                if self.selected_sketch.is_some() {
                    if delta[2] != 0. {
                        return Err("Перемещение плоского эскиза задаётся по X и Y".into());
                    }
                    return self.dispatch(
                        "transformSketch",
                        &[json!({"delta":[delta[0],delta[1]],"angle":angle,"scale":scale})],
                    );
                }
                let i = self.selected.ok_or("Выберите тело или эскиз")?;
                if self.dirty {
                    return Err("Для преобразования нужна актуальная сборка".into());
                }
                let mesh = &self.scene_meshes[i];
                let matrix = polygon_core::scene_flatten::selection_matrix(
                    std::slice::from_ref(&mesh.positions),
                    delta,
                    [0., 0., 1.],
                    angle,
                    scale,
                )
                .map_err(|e| e.message)?;
                if !matrix.iter().flatten().all(|v| v.is_finite()) {
                    return Err("Преобразование выходит за диапазон координат".into());
                }
                let source: Vec<u16> = self.source.encode_utf16().collect();
                let span = self
                    .body_sources
                    .get(i)
                    .ok_or("Нет редактируемого вызова для тела")?;
                let decode = |part: &[u16]| String::from_utf16(part).map_err(|e| e.to_string());
                let next = format!(
                    "{}multmatrix({}) {{
{}
}}{}",
                    decode(&source[..span.start])?,
                    json!(matrix),
                    decode(&source[span.clone()])?,
                    decode(&source[span.end..])?
                );
                self.replace_and_build(next)?;
                if i < self.scene_meshes.len() {
                    self.select(Some(i));
                }
            }
            "transformSketch" | "offsetSketch" => {
                let i = self.selected_sketch.ok_or("Choose a sketch")?;
                let input = args.first().ok_or("Expected edit parameters")?;
                let next = if name == "transformSketch" {
                    self.sketches[i].transform(input)?
                } else {
                    self.sketches[i].offset(input.as_f64().ok_or("Expected offset")?)?
                };
                next.validate()?;
                self.change_sketches(i, 1, vec![next]);
                self.select_sketch(i)?;
            }
            "editSlotDraft" if self.state["sketchTool"] == "slot" => {
                let input = args.first().ok_or("Введите параметры паза")?;
                self.slot_draft.edit(
                    input["field"].as_str().ok_or("Expected field")?,
                    input["text"].as_str().ok_or("Expected quantity")?,
                )?;
            }
            "createExactSlot" if self.state["sketchTool"] == "slot" => {
                let slot = self.slot_draft.slot()?;
                self.insert_sketch(Sketch::from_slot(slot, 0.)?)?;
                self.state["slotWidth"] = json!(slot.width);
            }
            "createExactRectangle" if self.state["sketchTool"] == "rectangle" => {
                let input = args.first().ok_or("Введите точку и размеры")?;
                let origin =
                    serde_json::from_value(input["origin"].clone()).map_err(|e| e.to_string())?;
                let size =
                    serde_json::from_value(input["size"].clone()).map_err(|e| e.to_string())?;
                let points = planar_geometry::sketch_shapes::numeric_rectangle(origin, size)
                    .ok_or("Размеры от 0,01 мм, координаты углов в пределах ±1 000 000 мм")?;
                self.commit_sketch(points.to_vec(), true, None)?;
            }
            "finishPolyline" if self.state["sketchTool"] == "polyline" => {
                let input = args.first().ok_or("Expected polyline")?;
                let points: Vec<[f64; 2]> =
                    serde_json::from_value(input["points"].clone()).map_err(|e| e.to_string())?;
                let closed = input["closed"].as_bool().ok_or("Expected closed flag")?;
                if closed && points.len() < 3 {
                    return Err("A closed polyline needs at least three points".into());
                }
                self.commit_sketch(points, closed, None)?;
            }
            "drawSketchOnCanvas" => {
                let input = args.first().ok_or("Expected sketch gesture")?;
                let view = crate::viewport::Workspace::new(self, input)?;
                let screen: Vec<[f64; 2]> =
                    serde_json::from_value(input["points"].clone()).map_err(|e| e.to_string())?;
                let points = screen
                    .into_iter()
                    .map(|p| view.sketch_point(p))
                    .collect::<Result<Vec<_>, _>>()?;
                if self.state["sketchTool"] == "polyline" {
                    return self.dispatch(
                        "finishPolyline",
                        &[json!({"points":points,"closed":input["closed"]})],
                    );
                }
                return self.dispatch("sketchPoints", &[json!(points)]);
            }
            "sketchPoints" if self.state["sketchTool"] == "slot" => {
                let [a, b]: [[f64; 2]; 2] =
                    serde_json::from_value(args.first().cloned().ok_or("Expected two points")?)
                        .map_err(|e| e.to_string())?;
                let width = self.state["slotWidth"]
                    .as_f64()
                    .ok_or("Missing slot width")?;
                self.insert_sketch(Sketch::from_slot(crate::slot::Slot { a, b, width }, 0.)?)?;
            }
            "sketchPoints" => {
                let points: Vec<[f64; 2]> =
                    serde_json::from_value(args.first().cloned().ok_or("Expected points")?)
                        .map_err(|e| e.to_string())?;
                let [a, b] = points.as_slice() else {
                    return Err("Expected two points".into());
                };
                use crate::sketch_outline::{self, Outline};
                let shape = match self.state["sketchTool"].as_str() {
                    Some("rectangle")
                        if (a[0] - b[0]).abs() > 0.001 && (a[1] - b[1]).abs() > 0.001 =>
                    {
                        Outline::Rectangle
                    }
                    Some("circle") if (a[0] - b[0]).hypot(a[1] - b[1]) >= 0.001 => Outline::Circle,
                    Some("arc") if (a[0] - b[0]).hypot(a[1] - b[1]) >= 0.01 => Outline::Semicircle,
                    Some("circle" | "arc") => return Err("Radius is zero or too small".into()),
                    _ => return Err("Выберите круг или прямоугольник ненулевой площади".into()),
                };
                let origin = *a;
                let end = *b;
                let outline = match shape {
                    Outline::Rectangle => sketch_outline::points(shape, origin, end),
                    _ => {
                        let radius = (origin[0] - end[0]).hypot(origin[1] - end[1]);
                        let circle = matches!(shape, Outline::Circle);
                        if circle && radius < 0.01 {
                            sketch_outline::points(shape, origin, end)
                        } else {
                            sketch_outline::sample_curve(
                                origin,
                                radius,
                                0.,
                                if circle { 360. } else { 180. },
                                circle,
                            )
                            .ok_or("Invalid circle or arc parameters.")?
                        }
                    }
                };
                let radius = (origin[0] - end[0]).hypot(origin[1] - end[1]);
                let analytic = match shape {
                    Outline::Circle if radius >= 0.01 => Some(AnalyticCurve {
                        kind: CurveKind::Circle,
                        center: origin,
                        radius,
                        start: 0.,
                        sweep: 360.,
                    }),
                    Outline::Semicircle => Some(AnalyticCurve {
                        kind: CurveKind::Arc,
                        center: origin,
                        radius,
                        start: 0.,
                        sweep: 180.,
                    }),
                    _ => None,
                };
                self.commit_sketch(outline, !matches!(shape, Outline::Semicircle), analytic)?;
            }
            "extrude" => {
                let h = args
                    .first()
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && v.abs() >= crate::extrusion::MIN_HEIGHT)
                    .ok_or("Expected finite nonzero height")?;
                let polygon = if self.dialog == "extrude" {
                    self.profile_polygon()?
                } else {
                    format!(
                        "polygon({})",
                        json!(self.closed_profile().ok_or("Выберите замкнутый эскиз")?)
                    )
                };
                let tool = format!(
                    "translate([0,0,{}]) linear_extrude(height={}) {};",
                    self.profile_elevation()
                        + h.min(0.)
                        + if self.dialog == "extrude" {
                            self.state["extrudeOffset"].as_f64().unwrap_or(0.)
                        } else {
                            0.
                        },
                    h.abs(),
                    polygon
                );
                let mode = self.state["extrudeMode"].as_str().unwrap_or("new");
                let next = if self.dialog != "extrude" || mode == "new" {
                    format!("{}\n{tool}", self.source)
                } else {
                    self.combine_extrusion(mode, &tool)?
                };
                self.replace_and_build(next)?;
            }
            "insertPrimitive" => {
                let code = match arg {
                    "cube" => "cube(20);",
                    "sphere" => "sphere(r=10, $fn=32);",
                    "cylinder" => "cylinder(h=20,r=10,$fn=32);",
                    _ => return Err("Unknown primitive".into()),
                };
                let next = format!("{}\n{}", self.source, code);
                self.replace_and_build(next)?;
                self.state["createOpen"] = json!(false);
            }
            "setSource" => {
                let text = args
                    .first()
                    .and_then(Value::as_str)
                    .ok_or("Expected source text")?;
                if text != self.source {
                    self.record(self.history_entry(Change::Source(self.source_revision())));
                    self.source = text.to_owned();
                    if is_rush_source(&self.source) && self.name == "model.scad" {
                        self.name = "spinner.r".into();
                    } else if !is_rush_source(&self.source) && self.name == "spinner.r" {
                        self.name = "model.scad".into();
                    }
                    self.edit();
                    if self.state["autoRender"] == true {
                        self.build()?;
                    }
                }
            }
            "renderFull" => {
                if let Err(e) = self.build() {
                    self.state["statusSummary"] = json!(e);
                    return Err(e);
                }
            }
            "openWorkspaceMode" if ["solid", "mesh"].contains(&arg) => {
                self.state["workspaceMode"] = json!(arg)
            }
            "toggleEditor" => {
                self.dialog.clear();
                self.draft.clear();
                toggle(&mut self.state, "editorOpen");
            }
            "setSelectionMode" if ["point", "face", "object"].contains(&arg) => {
                self.state["selectionMode"] = json!(arg)
            }
            "toggleGrid" => toggle(&mut self.state, "gridVisible"),
            "toggleProjection" => {
                toggle(&mut self.state, "isOrthographic");
                self.state["projectionLabel"] = json!(if self.state["isOrthographic"] == true {
                    "Ортография"
                } else {
                    "Перспектива"
                });
            }
            "setDisplayMode" if ["shaded", "edges", "xray"].contains(&arg) => {
                self.state["displayMode"] = json!(arg)
            }
            "setAutoRender" => {
                self.state["autoRender"] = json!(args
                    .first()
                    .and_then(Value::as_bool)
                    .ok_or("Expected boolean")?);
                if self.dirty && self.state["autoRender"] == true {
                    self.build()?;
                }
            }
            "selectDockTab" | "toggleDock" | "closeDock" => {
                let command = match (name, arg) {
                    ("selectDockTab", "scene") => 1,
                    ("selectDockTab", "props" | "inspect") => 2,
                    ("toggleDock", _) => 3,
                    ("closeDock", _) => 4,
                    _ => return Err("Неизвестная вкладка".into()),
                };
                let state = crate::workbench::solid_dock_transition(
                    self.state["dockOpen"] == true,
                    self.state["dockTab"] == "props",
                    command,
                );
                self.state["dockOpen"] = json!(state & 1 != 0);
                self.state["dockTab"] = json!(if state & 2 != 0 { "props" } else { "scene" });
            }
            "openFileMenu" | "openSettingsMenu" | "openExportDialog" => self.dialog = name.into(),
            "openGeneratorDialog" => {
                crate::generator_state::ensure_initialized(self);
                self.dialog = name.into();
            }
            "setGeneratorTab" => crate::generator_state::set_tab(self, arg)?,
            "selectSkadisPreset" => crate::generator_state::select_skadis_preset(self, arg)?,
            "setGeneratorOption" => crate::generator_state::set_option(self, arg)?,
            "stepGeneratorParam" => crate::generator_state::step_param(self, arg)?,
            "applyGenerator" => {
                crate::generator_state::ensure_initialized(self);
                let (code, filename) = crate::generator_state::generate_current(self)?;
                self.replace_and_build(code)?;
                self.name = filename;
                let [yaw, pitch, _] = crate::viewport::isometric_camera();
                self.fit_view([yaw, pitch], false);
                self.dialog.clear();
            }
            "dismiss" => {
                self.face_preview = None;
                self.split_preview = None;
                self.dialog.clear();
                self.loft = Default::default();
            }
            "chooseEdge" | "chooseAdditionalEdge"
                if self.state["pickMode"] == "edge" && !self.selected_edges()?.is_empty() =>
            {
                self.dialog = name.into();
            }
            "clearAdditionalEdge" if self.state["pickMode"] == "edge" => {
                self.state["additionalEdge"] = Value::Null;
                if self.dialog == "chooseAdditionalEdge" {
                    self.dialog.clear();
                }
            }
            "clearEdgeChoice" if self.state["pickMode"] == "edge" => {
                if self.dialog == "chooseAdditionalEdge" {
                    self.state["additionalEdge"] = Value::Null;
                } else {
                    self.select_edges(Vec::new())?;
                }
                self.dialog.clear();
            }
            "stageAdditionalEdge" if self.state["pickMode"] == "edge" => {
                let i = args
                    .first()
                    .and_then(Value::as_u64)
                    .ok_or("Выберите ребро")? as usize;
                if i >= self.selected_edges()?.len() {
                    return Err("Неизвестное ребро".into());
                }
                self.state["additionalEdge"] = json!(i);
                if self.dialog == "chooseAdditionalEdge" {
                    self.dialog.clear();
                }
            }
            "addPickedEdge" if self.state["pickMode"] == "edge" => {
                let i = self.state["additionalEdge"]
                    .as_u64()
                    .ok_or("Выберите дополнительное ребро")? as usize;
                let mut ids = self.selected_edge_indices();
                crate::edge_selection::update(&mut ids, Some(i), true, false);
                self.select_edges(ids)?;
                self.state["selectedEdge"] = json!(i);
                self.state["additionalEdge"] = Value::Null;
                self.dialog.clear();
            }
            "selectEdge" if self.state["pickMode"] == "edge" => {
                let i = args
                    .first()
                    .and_then(Value::as_u64)
                    .ok_or("Укажите ребро")? as usize;
                self.select_edges(vec![i])?;
                if self.dialog == "chooseEdge" {
                    self.dialog.clear();
                }
            }
            "beginSubtract" => self.begin_subtract()?,
            "setSubtractField" if self.dialog == "subtract" && matches!(arg, "a" | "b") => {
                self.state["subtractField"] = json!(arg);
            }
            "pickSubtractBody" | "toggleSubtractBody" if self.dialog == "subtract" => {
                let i = args
                    .first()
                    .and_then(Value::as_u64)
                    .ok_or("Выберите тело")? as usize;
                self.pick_subtract(i, name == "toggleSubtractBody")?;
            }
            "applySubtract" if self.dialog == "subtract" => self.apply_subtract()?,
            "pickBodyAt" => self.pick_body_at(
                serde_json::from_value(args.first().cloned().ok_or("Expected projected point")?)
                    .map_err(|e| e.to_string())?,
            )?,
            "fitSelection" if self.has_view_selection() => {
                self.fit_view([self.camera[0], self.camera[1]], true)
            }
            "fitView" => self.fit_view([self.camera[0], self.camera[1]], false),
            "orbitView" => {
                let [dx, dy]: [f64; 2] =
                    serde_json::from_value(args.first().cloned().ok_or("Expected pointer delta")?)
                        .map_err(|e| e.to_string())?;
                let [yaw, pitch] = polygon_core::orbit_projection::drag_angles(
                    self.camera[0],
                    self.camera[1],
                    dx,
                    dy,
                );
                self.move_camera([yaw, pitch, self.camera[2]]);
            }
            "resetView" => {
                let [yaw, pitch, _] = crate::viewport::isometric_camera();
                self.fit_view([yaw, pitch], false);
            }
            "previousView" => {
                let previous = self.previous.take().ok_or("Нет предыдущего вида")?;
                (self.camera, self.view_center) = previous;
                self.state["canPreviousView"] = json!(false);
            }
            "selectMesh" if !self.dirty => {
                let i = args
                    .first()
                    .and_then(Value::as_u64)
                    .filter(|&i| i < (self.scene_meshes.len() as u64))
                    .ok_or("Нет такого тела")?;
                self.select(Some(i as usize));
            }
            "clearSelection" => {
                self.clear_sketch_selection();
                self.select(None);
            }
            "toggleIsolate" if self.selected.is_some() => toggle(&mut self.state, "isolated"),
            "focusSelection" if self.selected.is_some() => {
                self.state["isolated"] = json!(true);
                self.fit_view([self.camera[0], self.camera[1]], false);
            }
            "runGeometryAnalysis" if !self.dirty => {
                let i = self.selected.ok_or("Выберите тело")?;
                self.state["hasResult"] = json!(true);
                self.state["areaValue"] =
                    json!(format!("{:.2} мм²", self.scene_meshes[i].surface_area()));
            }
            "exportStl" if self.can_export() => {
                let mut out = String::new();
                for mesh in self.meshes.iter().chain(self.brep_bodies().map(|(_, m)| m)) {
                    out.push_str(&mesh.export_stl().map_err(|e| e.message)?);
                    out.push('\n');
                }
                return Ok(json!({"stl":out}));
            }
            _ => {
                return Err(format!(
                    "Действие {name} недоступно с этими аргументами или в текущем состоянии"
                ))
            }
        }
        Ok(
            json!({"state":self.state,"camera":self.camera,"viewCenter":self.view_center,"dialog":self.dialog,"stale":self.dirty,"file":self.name,"surfacePreparation":if self.dialog=="surfacePreparation"{json!({"inputs":self.curve_match.ids,"options":self.curve_match.options.state(),"report":self.curve_match.report,"error":self.curve_match.error})}else{Value::Null},"surfaceMatch":if self.dialog=="surfaceMatch"{json!({"inputs":self.curve_match.ids,"options":self.curve_match.options.state(),"report":self.curve_match.report,"error":self.curve_match.error})}else{Value::Null},"curveMatch":if self.dialog=="curveMatch"{json!({"inputs":self.curve_match.ids,"ends":self.curve_match.ends,"angle":self.curve_match.angle,"report":self.curve_match.report,"error":self.curve_match.error})}else{Value::Null},"sweep":self.loft.sweep.as_ref().map(|s|json!({"result":s.result,"targets":s.targets,"pathTolerance":s.path_tolerance,"orientation":if s.framed{"framed"}else{"translation"}})),"sweepReport":self.loft.sweep.as_ref().map(|s|&s.report),"loftSections":self.loft.sections,"nurbs":self.groups.nurbs.iter().map(|(group,o)|json!({"group":self.groups.name(*group),"object":o.definition})).collect::<Vec<_>>(),"materials":self.groups.materials,"groups":{"names":self.groups.names,"frames":self.groups.frames,"parents":self.groups.parents.iter().map(|&id|self.groups.name(id)).collect::<Vec<_>>(),"active":self.groups.name(self.active_group),"bodies":self.groups.bodies.iter().map(|&i|self.groups.name(i)).collect::<Vec<_>>(),"sketches":self.groups.sketches.iter().map(|&i|self.groups.name(i)).collect::<Vec<_>>()}}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bracket_open_rim_previews_a_strip_and_keeps_the_source_on_refused_sewing() {
        let step = include_str!("../../../crates/cad-step/tests/fixtures/curved-bracket-ap242.step");
        let imported =
            crate::sweep_body::geometry(json!({"op":"brep_nurbs_import_step_v10","text":step}))
                .unwrap();
        let brep = &imported["model"];
        let edge = brep["edges"]
            .as_array()
            .unwrap()
            .iter()
            .position(|e| {
                e["curve"]["degree"] == 3
                    && e["curve"]["controlPoints"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|p| p[2].as_f64() == Some(26.))
            })
            .unwrap();
        let object = crate::nurbs::Object::from_definition(
            "brep",
            json!({"id":"stock","name":"Bracket","brep":brep}),
        )
        .unwrap();
        let mut m = Model::new();
        Arc::make_mut(&mut m.groups)
            .nurbs
            .push((0, Arc::new(object)));
        m.select_nurbs(0).unwrap();
        m.dispatch("setPickMode", &[json!("edge")]).unwrap();
        m.dispatch("selectEdge", &[json!(edge)]).unwrap();
        m.dispatch("beginFillet", &[]).unwrap();
        m.dispatch("editFaceDistance", &[json!("1")]).unwrap();
        m.dispatch("setFilletMode", &[json!("open-rim-g2-preview")])
            .unwrap();
        assert!(
            m.split_preview.is_some(),
            "{}",
            m.state["faceDistanceError"]
        );
        assert!(m.dispatch("filletEdges", &[json!(1)]).is_err());
        assert_eq!(&m.groups.nurbs[0].1.definition["brep"], brep);
        m.dispatch("editFaceDistance", &[json!("5")]).unwrap();
        assert!(m.face_preview.is_none());
        m.dispatch("editFaceDistance", &[json!("1")]).unwrap();
        m.dispatch("setFilletMode", &[json!("open-rim-g2-body")])
            .unwrap();
        m.dispatch("editFilletEndRadius", &[json!("1")]).unwrap();
        let error = m.dispatch("filletEdges", &[json!(1)]).unwrap_err();
        assert!(error.contains("Unqualified closure"));
        assert_eq!(&m.groups.nurbs[0].1.definition["brep"], brep);
    }

    #[test]
    fn annular_preview_modes_preserve_source_and_rebuild_applies_once() {
        let tube = crate::sweep_body::geometry(
            json!({"op":"brep_nurbs_tube","outerRadius":20,"innerRadius":5,"height":6}),
        )
        .unwrap();
        let mut m = Model::new();
        let body = crate::nurbs::Object::from_definition(
            "brep",
            json!({"id":"tube","name":"Tube","brep":tube}),
        )
        .unwrap();
        Arc::make_mut(&mut m.groups).nurbs.push((0, Arc::new(body)));
        m.select_nurbs(0).unwrap();
        m.dispatch("setPickMode", &[json!("edge")]).unwrap();
        m.dispatch("selectEdge", &[json!(2)]).unwrap();
        m.dispatch("beginFillet", &[]).unwrap();
        m.dispatch("setFilletMode", &[json!("partial-preview")])
            .unwrap();
        m.dispatch("editFaceDistance", &[json!("1")]).unwrap();
        assert!(m.face_preview.is_some(), "{}", m.state["faceDistanceError"]);
        assert!(m.dispatch("filletEdges", &[json!(1)]).is_err());
        assert_eq!(m.groups.nurbs[0].1.definition["brep"], tube);
        m.dispatch("dismiss", &[]).unwrap();
        assert!(m.dispatch("filletEdges", &[json!(1)]).is_err());
        m.dispatch("beginFillet", &[]).unwrap();
        let top_edges = m
            .selected_edges()
            .unwrap()
            .iter()
            .filter(|e| {
                e.points
                    .iter()
                    .all(|p| (p[2] - 6.).abs() < 1e-6 && (p[0].hypot(p[1]) - 20.).abs() < 1e-6)
            })
            .map(|e| e.index)
            .collect::<Vec<_>>();
        assert_eq!(top_edges.len(), 4);
        m.dispatch("setFilletMode", &[json!("constant")]).unwrap();
        m.dispatch("selectEdges", &[json!(top_edges)]).unwrap();
        m.dispatch("filletEdges", &[json!(1)]).unwrap();
        let rounded = m.groups.nurbs[0].1.definition["brep"].clone();
        let face = rounded["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["surface"]["degreeU"] == 2 && f["surface"]["degreeV"] == 2)
            .unwrap();
        let rail = rounded["loops"][face["outer"].as_u64().unwrap() as usize]["coedges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| {
                let p = &c["pcurve"]["controlPoints"];
                p[0][1] == p[1][1]
            })
            .unwrap()["edge"]
            .clone();
        m.dispatch("selectNurbs", &[json!(0)]).unwrap();
        m.dispatch("selectEdge", &[rail]).unwrap();
        m.dispatch("beginFillet", &[]).unwrap();
        m.dispatch("setFilletMode", &[json!("rounded-rim-g2-preview")])
            .unwrap();
        m.dispatch("editFaceDistance", &[json!("")]).unwrap();
        assert!(m.face_preview.is_some(), "{}", m.state["faceDistanceError"]);
        let scene = crate::viewport::window_scene(&m, [1100, 660]).unwrap();
        assert!(scene
            .ir
            .controls
            .iter()
            .any(|c| c.key == "preview-rounded-rim"));
        assert!(!scene.ir.controls.iter().any(|c| c.key == "face-distance"));
        assert!(m.dispatch("filletEdges", &[json!(0)]).is_err());
        m.dispatch("setFilletMode", &[json!("rounded-rim-g2-body")])
            .unwrap();
        m.dispatch("filletEdges", &[json!(0)]).unwrap();
        assert_ne!(m.groups.nurbs[0].1.definition["brep"], rounded);
        m.dispatch("undo", &[]).unwrap();
        assert_eq!(m.groups.nurbs[0].1.definition["brep"], rounded);
    }

    #[test]
    fn chamfer_selected_edge_updates_volume_and_undo_restores_selection() {
        for retained in [false, true] {
            let mut model = Model::new();
            if retained {
                let brep = crate::sweep_body::geometry(
                    json!({"op":"brep_nurbs_box","min":[0,0,0],"max":[10,10,10]}),
                )
                .unwrap();
                let body = crate::nurbs::Object::from_definition(
                    "brep",
                    json!({"id":"stock","name":"Stock","brep":brep}),
                )
                .unwrap();
                Arc::make_mut(&mut model.groups)
                    .nurbs
                    .push((0, Arc::new(body)));
                model.select_nurbs(0).unwrap();
            } else {
                model
                    .dispatch("setSource", &[json!("cube(10,center=true);")])
                    .unwrap();
                model.dispatch("renderFull", &[]).unwrap();
                model.dispatch("selectMesh", &[json!(0)]).unwrap();
            }
            model.dispatch("setPickMode", &[json!("edge")]).unwrap();
            assert_eq!(model.selected_edges().unwrap().len(), 12);
            assert!(model.dispatch("selectEdge", &[json!(12)]).is_err());
            model.dispatch("selectEdge", &[json!(0)]).unwrap();
            model
                .dispatch("executeCommand", &[json!("chamfer")])
                .unwrap();
            assert_eq!(model.dialog, "chamfer");
            assert!(
                (model
                    .face_preview
                    .as_ref()
                    .expect("missing chamfer preview")
                    .volume()
                    - 980.)
                    .abs()
                    < 1e-6
            );
            model.dispatch("chamferEdges", &[json!(2)]).unwrap();
            let volume = |m: &Model| {
                if retained {
                    m.brep_bodies().next().unwrap().1.volume()
                } else {
                    m.scene_meshes[0].volume()
                }
            };
            assert!((volume(&model) - 980.).abs() < 1e-6);
            model.dispatch("undo", &[]).unwrap();
            assert!((volume(&model) - 1000.).abs() < 1e-6);
            assert_eq!(model.state["selectedEdges"], json!([0]));
            model.dispatch("redo", &[]).unwrap();
            assert!((volume(&model) - 980.).abs() < 1e-6);
        }
    }

    #[test]
    fn constant_fillet_preserves_exact_edges_and_mesh_segment_count() {
        for retained in [false, true] {
            let mut model = Model::new();
            if retained {
                let brep = crate::sweep_body::geometry(
                    json!({"op":"brep_nurbs_box","min":[0,0,0],"max":[10,10,10]}),
                )
                .unwrap();
                let body = crate::nurbs::Object::from_definition(
                    "brep",
                    json!({"id":"stock","name":"Stock","brep":brep}),
                )
                .unwrap();
                Arc::make_mut(&mut model.groups)
                    .nurbs
                    .push((0, Arc::new(body)));
                model.select_nurbs(0).unwrap();
            } else {
                model
                    .dispatch("setSource", &[json!("cube(10,center=true);")])
                    .unwrap();
                model.dispatch("renderFull", &[]).unwrap();
                model.dispatch("selectMesh", &[json!(0)]).unwrap();
            }
            model.dispatch("setPickMode", &[json!("edge")]).unwrap();
            let edge = model
                .selected_edges()
                .unwrap()
                .iter()
                .find(|edge| {
                    (edge.points.first().unwrap()[2] - edge.points.last().unwrap()[2]).abs() > 9.
                })
                .unwrap()
                .index;
            model.dispatch("selectEdge", &[json!(edge)]).unwrap();
            model
                .dispatch("executeCommand", &[json!("edge-fillet")])
                .unwrap();
            assert_eq!(model.dialog, "edge-fillet");
            if !retained {
                model.dispatch("setFilletSegments", &[json!(3)]).unwrap();
                let triangles = model.face_preview.as_ref().unwrap().indices.len();
                model.dispatch("setFilletSegments", &[json!(24)]).unwrap();
                assert!(model.face_preview.as_ref().unwrap().indices.len() > triangles);
            }
            assert!(
                model.face_preview.is_some(),
                "{}",
                model.state["faceDistanceError"]
            );
            model.dispatch("filletEdges", &[json!(2)]).unwrap();
            let volume = if retained {
                model.brep_bodies().next().unwrap().1.volume()
            } else {
                model.scene_meshes[0].volume()
            };
            assert!(
                (volume - (960. + 10. * std::f64::consts::PI)).abs() < 0.5,
                "{volume}"
            );
            model.dispatch("undo", &[]).unwrap();
            assert_eq!(model.state["selectedEdges"], json!([edge]));
            model.dispatch("redo", &[]).unwrap();
        }
    }

    #[test]
    fn splitting_retained_geometry_preserves_brep_and_object_identity_through_redo() {
        let mut model = Model::new();
        let brep = crate::sweep_body::geometry(
            json!({"op":"brep_nurbs_box","min":[0,0,0],"max":[10,10,10]}),
        )
        .unwrap();
        let body = crate::nurbs::Object::from_definition(
            "brep",
            json!({"id":"source","name":"Stock","brep":brep}),
        )
        .unwrap();
        Arc::make_mut(&mut model.groups)
            .nurbs
            .push((0, Arc::new(body)));
        model.select_nurbs(0).unwrap();
        model.dispatch("beginSplit", &[]).unwrap();
        model.dispatch("splitBody", &[json!(3)]).unwrap();
        assert_eq!(model.groups.nurbs.len(), 2);
        let second = model.groups.nurbs[1].1.definition["id"].clone();
        assert_ne!(second, "source");
        let volumes = |m: &Model| {
            m.brep_bodies()
                .map(|(_, m)| m.volume().round() as u32)
                .collect::<Vec<_>>()
        };
        assert_eq!(volumes(&model), [700, 300]);
        assert_eq!(model.groups.nurbs[0].1.definition["id"], "source");
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(volumes(&model), [1000]);
        model.dispatch("redo", &[]).unwrap();
        assert_eq!(volumes(&model), [700, 300]);
        assert_eq!(model.groups.nurbs[1].1.definition["id"], second);
    }

    #[test]
    fn split_keeps_separate_bodies_and_restores_their_group_and_material() {
        let mut model = Model::new();
        let source = "// заготовка 🧊\ncube([10,8,6]); translate([25,0,0]) cube(1);";
        model.dispatch("setSource", &[json!(source)]).unwrap();
        model.dispatch("renderFull", &[]).unwrap();
        model.dispatch("selectMesh", &[json!(0)]).unwrap();
        model
            .dispatch(
                "setBodyMaterial",
                &[json!({"name":"Metal","color":"#909aaa"})],
            )
            .unwrap();
        model.dispatch("addEmptyGroup", &[]).unwrap();
        model.dispatch("moveSelectionToGroup", &[]).unwrap();
        model.dispatch("executeCommand", &[json!("split")]).unwrap();
        model.dispatch("setSplitAxis", &[json!("x")]).unwrap();
        model
            .dispatch("editFaceDistance", &[json!("3 mm")])
            .unwrap();
        assert!((model.face_preview.as_ref().unwrap().volume() - 336.).abs() < 1e-7);
        assert!((model.split_preview.as_ref().unwrap().volume() - 144.).abs() < 1e-7);
        assert!(model.dispatch("splitBody", &[json!(15)]).is_err());
        assert_eq!(model.source, source);
        model.dispatch("splitBody", &[json!(3)]).unwrap();
        let volumes = |m: &Model| {
            m.scene_meshes
                .iter()
                .map(|m| m.volume().round() as u32)
                .collect::<Vec<_>>()
        };
        assert_eq!(volumes(&model), [336, 1, 144]);
        assert_ne!(model.groups.bodies[0], 0);
        assert_eq!(model.groups.bodies[2], model.groups.bodies[0]);
        assert!(model.groups.materials[0].is_some());
        assert_eq!(model.groups.materials[2], model.groups.materials[0]);
        assert_eq!(model.groups.bodies.len(), 3);
        assert_eq!(model.groups.materials.len(), 3);
        assert_eq!(model.selected, Some(0));
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.source, source);
        assert_eq!(volumes(&model), [480, 1]);
        model.dispatch("redo", &[]).unwrap();
        assert_eq!(volumes(&model), [336, 1, 144]);
    }

    #[test]
    fn shell_openings_on_a_cube_preserve_thickness_and_history() {
        let mut model = Model::new();
        let source = "cube(10,center=true);";
        model.dispatch("setSource", &[json!(source)]).unwrap();
        model.dispatch("renderFull", &[]).unwrap();
        model.move_camera([0., std::f64::consts::FRAC_PI_2, 1.]);
        model.dispatch("setPickMode", &[json!("face")]).unwrap();
        model.pick_body_at([0., 0.]).unwrap();
        model.dispatch("executeCommand", &[json!("shell")]).unwrap();
        assert!((model.face_preview.as_ref().unwrap().volume() - 712.).abs() < 1e-7);
        model
            .dispatch("editFaceDistance", &[json!("1 mm")])
            .unwrap();
        assert!((model.face_preview.as_ref().unwrap().volume() - 424.).abs() < 1e-7);
        assert_eq!(model.source, source);
        assert!((model.scene_meshes[0].volume() - 1000.).abs() < 1e-7);
        model.dispatch("editFaceDistance", &[json!("bad")]).unwrap();
        assert!(model.face_preview.is_none());
        assert!(model.state["faceDistanceError"].is_string());
        model.dispatch("editFaceDistance", &[json!("2")]).unwrap();
        let top = model.state["selectedFace"]["index"].as_u64().unwrap();
        assert_eq!(model.state["shellOpenings"], json!([top]));
        model.pick_body_at([0., 0.]).unwrap();
        assert_eq!(model.state["shellOpenings"], json!([]));
        assert!(model.dispatch("shellFaces", &[json!(2)]).is_err());
        model.pick_body_at([0., 0.]).unwrap();
        assert!(model.dispatch("setShellOpenings", &[json!([99])]).is_err());
        assert!(model.dispatch("shellFaces", &[json!(8)]).is_err());
        assert_eq!(model.source, source);
        model.dispatch("shellFaces", &[json!(2)]).unwrap();
        assert!((model.scene_meshes[0].volume() - 712.).abs() < 1e-7);
        assert!(model.scene_meshes[0].inspect().unwrap().closed);
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.source, source);
        assert_eq!(model.state["selectedFace"]["index"], top);
        model.dispatch("beginShell", &[]).unwrap();
        model.move_camera([0., -std::f64::consts::FRAC_PI_2, 1.]);
        model.pick_body_at([0., 0.]).unwrap();
        assert_eq!(model.state["shellOpenings"].as_array().unwrap().len(), 2);
        model.dispatch("shellFaces", &[json!(2)]).unwrap();
        assert!((model.scene_meshes[0].volume() - 640.).abs() < 1e-7);
        let mesh = &model.scene_meshes[0];
        assert!(mesh.inspect().unwrap().closed);
        let cavity = mesh
            .positions
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| (p[0].abs() - 3.).abs() < 1e-7 && (p[1].abs() - 3.).abs() < 1e-7);
        assert!(cavity.count() >= 8);
    }

    #[test]
    fn scene_commands_copy_and_remove_the_selected_module_call() {
        let mut model = Model::new();
        let source =
            "// корпус 🧊\nmodule part() { cube(2); }\npart();\ntranslate([30,0,0]) cube(3);";
        model.dispatch("setSource", &[json!(source)]).unwrap();
        model.dispatch("renderFull", &[]).unwrap();
        model.dispatch("selectMesh", &[json!(0)]).unwrap();
        model
            .dispatch("executeCommand", &[json!("duplicate")])
            .unwrap();
        assert_eq!(model.selected, Some(1));
        assert_eq!(model.scene_meshes.len(), 3);
        assert_eq!(model.state["volumeValue"], "43.00 мм³");
        let copy = model.source.clone();
        model
            .dispatch("executeCommand", &[json!("delete")])
            .unwrap();
        assert_eq!(model.state["volumeValue"], "35.00 мм³");
        assert_eq!(model.scene_meshes.len(), 2);
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.source, copy);
        assert_eq!(model.selected, Some(1));
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.source, source);
    }

    #[test]
    fn duplicate_slot_keeps_dimensions_and_history_selection() {
        let mut model = Model::new();
        model.dispatch("beginSketch", &[json!("slot")]).unwrap();
        model
            .dispatch("sketchPoints", &[json!([[0, 0], [12, 0]])])
            .unwrap();
        let original = model.sketches[0].slot.unwrap();
        model
            .dispatch("executeCommand", &[json!("duplicate")])
            .unwrap();
        let copy = model.sketches[1].slot.unwrap();
        assert_eq!(copy.a, [10., 10.]);
        assert_eq!(copy.b, [22., 10.]);
        assert_eq!(copy.width, original.width);
        model.dispatch("deleteSelected", &[]).unwrap();
        assert_eq!(model.selected_sketch, None);
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.selected_sketch, Some(1));
        assert_eq!(model.sketches[1].slot.unwrap().a, copy.a);
        model.dispatch("redo", &[]).unwrap();
        assert_eq!(model.state["sketchCount"], 1);
    }

    #[test]
    fn export_modal_dispatches_each_format_and_blocks_stale_geometry() {
        let mut model = Model::new();
        model.dispatch("insertPrimitive", &[json!("cube")]).unwrap();
        model.dispatch("openExportDialog", &[]).unwrap();
        for id in ["stl", "stl_binary", "3mf", "obj", "off", "amf", "ply"] {
            model.dispatch("setExportFormat", &[json!(id)]).unwrap();
            let result = model.dispatch("exportMesh", &[]).unwrap();
            assert!(!result["base64"].as_str().unwrap().is_empty());
            assert_eq!(
                result["extension"],
                if id == "stl_binary" { "stl" } else { id }
            );
        }
        assert!(model
            .dispatch("setExportFormat", &[json!("unknown")])
            .is_err());
        model.dispatch("dismiss", &[]).unwrap();
        assert!(model.dialog.is_empty());
        model.edit();
        assert!(model.dispatch("exportMesh", &[]).is_err());
    }
}

#[cfg(test)]
mod extrusion_tests {
    use super::*;

    #[test]
    fn extrusion_modes_apply_only_to_selected_source_bodies() {
        let untouched = "translate([30,0,0]) cube(3);";
        let source = format!(
            "// модель 🧊\nn=10; module block() {{ cube(n); }}\n{untouched}\nblock(); // конец"
        );
        for (mode, volume) in [
            ("union", 1527.),
            ("difference", 527.),
            ("intersection", 527.),
        ] {
            let mut model = Model::new();
            model.dispatch("setSource", &[json!(source)]).unwrap();
            model.dispatch("renderFull", &[]).unwrap();
            model
                .dispatch("beginSketch", &[json!("rectangle")])
                .unwrap();
            model
                .dispatch("sketchPoints", &[json!([[5, 0], [15, 10]])])
                .unwrap();
            model.dispatch("beginExtrude", &[]).unwrap();
            model.dispatch("setExtrudeMode", &[json!(mode)]).unwrap();
            model.dispatch("setExtrudeTargets", &[json!([1])]).unwrap();
            model.dispatch("applyCommand", &[]).unwrap();
            assert!(model.source.contains(&format!("{untouched}\n{mode}()")));
            assert!(model.source.ends_with("// конец"));
            let total_vol: f64 = model.meshes.iter().map(|m| m.volume().abs()).sum();
            assert!(
                (total_vol - volume).abs() < 1e-6,
                "{mode}: {:?}",
                model.state["volumeValue"]
            );
        }
    }

    #[test]
    fn invalid_contour_selection_preserves_the_document() {
        let mut model = Model::new();
        for corners in [[[0, 0], [10, 10]], [[5, 5], [15, 15]]] {
            model
                .dispatch("beginSketch", &[json!("rectangle")])
                .unwrap();
            model.dispatch("sketchPoints", &[json!(corners)]).unwrap();
        }
        model.dispatch("beginExtrude", &[]).unwrap();
        let set = |model: &mut Model, index: usize, enabled: bool| {
            model.dispatch(
                "setExtrudeProfile",
                &[json!({"index":index,"enabled":enabled})],
            )
        };
        set(&mut model, 1, false).unwrap();
        assert!(model.dispatch("applyCommand", &[]).is_err());
        assert!(set(&mut model, 2, true).is_err());
        for i in [0, 0, 1] {
            set(&mut model, i, true).unwrap();
        }
        assert_eq!(model.extrude_profiles, vec![0, 1]);
        assert!(model.dispatch("applyCommand", &[]).is_err());
        assert!(model.source.is_empty() && model.meshes.is_empty());
        assert_eq!(model.dialog, "extrude");
        set(&mut model, 0, false).unwrap();
        model.dispatch("applyCommand", &[]).unwrap();
        assert!((model.meshes[0].volume().abs() - 1000.).abs() < 1e-6);
    }

    #[test]
    fn signed_extrusion_targets_use_the_current_body_geometry() {
        let mut model = Model::new();
        model
            .dispatch("beginSketch", &[json!("rectangle")])
            .unwrap();
        model
            .dispatch("sketchPoints", &[json!([[0., 0.], [20., 10.]])])
            .unwrap();
        model.dispatch("beginExtrude", &[]).unwrap();
        model.dispatch("setExtrudeHeight", &[json!(-2.)]).unwrap();
        assert!(model
            .dispatch(
                "extrudeUpToPlane",
                &[json!({"origin":[3.,0.,0.],"normal":[1.,0.,0.]})]
            )
            .is_err());
        assert_eq!(model.state["extrudeHeight"], -2.);
        model
            .dispatch(
                "extrudeUpToPlane",
                &[json!({"origin":[0.,0.,-7.],"normal":[0.,0.,2.]})],
            )
            .unwrap();
        model.dispatch("applyCommand", &[]).unwrap();
        assert!((model.meshes[0].volume().abs() - 1400.).abs() < 1e-6);
        model.dispatch("beginExtrude", &[]).unwrap();
        model
            .dispatch("extrudeUpToBody", &[json!({"index":0,"side":"far"})])
            .unwrap();
        assert_eq!(model.state["extrudeHeight"], -7.);
    }

    #[test]
    fn canonical_rush_spinner_source_compiles_and_builds_all_twenty_gears() {
        let mut model = Model::new();
        model.load_initial_spinner();
        assert!(!model.dirty, "status={}", model.state["statusSummary"]);
        assert_eq!(model.name, "spinner.r");
        assert_eq!(model.part_meshes.len(), 20);
    }
}
