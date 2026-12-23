//! Best-effort mesh repair toward a manifold surface.
//!
//! Two modes:
//!
//! **Conservative** (default, [`repair`]) — only operations that cannot
//! silently destroy geometry intent:
//! 1. **Weld** — merge vertices closer than `epsilon` (exact weld with
//!    `epsilon = 0.0`). The tolerant weld hashes points into a grid of cell
//!    side `epsilon` and searches the 27 neighbouring cells, so near
//!    duplicates straddling a cell boundary still merge; the representative
//!    is always the lowest-index vertex of its cluster (O(n) expected).
//! 2. **Drop degenerates** — remove triangles that collapsed to a point or
//!    segment (after welding, or already degenerate in the input).
//! 3. **Unify orientation** — BFS over the face adjacency graph, flipping
//!    triangles so shared edges are traversed in opposite directions.
//!
//! **Full** ([`repair_with_mode`] with [`RepairMode::Full`]) — additionally:
//! 4. **Split non-manifold edges** — triangles around a 3+-use edge are
//!    grouped into manifold shells; extra shells get duplicated endpoints.
//! 5. **Stitch and fill boundary loops** — boundary walks that touch
//!    themselves (figure-eight / pinched boundaries) are cut into simple
//!    loops at the repeated vertex and filled before pinch splitting, so the
//!    touching vertex is not duplicated.
//! 6. **Split pinched vertices** — each disconnected fan component gets its
//!    own copy of the shared vertex.
//! 7. **Fill boundary loops** — simple boundary loops are triangulated
//!    (ear clipping on the best-fit plane projection) with orientation
//!    opposite to the surface boundary direction.
//!
//! [`repair_with_options`] adds work budgets (typed
//! [`RepairBudgetExhausted`] error carrying a deterministic partial result),
//! hole-filling limits (loop length, area, planarity), duplicate-face
//! removal, outward orientation by signed volume and a bounded fixed-point
//! iteration. What repair never does: remove self-intersections. Leftovers
//! are reported in [`RepairReport::residual`].

use crate::{EdgeKey, ManifoldReport, check, edge_key};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Result of a repair pass.
#[derive(Debug, Clone)]
pub struct RepairOutcome {
    /// Repaired mesh positions (welded; length shrinks when duplicates merge).
    pub positions: Vec<f64>,
    /// Repaired mesh indices (degenerates removed, orientation unified).
    pub indices: Vec<usize>,
    /// For every output triangle, the input triangle it came from; `None`
    /// for triangles added by hole filling.
    pub source_triangles: Vec<Option<usize>>,
    /// For every input vertex, the output vertex it became (after welding
    /// and, with `remove_isolated_vertices`, compaction); `None` when it was
    /// removed as unreferenced. Vertices added by splitting have no entry.
    pub vertex_remap: Vec<Option<usize>>,
    pub report: RepairReport,
}

/// Repair aggressiveness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepairMode {
    /// Weld + de-degenerate + orientation unify only.
    #[default]
    Conservative,
    /// Additionally split non-manifold edges, stitch non-simple boundary
    /// loops, split pinched vertices and fill boundary loops.
    Full,
}

/// Work limits for one repair call. `None` means unlimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RepairBudget {
    /// Abstract work units (vertex visits, triangle visits, ear-clipping
    /// candidate tests). Deterministic for a given input and options.
    pub max_work: Option<u64>,
    /// Vertices duplicated by non-manifold edge and pinch splitting.
    pub max_split_vertices: Option<usize>,
    /// Triangles added by hole filling.
    pub max_filled_triangles: Option<usize>,
}

/// Limits on which boundary loops hole filling may close. Loops outside the
/// limits are left open and counted in [`RepairReport::refused_holes`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HoleFillLimits {
    /// Maximum number of loop vertices.
    pub max_loop_vertices: Option<usize>,
    /// Maximum loop area (magnitude of the Newell vector area).
    pub max_area: Option<f64>,
    /// Maximum distance of a loop vertex from the loop's best-fit plane
    /// (Newell normal through the centroid), in mesh units.
    pub max_plane_deviation: Option<f64>,
}

