use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Preview,
    Full,
}

/// Parameters of a `brep_gear(...)` builtin call resolved by the OpenSCAD evaluator.
#[derive(Debug, Clone)]
pub struct GearCall {
    pub module: f64,
    pub teeth: usize,
    pub height: f64,
    pub pressure_angle: f64,
    pub helix_angle: f64,
    pub herringbone: bool,
    pub bore: f64,
    pub internal: bool,
    pub rim_width: f64,
    pub clearance: f64,
    pub backlash: f64,
    pub detail: usize,
}

/// Parameters of a `viewer_voronoi(...)` builtin call resolved by the OpenSCAD evaluator.
#[derive(Debug, Clone)]
pub struct VoronoiCall {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub pattern: String,
    pub cell: f64,
    pub rib: f64,
    pub seed: f64,
    pub jitter: f64,
    pub overhang: f64,
    pub gradient: f64,
    pub gradient_mode: String,
    pub radius: f64,
    pub slope: f64,
    pub frame: f64,
    pub max_sites: usize,
    pub seam_offset: f64,
    pub seam_dir: f64,
    pub perimeter: f64,
    pub open_left: bool,
    pub open_right: bool,
    pub open_bottom: bool,
    pub keep_out: Vec<[f64; 4]>,
    pub clip_out: Vec<[f64; 4]>,
    pub notches: Vec<[f64; 5]>,
    pub couple_walls: Option<Vec<f64>>,
}

/// Host tessellation of one `brep_gear(...)` call.
pub type GearHost<'h> = dyn Fn(&GearCall) -> Result<geometry_ops::Triangles, String> + 'h;
/// Host planar cells of one `viewer_voronoi(...)` call.
pub type VoronoiHost<'h> = dyn Fn(&VoronoiCall) -> Result<Vec<Vec<[f64; 2]>>, String> + 'h;

/// Host knobs for one evaluation. `should_abort` is the synchronous
/// cancellation flag (TS `shouldAbort` polled at statement/loop checkpoints).
pub struct EvaluatorOptions<'h> {
    pub record_geometry: bool,
    /// Allow viewer-specific mesh/lattice extensions (`viewer_voronoi`, `viewer_bend`)
    /// even when evaluating under `LanguageProfile::Stable2021`.
    pub allow_viewer_extensions: bool,
    pub should_abort: Option<&'h dyn Fn() -> bool>,
    /// Unseeded `rands` stream. TS uses `Math.random`; the deterministic
    /// default here is a splitmix64 stream (seeded `rands` is exact either way).
    pub random: Option<&'h RefCell<dyn FnMut() -> f64>>,
    /// Optional host callback for `brep_gear(...)` tessellation.
    pub external_gear: Option<&'h GearHost<'h>>,
    /// Optional host callback for `viewer_voronoi(...)` planar cell generation.
    pub external_voronoi:
        Option<&'h VoronoiHost<'h>>,
    /// Host animation position exposed as `$t` (0..1).
    pub animation_time: f64,
    pub quality: Quality,
}

impl Default for EvaluatorOptions<'_> {
    fn default() -> Self {
        Self {
            record_geometry: false,
            allow_viewer_extensions: false,
            should_abort: None,
            random: None,
            external_gear: None,
            external_voronoi: None,
            animation_time: 0.0,
            quality: Quality::Full,
        }
    }
}

/// Result of a successful evaluation.
pub struct Evaluation {
    /// Number of recorded solid outputs for each editable top-level call.
    pub scene_call_counts: Vec<usize>,
    /// UTF-16 source ranges of top-level calls that emitted solid geometry before the implicit union.
    pub scene_part_spans: Vec<std::ops::Range<usize>>,
    /// Recorded 3D outputs before the stable profile applies its implicit scene union.
    pub scene_part_roots: Vec<usize>,
    /// Authored `color(...)` RGBA per `scene_part_roots` entry (`None` when using auto-palette).
    pub scene_part_colors: Vec<Option<[f32; 4]>>,
    pub geometry: Option<geometry_ops::solid_program::Program>,
    pub shapes: Vec<ShapeDescriptor>,
    pub warnings: Vec<String>,
    pub reduced: bool,
}