/// Full repair configuration for [`repair_with_options`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairOptions {
    pub mode: RepairMode,
    /// Weld tolerance in mesh units (`0.0` = exact bitwise weld; negative is
    /// treated as `0.0`).
    pub epsilon: f64,
    pub budget: RepairBudget,
    pub hole_limits: HoleFillLimits,
    /// Cut self-touching boundary walks into simple loops and fill them
    /// (Full mode only).
    pub stitch_non_simple_loops: bool,
    /// Remove repeated triangles (same vertices, same orientation keep one;
    /// an opposite-orientation pair cancels and both are removed).
    pub remove_duplicate_faces: bool,
    /// Flip closed components with negative signed volume so normals point
    /// outward.
    pub orient_outward: bool,
    /// Upper bound on repeated passes until the mesh stops changing
    /// (`1` = single pass).
    pub max_iterations: usize,
    /// Drop vertices no output triangle references, compacting positions;
    /// `RepairOutcome::vertex_remap` tells the caller where each input vertex went.
    pub remove_isolated_vertices: bool,
}

impl Default for RepairOptions {
    fn default() -> Self {
        Self {
            mode: RepairMode::Conservative,
            epsilon: 0.0,
            budget: RepairBudget::default(),
            hole_limits: HoleFillLimits::default(),
            stitch_non_simple_loops: true,
            remove_duplicate_faces: false,
            orient_outward: false,
            max_iterations: 1,
            remove_isolated_vertices: false,
        }
    }
}

/// Which budget ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairBudgetKind {
    Work,
    SplitVertices,
    FilledTriangles,
}

/// A budget ran out. `partial` is the mesh after the last completed atomic
/// step, with its residual report; it is identical across runs.
#[derive(Debug, Clone)]
pub struct RepairBudgetExhausted {
    pub kind: RepairBudgetKind,
    pub partial: Box<RepairOutcome>,
}

impl std::fmt::Display for RepairBudgetExhausted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "repair budget exhausted: {:?}", self.kind)
    }
}

impl std::error::Error for RepairBudgetExhausted {}

/// What repair changed and what it could not fix.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepairReport {
    /// Vertices merged by welding.
    pub welded_vertices: usize,
    /// Triangles removed as degenerate (input or post-weld).
    pub removed_degenerate_triangles: usize,
    /// Triangles removed as duplicates (`remove_duplicate_faces`).
    pub removed_duplicate_triangles: usize,
    /// Triangles flipped to unify orientation (and outward orientation).
    pub flipped_triangles: usize,
    /// Closed components flipped because their signed volume was negative.
    pub inverted_components: usize,
    /// Vertices duplicated when splitting non-manifold edge shells and
    /// pinched fans (Full mode; 0 in Conservative).
    pub split_vertices: usize,
    /// Simple loops cut out of self-touching boundary walks.
    pub stitched_loops: usize,
    /// Boundary loops triangulated (Full mode; 0 in Conservative).
    pub filled_holes: usize,
    /// Triangles added by hole filling (Full mode; 0 in Conservative).
    pub filled_triangles: usize,
    /// Boundary loops left open because they exceed [`HoleFillLimits`].
    pub refused_holes: usize,
    /// Unreferenced vertices dropped by `remove_isolated_vertices`.
    pub removed_isolated_vertices: usize,
    /// Work units spent (see [`RepairBudget::max_work`]).
    pub work: u64,
    /// Passes run.
    pub iterations: usize,
    /// The last pass changed nothing (fixed point reached).
    pub converged: bool,
    /// A later pass reproduced an earlier mesh state.
    pub oscillation_detected: bool,
    /// Manifoldness issues that repair does not attempt: residual report
    /// computed on the repaired mesh.
    pub residual: ManifoldReport,
}

impl RepairOutcome {
    /// Strict 2-manifold after repair.
    pub fn is_manifold(&self) -> bool {
        self.report.residual.is_manifold()
    }
}

/// Weld + de-degenerate + orientation-unify `positions`/`indices`
/// (Conservative mode; see [`repair_with_mode`]).
///
/// `epsilon` is the weld tolerance in mesh units; use `0.0` for an exact
/// bitwise weld. Negative epsilon is treated as `0.0`.
pub fn repair(positions: &[f64], indices: &[usize], epsilon: f64) -> RepairOutcome {
    repair_with_mode(positions, indices, epsilon, RepairMode::Conservative)
}

/// Repair `positions`/`indices` with the given aggressiveness and no budget.
///
/// `epsilon` is the weld tolerance in mesh units; use `0.0` for an exact
/// bitwise weld. Negative epsilon is treated as `0.0`.
pub fn repair_with_mode(
    positions: &[f64],
    indices: &[usize],
    epsilon: f64,
    mode: RepairMode,
) -> RepairOutcome {
    let options = RepairOptions {
        mode,
        epsilon,
        ..RepairOptions::default()
    };
    match repair_with_options(positions, indices, &options) {
        Ok(out) => out,
        Err(exhausted) => *exhausted.partial, // unreachable: no limits set
    }
}

/// Repair with explicit options. Returns [`RepairBudgetExhausted`] (with a
/// deterministic partial result) when a budget limit is hit.
pub fn repair_with_options(
    positions: &[f64],
    indices: &[usize],
    options: &RepairOptions,
) -> Result<RepairOutcome, RepairBudgetExhausted> {
    let mut budget = Budget::new(options.budget);
    let max_iterations = options.max_iterations.max(1);
    let mut out = repair_pass(positions, indices, options, &mut budget);
    let mut report = out.report.clone();
    report.iterations = 1;
    // Convergence compares buffers in place; copies of earlier states are
    // kept only once a pass changes the mesh again (oscillation detection),
    // so the usual one- or two-pass repair never duplicates whole buffers.
    let mut history: Vec<(Vec<u64>, Vec<usize>)> = Vec::new();
    let mut converged = same_state(&out.positions, &out.indices, positions, indices);
    while !converged && budget.exhausted.is_none() && report.iterations < max_iterations {
        let next = repair_pass(&out.positions, &out.indices, options, &mut budget);
        report.iterations += 1;
        accumulate(&mut report, &next.report);
        let source = next
            .source_triangles
            .iter()
            .map(|s| s.and_then(|j| out.source_triangles[j]))
            .collect();
        converged = same_state(&next.positions, &next.indices, &out.positions, &out.indices);
        if !converged
            && (same_state(&next.positions, &next.indices, positions, indices)
                || history.iter().any(|(p, i)| {
                    i == &next.indices
                        && p.len() == next.positions.len()
                        && p.iter()
                            .zip(&next.positions)
                            .all(|(a, b)| *a == b.to_bits())
                }))
        {
            report.oscillation_detected = true;
        }
        if !converged && !report.oscillation_detected {
            history.push(state_key(&out.positions, &out.indices));
        }
        let vertex_remap = out
            .vertex_remap
            .iter()
            .map(|v| v.and_then(|w| next.vertex_remap[w]))
            .collect();
        out = RepairOutcome {
            source_triangles: source,
            vertex_remap,
            ..next
        };
        if report.oscillation_detected {
            break;
        }
    }
    if options.remove_isolated_vertices {
        let compact = crate::remove_isolated_vertices(&out.positions, &out.indices);
        if compact.removed > 0 {
            report.removed_isolated_vertices = compact.removed;
            out.vertex_remap = out
                .vertex_remap
                .iter()
                .map(|v| v.and_then(|w| compact.remap[w]))
                .collect();
            out.positions = compact.positions;
            out.indices = compact.indices;
            out.report.residual = check(&out.positions, &out.indices);
        }
    }
    report.converged = converged;
    report.work = budget.work;
    report.residual = out.report.residual.clone();
    out.report = report;
    match budget.exhausted {
        Some(kind) => Err(RepairBudgetExhausted {
            kind,
            partial: Box::new(out),
        }),
        None => Ok(out),
    }
}