#[derive(Clone)]
pub(super) enum CallChildren<'a> {
    List(&'a [Statement]),
    Passed(Rc<PassedCallChildren<'a>>),
}

pub(super) struct PassedCallChildren<'a> {
    pub(super) statements: &'a [Statement],
    pub(super) env: Env<'a>,
    pub(super) scope: Option<Rc<StableScope<'a>>>,
    pub(super) continuation: Option<CallChildren<'a>>,
}

/// Immutable evaluation context, cloned along evaluation paths exactly like
/// the TS `{...ctx, ...}` spreads; shared mutable state lives in `Evaluator`.
#[derive(Clone)]
pub(super) struct Ctx<'a> {
    pub(super) env: Env<'a>,
    pub(super) stable_scope: Option<Rc<StableScope<'a>>>,
    pub(super) scope_visible_before: usize,
    pub(super) call_children: Option<CallChildren<'a>>,
    pub(super) function_stack: Rc<Vec<String>>,
    pub(super) module_stack: Rc<Vec<String>>,
    pub(super) depth: usize,
    pub(super) viewport_root_locked: bool,
    pub(super) viewport_root_owner: Option<*const CallNode>,
}

impl<'a> Ctx<'a> {
    pub(super) fn with_env(&self, env: HashMap<String, Value<'a>>) -> Self {
        Self {
            env: env_of(env),
            ..self.clone()
        }
    }
    pub(super) fn push_function(&self, name: &str) -> Rc<Vec<String>> {
        let mut stack = (*self.function_stack).clone();
        stack.push(name.to_string());
        Rc::new(stack)
    }
    pub(super) fn push_module(&self, name: &str) -> Rc<Vec<String>> {
        let mut stack = (*self.module_stack).clone();
        stack.push(name.to_string());
        Rc::new(stack)
    }
}

/// Shared evaluator state (one per `evaluate` call).
pub struct Evaluator<'a> {
    pub(super) record_geometry: bool,
    pub(super) allow_viewer_extensions: bool,
    pub(super) geometry: RefCell<Vec<geometry_ops::solid_program::Node>>,
    pub(super) gear_nodes:
        RefCell<HashMap<([u64; 8], usize, usize, bool, bool), usize>>,
    pub(super) profiles: RefCell<Vec<geometry_ops::profile_program::Node>>,
    pub(super) units: &'a [u16],
    pub(super) profile: LanguageProfile,
    pub(super) quality: Quality,
    pub(super) ops: Cell<u64>,
    pub(super) value_budget: Cell<u64>,
    pub(super) value_meta: RefCell<HashMap<*const Vec<Value<'a>>, (u64, u32)>>,
    pub(super) warnings: RefCell<Vec<String>>,
    pub(super) functions: HashMap<String, &'a FunctionNode>,
    pub(super) modules: HashMap<String, &'a ModuleNode>,
    pub(super) reduced: Cell<bool>,
    pub(super) should_abort: Option<&'a dyn Fn() -> bool>,
    pub(super) random_host: Option<&'a RefCell<dyn FnMut() -> f64>>,
    pub(super) external_gear:
        Option<&'a GearHost<'a>>,
    pub(super) external_voronoi:
        Option<&'a VoronoiHost<'a>>,
    pub(super) animation_time: f64,
    pub(super) random_state: Cell<u64>,
}

pub(super) fn has_modifier(node: &CallNode, kind: &str) -> bool {
    node.viewport_modifiers.iter().any(|m| m.kind == kind)
}

/// Deterministic splitmix64 stream standing in for the host's unseeded
/// `Math.random` (TS only exposes it through unseeded `rands`, which is
/// nondeterministic there as well).
pub(super) fn splitmix64(state: u64) -> (u64, f64) {
    let next = state.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = next;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^= z >> 31;
    (next, (z >> 11) as f64 / 0x20_0000_0000_0000u64 as f64)
}