/// Bitwise equality of two indexed meshes (so `-0.0 != 0.0` and NaN
/// payloads count, matching [`state_key`]).
fn same_state(
    a_positions: &[f64],
    a_indices: &[usize],
    b_positions: &[f64],
    b_indices: &[usize],
) -> bool {
    a_indices == b_indices
        && a_positions.len() == b_positions.len()
        && a_positions
            .iter()
            .zip(b_positions)
            .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn state_key(positions: &[f64], indices: &[usize]) -> (Vec<u64>, Vec<usize>) {
    (
        positions.iter().map(|x| x.to_bits()).collect(),
        indices.to_vec(),
    )
}

fn accumulate(total: &mut RepairReport, pass: &RepairReport) {
    total.welded_vertices += pass.welded_vertices;
    total.removed_degenerate_triangles += pass.removed_degenerate_triangles;
    total.removed_duplicate_triangles += pass.removed_duplicate_triangles;
    total.flipped_triangles += pass.flipped_triangles;
    total.inverted_components += pass.inverted_components;
    total.split_vertices += pass.split_vertices;
    total.stitched_loops += pass.stitched_loops;
    total.filled_holes += pass.filled_holes;
    total.filled_triangles += pass.filled_triangles;
    total.refused_holes = pass.refused_holes;
}

/// Running budget state shared by all passes of one repair call.
struct Budget {
    limits: RepairBudget,
    work: u64,
    split_vertices: usize,
    filled_triangles: usize,
    exhausted: Option<RepairBudgetKind>,
}

impl Budget {
    fn new(limits: RepairBudget) -> Self {
        Self {
            limits,
            work: 0,
            split_vertices: 0,
            filled_triangles: 0,
            exhausted: None,
        }
    }

    fn ok(&self) -> bool {
        self.exhausted.is_none()
    }

    /// Spend `units` of work; on overflow mark exhaustion and spend nothing.
    fn charge(&mut self, units: u64) -> bool {
        if !self.ok() {
            return false;
        }
        let next = self.work.saturating_add(units);
        if self.limits.max_work.is_some_and(|max| next > max) {
            self.exhausted = Some(RepairBudgetKind::Work);
            return false;
        }
        self.work = next;
        true
    }

    fn take_split(&mut self, n: usize) -> bool {
        if !self.ok() {
            return false;
        }
        if self
            .limits
            .max_split_vertices
            .is_some_and(|max| self.split_vertices + n > max)
        {
            self.exhausted = Some(RepairBudgetKind::SplitVertices);
            return false;
        }
        self.split_vertices += n;
        true
    }

    fn take_fill(&mut self, n: usize) -> bool {
        if !self.ok() {
            return false;
        }
        if self
            .limits
            .max_filled_triangles
            .is_some_and(|max| self.filled_triangles + n > max)
        {
            self.exhausted = Some(RepairBudgetKind::FilledTriangles);
            return false;
        }
        self.filled_triangles += n;
        true
    }
}

/// Triangle soup with per-triangle source ids.
struct Tris {
    tris: Vec<[usize; 3]>,
    source: Vec<Option<usize>>,
}

fn repair_pass(
    positions: &[f64],
    indices: &[usize],
    options: &RepairOptions,
    budget: &mut Budget,
) -> RepairOutcome {
    let epsilon = options.epsilon.max(0.0);
    let mut report = RepairReport::default();
    let vertex_count = positions.len() / 3;

    // --- 1. Weld vertices -------------------------------------------------
    let (mut pos, remap) = if budget.charge(vertex_count as u64) {
        let (p, r, merged) = weld(positions, epsilon);
        report.welded_vertices = merged;
        (p, r)
    } else {
        (positions.to_vec(), (0..vertex_count).collect())
    };

    // --- 2. Remap indices, drop degenerates -------------------------------
    let mut mesh = Tris {
        tris: Vec::with_capacity(indices.len() / 3),
        source: Vec::with_capacity(indices.len() / 3),
    };
    for (ti, t) in indices.as_chunks::<3>().0.iter().enumerate() {
        let tri = [remap[t[0]], remap[t[1]], remap[t[2]]];
        if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
            report.removed_degenerate_triangles += 1;
            continue;
        }
        mesh.tris.push(tri);
        mesh.source.push(Some(ti));
    }

    // --- 2b. Duplicate faces ----------------------------------------------
    if options.remove_duplicate_faces && budget.charge(mesh.tris.len() as u64) {
        report.removed_duplicate_triangles = remove_duplicate_faces(&mut mesh);
    }

    // --- 3. Unify orientation ---------------------------------------------
    if budget.charge(mesh.tris.len() as u64) {
        report.flipped_triangles = unify_orientation(&mut mesh.tris);
    }

    // --- 4-7. Full mode: splits + stitching + hole filling ----------------
    if options.mode == RepairMode::Full {
        report.split_vertices += split_non_manifold_edges(&mut pos, &mut mesh.tris, budget);
        if options.stitch_non_simple_loops {
            fill_boundary_loops(&pos, &mut mesh, options, true, budget, &mut report);
        }
        let pinched = split_pinched_vertices(&mut pos, &mut mesh.tris, budget);
        report.split_vertices += pinched;
        fill_boundary_loops(&pos, &mut mesh, options, false, budget, &mut report);
    }

    // --- 8. Outward orientation -------------------------------------------
    if options.orient_outward && budget.charge(mesh.tris.len() as u64) {
        let (components, flipped) = orient_outward(&pos, &mut mesh.tris);
        report.inverted_components = components;
        report.flipped_triangles += flipped;
    }

    let mut flat_indices = Vec::with_capacity(mesh.tris.len() * 3);
    for t in &mesh.tris {
        flat_indices.extend_from_slice(t);
    }
    report.residual = check(&pos, &flat_indices);
    RepairOutcome {
        positions: pos,
        indices: flat_indices,
        source_triangles: mesh.source,
        vertex_remap: remap.into_iter().map(Some).collect(),
        report,
    }
}

/// Weld vertices within `epsilon`. Returns (positions, remap, merged).
///
/// Every vertex joins the lowest-index earlier representative within
/// `epsilon` (searching the 27 neighbouring grid cells), otherwise becomes a
/// representative itself. Representatives keep their original coordinates,
/// so the result is independent of hash order and never drifts by chaining.
fn weld(positions: &[f64], epsilon: f64) -> (Vec<f64>, Vec<usize>, usize) {
    let vertex_count = positions.len() / 3;
    let mut remap: Vec<usize> = (0..vertex_count).collect();
    // Grows with the welded vertex count instead of reserving the whole
    // (often mostly duplicate) input, which the returned mesh would keep.
    let mut out: Vec<f64> = Vec::new();

    if epsilon == 0.0 {
        // Exact weld on bit patterns.
        let mut canonical: HashMap<[u64; 3], usize> = HashMap::new();
        for v in 0..vertex_count {
            let key = [
                positions[v * 3].to_bits(),
                positions[v * 3 + 1].to_bits(),
                positions[v * 3 + 2].to_bits(),
            ];
            let next = out.len() / 3;
            let id = *canonical.entry(key).or_insert_with(|| {
                out.extend_from_slice(&positions[v * 3..v * 3 + 3]);
                next
            });
            remap[v] = id;
        }
    } else {
        let inv = 1.0 / epsilon;
        let eps2 = epsilon * epsilon;
        let cell_of = |p: &[f64]| -> (i64, i64, i64) {
            (
                (p[0] * inv).floor() as i64,
                (p[1] * inv).floor() as i64,
                (p[2] * inv).floor() as i64,
            )
        };
        // Cell -> representative output ids, in creation order.
        let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        for v in 0..vertex_count {
            let p = &positions[v * 3..v * 3 + 3];
            let c = cell_of(p);
            let mut best: Option<usize> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(bucket) = grid.get(&(c.0 + dx, c.1 + dy, c.2 + dz)) else {
                            continue;
                        };
                        for &u in bucket {
                            let q = &out[u * 3..u * 3 + 3];
                            let d2 = (p[0] - q[0]).powi(2)
                                + (p[1] - q[1]).powi(2)
                                + (p[2] - q[2]).powi(2);
                            if d2 <= eps2 && best.is_none_or(|b| u < b) {
                                best = Some(u);
                            }
                        }
                    }
                }
            }
            remap[v] = match best {
                Some(u) => u,
                None => {
                    let id = out.len() / 3;
                    out.extend_from_slice(p);
                    grid.entry(c).or_default().push(id);
                    id
                }
            };
        }
    }
    let merged = vertex_count - out.len() / 3;
    (out, remap, merged)
}

/// Remove repeated triangles. Same cyclic vertex order: keep the first.
/// Opposite orientation: the pair cancels (both removed). Returns the number
/// of removed triangles.
fn remove_duplicate_faces(mesh: &mut Tris) -> usize {
    // Canonical rotation (smallest vertex first) keeps orientation.
    let canon = |t: [usize; 3]| -> [usize; 3] {
        let r = (0..3).min_by_key(|&i| t[i]).unwrap();
        [t[r], t[(r + 1) % 3], t[(r + 2) % 3]]
    };
    let mut keep = vec![true; mesh.tris.len()];
    // Oriented key -> indices of live triangles with that key.
    let mut live: HashMap<[usize; 3], Vec<usize>> = HashMap::new();
    for (ti, &t) in mesh.tris.iter().enumerate() {
        let k = canon(t);
        let rev = canon([t[0], t[2], t[1]]);
        if live.get(&k).is_some_and(|v| !v.is_empty()) {
            keep[ti] = false; // exact duplicate
            continue;
        }
        if let Some(other) = live.get_mut(&rev).and_then(|v| v.pop()) {
            keep[ti] = false; // cancels an opposite twin
            keep[other] = false;
            continue;
        }
        live.entry(k).or_default().push(ti);
    }
    let removed = keep.iter().filter(|k| !**k).count();
    let mut i = 0;
    mesh.tris.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    let mut i = 0;
    mesh.source.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    removed
}

/// Flip every closed component (all edges used exactly twice within it) whose
/// signed volume is negative. Returns (flipped components, flipped triangles).
fn orient_outward(positions: &[f64], triangles: &mut [[usize; 3]]) -> (usize, usize) {
    let n = triangles.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while parent[r] != r {
            r = parent[r];
        }
        let mut c = x;
        while parent[c] != r {
            let next = parent[c];
            parent[c] = r;
            c = next;
        }
        r
    }
    let corners = sorted_corner_edges(triangles);
    let mut open_root: HashSet<usize> = HashSet::new();
    let mut open_tris: Vec<usize> = Vec::new();
    for group in corners.chunk_by(|x, y| x.0 == y.0) {
        for w in group.windows(2) {
            let (a, b) = (find(&mut parent, w[0].1 / 3), find(&mut parent, w[1].1 / 3));
            if a != b {
                parent[a] = b;
            }
        }
        if group.len() != 2 {
            open_tris.extend(group.iter().map(|c| c.1 / 3));
        }
    }
    drop(corners);
    for t in open_tris {
        open_root.insert(find(&mut parent, t));
    }
    // Per-root signed volume, summed in triangle order (roots are triangle ids).
    let mut volume = vec![0.0f64; n];
    for (ti, triangle) in triangles.iter().enumerate() {
        let root = find(&mut parent, ti);
        let p = |v: usize| [positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]];
        let [a, b, c] = triangle.map(p);
        let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        volume[root] += det / 6.0;
    }
    let inverted: HashSet<usize> = volume
        .iter()
        .enumerate()
        .filter(|(r, v)| **v < 0.0 && !open_root.contains(r))
        .map(|(r, _)| r)
        .collect();
    let mut flipped = 0;
    for (ti, triangle) in triangles.iter_mut().enumerate() {
        if inverted.contains(&find(&mut parent, ti)) {
            triangle.swap(1, 2);
            flipped += 1;
        }
    }
    (inverted.len(), flipped)
}

/// `(edge key, triangle * 3 + corner)` for every corner edge `t[i] -> t[i+1]`,
/// sorted: the iteration order of a `BTreeMap<EdgeKey, Vec<_>>` filled in
/// triangle and corner order, without a heap allocation per edge.
fn sorted_corner_edges(triangles: &[[usize; 3]]) -> Vec<(EdgeKey, usize)> {
    let mut corners = Vec::with_capacity(triangles.len() * 3);
    for (ti, t) in triangles.iter().enumerate() {
        for i in 0..3 {
            corners.push((edge_key(t[i], t[(i + 1) % 3]), ti * 3 + i));
        }
    }
    corners.sort_unstable();
    corners
}

/// Flip triangles so every edge shared by exactly two triangles is
/// traversed in opposite directions. Returns the flip count.
///
/// BFS over the dual graph: an edge used twice imposes a constraint
/// between its two triangles; single-use (boundary) and 3+-use edges
/// impose none. Each connected component is oriented from an arbitrary
/// seed triangle; conflicting components cannot exist because constraints
/// are only checked, never forced.
fn unify_orientation(triangles: &mut [[usize; 3]]) -> usize {
    // Dual adjacency with the constraint: for edge used by triangles
    // (t1, a, b) and (t2, c, d), orientations agree iff the directed
    // half-edges are opposite, i.e. a == d && b == c. Edges are visited in
    // ascending key order and each triangle's neighbours keep that order,
    // which makes the BFS below reproducible (a flat sorted list replaced an
    // ordered map of per-edge vectors that dominated 1M+ triangle repairs).
    let corners = sorted_corner_edges(triangles);
    let half_edge = |corner: usize| {
        let (t, i) = (corner / 3, corner % 3);
        (t, triangles[t][i], triangles[t][(i + 1) % 3])
    };
    let mut links: Vec<(usize, usize, bool)> = Vec::new();
    for group in corners.chunk_by(|x, y| x.0 == y.0) {
        let [first, second] = group else {
            continue;
        };
        let (t1, a, b) = half_edge(first.1);
        let (t2, c, d) = half_edge(second.1);
        let agree = a == d && b == c;
        links.push((t1, t2, agree));
        links.push((t2, t1, agree));
    }
    drop(corners);
    // Stable counting sort of the links by source triangle (CSR).
    let mut offsets = vec![0usize; triangles.len() + 1];
    for &(t, _, _) in &links {
        offsets[t + 1] += 1;
    }
    for t in 0..triangles.len() {
        offsets[t + 1] += offsets[t];
    }
    let mut fill = offsets.clone();
    let mut dual = vec![(0usize, false); links.len()];
    for &(t, n, agree) in &links {
        dual[fill[t]] = (n, agree);
        fill[t] += 1;
    }
    drop(links);
    drop(fill);

    // BFS assigning desired flip parity per component.
    let mut flip = vec![false; triangles.len()];
    let mut visited = vec![false; triangles.len()];
    let mut stack = Vec::new();
    let mut flipped = 0usize;
    for seed in 0..triangles.len() {
        if visited[seed] {
            continue;
        }
        visited[seed] = true;
        stack.push((seed, false));
        while let Some((t, parity)) = stack.pop() {
            if flip[t] != parity && visited[t] && t != seed {
                // Constraint conflict within a component (e.g. mobius-like
                // configuration). Keep first assignment; residual report
                // will flag the edge.
                continue;
            }
            flip[t] = parity;
            visited[t] = true;
            for &(n, agree) in &dual[offsets[t]..offsets[t + 1]] {
                // If we flip t, neighbor must flip too to keep the
                // (dis)agreement.
                let n_parity = if agree { parity } else { !parity };
                if !visited[n] {
                    stack.push((n, n_parity));
                }
            }
        }
    }
    for (t, tri) in triangles.iter_mut().enumerate() {
        if flip[t] {
            tri.swap(1, 2);
            flipped += 1;
        }
    }
    flipped
}

// ---------------------------------------------------------------------------
// Full mode stages
// ---------------------------------------------------------------------------

mod split_vertices;
use split_vertices::{split_non_manifold_edges, split_pinched_vertices};
mod hole_fill;
mod attributes;
pub use attributes::{AttributeError, AttributedMesh, VertexAttributes};
use hole_fill::fill_boundary_loops;

#[cfg(test)]
#[path = "tests/repair.rs"]
mod tests;
