//! Strength of a finished printed body: displacements, directional use of the
//! material and the place that fails first.
//!
//! * Elements: straight-sided quadratic tetrahedra on the grid mesh of
//!   [`crate::solid_mesh`]. The linear ones of [`crate::solid_fem`] are too
//!   stiff in bending and would report less stress than there is.
//! * Limits: tension and compression by principal stress, and separation and
//!   sliding of the layers by the stress on the layer plane.
//! * The stress at a node is the average over its elements weighted by volume.
//!   The peak at a clamped edge or a sharp inner corner has no finite limit, so
//!   it grows with refinement; [`study`] reports whether the use has settled.
//!
//! With an [`Infill`] only the walls are solid; the stresses above are those of
//! the wall material, and the inside is compared with its own, lower limits.
//!
//! Slender places may fold before the material fails: [`Study::buckling`].
//!
//! Small displacements, linear material, static load. Units: mm, N, MPa.

use crate::solid_fem::{BlockCsr, Material, Solver, gradients, von_mises};
use crate::solid_mesh::{BoundaryFace, MeshOptions, Surface, TetMesh, mesh_surface};
use crate::{Error, Result};
use nalgebra::{Matrix3, SMatrix, Vector3};
use std::collections::HashMap;

mod buckling;
mod infill;
pub use buckling::Buckling;
use infill::Filling;
pub use infill::Infill;

pub const MAX_NODES: usize = 90_000;
pub const MAX_LOADS: usize = 32;
/// The use of the material counts as settled below this relative change.
pub const SETTLED: f64 = 0.1;

fn invalid(s: &str) -> Error {
    Error::new("SOLID_STRENGTH_INVALID_INPUT", s)
}

/// Stresses at which the printed material fails, all positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub tension_mpa: f64,
    pub compression_mpa: f64,
    /// Pull that separates two layers.
    pub layer_tension_mpa: f64,
    /// Shear that slides one layer over another.
    pub layer_shear_mpa: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tension,
    Compression,
    LayerTension,
    LayerShear,
}

impl Mode {
    pub fn code(self) -> &'static str {
        match self {
            Mode::Tension => "tension",
            Mode::Compression => "compression",
            Mode::LayerTension => "layer-tension",
            Mode::LayerShear => "layer-shear",
        }
    }
}

/// A force spread evenly over the area of a face group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    pub group: u32,
    pub force_n: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct Case {
    pub material: Material,
    pub limits: Limits,
    /// Normal of the layers in part coordinates.
    pub build_dir: [f64; 3],
    pub fixed_groups: Vec<u32>,
    pub loads: Vec<Load>,
    /// `None` for a body that is solid throughout.
    pub infill: Option<Infill>,
}

#[derive(Clone, Debug)]
pub struct Level {
    pub cell_mm: f64,
    pub elements: usize,
    pub nodes: usize,
    pub max_displacement_mm: f64,
    pub max_use: f64,
    pub max_von_mises_mpa: f64,
    pub mode: Mode,
    /// Node with the highest use.
    pub critical_mm: [f64; 3],
    /// That node lies in the infill.
    pub critical_inside: bool,
    pub mesh_volume_mm3: f64,
    /// Volume of the plastic: less than the mesh with an infill.
    pub plastic_volume_mm3: f64,
    pub balance_error: f64,
    /// Computed on the coarse level only.
    pub buckling: Option<Buckling>,
}

/// Outer surface of the last level with the values at its vertices.
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub vertices_mm: Vec<[f64; 3]>,
    pub triangles: Vec<[usize; 3]>,
    pub displacements_mm: Vec<[f64; 3]>,
    pub material_use: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct Study {
    /// Coarse to fine.
    pub levels: Vec<Level>,
    pub body_volume_mm3: f64,
    /// Changes between the last two levels, relative to the last.
    pub displacement_change: f64,
    pub use_change: f64,
    pub buckling: Buckling,
    pub field: Field,
}

/// Local corners of the six edges, in the order of the nodes 4 to 9.
const EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (0, 2), (0, 3), (1, 3), (2, 3)];
const GAUSS_NEAR: f64 = 0.585_410_196_624_968_5;
const GAUSS_FAR: f64 = 0.138_196_601_125_010_5;
type Strain = SMatrix<f64, 6, 30>;

/// Volume coordinates of the four integration points, each a quarter of the volume.
fn volume_points() -> [[f64; 4]; 4] {
    std::array::from_fn(|g| std::array::from_fn(|i| if i == g { GAUSS_NEAR } else { GAUSS_FAR }))
}

struct Quadratic {
    nodes: Vec<[f64; 3]>,
    elements: Vec<[usize; 10]>,
    middle: HashMap<(usize, usize), usize>,
    /// Corners beside each node that follows the corners.
    middles: Vec<[usize; 2]>,
}

fn quadratic(mesh: &TetMesh) -> Result<Quadratic> {
    let mut nodes = mesh.nodes_mm.clone();
    let (mut middle, mut middles) = (HashMap::new(), Vec::new());
    let mut elements = Vec::with_capacity(mesh.tets.len());
    for t in &mesh.tets {
        let mut element = [t[0], t[1], t[2], t[3], 0, 0, 0, 0, 0, 0];
        for (slot, &(a, b)) in EDGES.iter().enumerate() {
            let (a, b) = (t[a].min(t[b]), t[a].max(t[b]));
            element[4 + slot] = *middle.entry((a, b)).or_insert_with(|| {
                nodes.push(std::array::from_fn(|k| (nodes[a][k] + nodes[b][k]) / 2.));
                middles.push([a, b]);
                nodes.len() - 1
            });
        }
        elements.push(element);
    }
    if nodes.len() > MAX_NODES {
        return Err(invalid("The strength mesh is too large; increase the cell size"));
    }
    Ok(Quadratic { nodes, elements, middle, middles })
}

/// Gradients of the four volume coordinates and the volume.
fn volume_gradients(nodes: &[[f64; 3]], t: &[usize; 10]) -> Result<([Vector3<f64>; 4], f64)> {
    let p: [Vector3<f64>; 4] = std::array::from_fn(|i| Vector3::from(nodes[t[i]]));
    let (b, volume) = gradients(&p)?;
    let g = std::array::from_fn(|i| Vector3::new(b[(0, 3 * i)], b[(1, 3 * i + 1)], b[(2, 3 * i + 2)]));
    Ok((g, volume))
}

/// Gradients of the ten shape functions at the volume coordinates `l`.
fn shape_gradients(g: &[Vector3<f64>; 4], l: [f64; 4]) -> SMatrix<f64, 3, 10> {
    SMatrix::from_columns(&std::array::from_fn::<_, 10, _>(|node| {
        if node < 4 {
            g[node] * (4. * l[node] - 1.)
        } else {
            let (i, j) = EDGES[node - 4];
            (g[i] * l[j] + g[j] * l[i]) * 4.
        }
    }))
}

/// Strain of the ten nodes at the volume coordinates `l`.
fn strain(g: &[Vector3<f64>; 4], l: [f64; 4]) -> Strain {
    let mut b = Strain::zeros();
    for (node, d) in shape_gradients(g, l).column_iter().enumerate() {
        let c = 3 * node;
        b[(0, c)] = d[0];
        b[(1, c + 1)] = d[1];
        b[(2, c + 2)] = d[2];
        b[(3, c)] = d[1];
        b[(3, c + 1)] = d[0];
        b[(4, c + 1)] = d[2];
        b[(4, c + 2)] = d[1];
        b[(5, c)] = d[2];
        b[(5, c + 2)] = d[0];
    }
    b
}

/// The largest share of a limit that the stress takes, and which limit it is.
pub fn material_use(s: &[f64; 6], limits: &Limits, layer: &Vector3<f64>) -> (f64, Mode) {
    let m = Matrix3::new(s[0], s[3], s[5], s[3], s[1], s[4], s[5], s[4], s[2]);
    let principal = m.symmetric_eigenvalues();
    let pull = m * layer;
    let normal = pull.dot(layer);
    let shear = (pull - layer * normal).norm();
    let mut worst = (0., Mode::Tension);
    for (value, limit, mode) in [
        (principal.max(), limits.tension_mpa, Mode::Tension),
        (-principal.min(), limits.compression_mpa, Mode::Compression),
        (normal, limits.layer_tension_mpa, Mode::LayerTension),
        (shear, limits.layer_shear_mpa, Mode::LayerShear),
    ] {
        if value / limit > worst.0 {
            worst = (value / limit, mode);
        }
    }
    worst
}

fn check(case: &Case) -> Result<Vector3<f64>> {
    let l = &case.limits;
    if [l.tension_mpa, l.compression_mpa, l.layer_tension_mpa, l.layer_shear_mpa]
        .iter()
        .any(|x| !(x.is_finite() && *x > 0.))
    {
        return Err(invalid("Strength limits must be positive"));
    }
    if case.loads.is_empty() || case.loads.len() > MAX_LOADS {
        return Err(invalid("Give 1 to 32 loads"));
    }
    if case.loads.iter().flat_map(|x| x.force_n).any(|x| !x.is_finite())
        || case.loads.iter().all(|x| x.force_n == [0.; 3])
    {
        return Err(invalid("At least one load must be a finite force other than zero"));
    }
    if case.loads.iter().any(|x| case.fixed_groups.contains(&x.group)) {
        return Err(invalid("A fixed face cannot carry a load"));
    }
    if let Some(infill) = &case.infill {
        infill.check()?;
    }
    let layer = Vector3::from(case.build_dir);
    if !(layer.norm().is_finite() && layer.norm() > 1e-9) {
        return Err(invalid("The layer direction must not be zero"));
    }
    Ok(layer.normalize())
}

fn solve_level(
    surface: &Surface,
    mesh: &TetMesh,
    cell_mm: f64,
    case: &Case,
    layer: &Vector3<f64>,
    stability: bool,
) -> Result<(Level, Field)> {
    let q = quadratic(mesh)?;
    let filling = Filling::new(case.infill, surface, mesh);
    let n = q.nodes.len();
    let edge = |a: usize, b: usize| q.middle[&(a.min(b), a.max(b))];
    let face_edges = |f: &BoundaryFace| {
        let [a, b, c] = f.nodes;
        [edge(a, b), edge(b, c), edge(c, a)]
    };
    let mut fixed = vec![false; n];
    for f in mesh.boundary.iter().filter(|f| case.fixed_groups.contains(&f.group)) {
        for v in f.nodes.into_iter().chain(face_edges(f)) {
            fixed[v] = true;
        }
    }
    if !fixed.contains(&true) {
        return Err(invalid("The fixed face is smaller than a cell of the mesh; reduce the cell size"));
    }
    let area = |f: &BoundaryFace| {
        let [a, b, c] = f.nodes.map(|v| Vector3::from(q.nodes[v]));
        (b - a).cross(&(c - a)).norm() / 2.
    };
    let mut force = vec![0.; 3 * n];
    let mut applied = Vector3::zeros();
    for load in &case.loads {
        let faces = || mesh.boundary.iter().filter(|f| f.group == load.group);
        let total: f64 = faces().map(area).sum();
        if total.is_nan() || total <= 0. {
            return Err(invalid("The loaded face is smaller than a cell of the mesh; reduce the cell size"));
        }
        for f in faces() {
            // An even pressure on a quadratic triangle acts on the middles of its edges.
            let share = area(f) / total / 3.;
            for v in face_edges(f) {
                for k in 0..3 {
                    force[3 * v + k] += share * load.force_n[k];
                }
            }
        }
        applied += Vector3::from(load.force_n);
    }

    let d = case.material.stiffness()?;
    let mut k = BlockCsr::new(n, &q.elements);
    for (e, t) in q.elements.iter().enumerate() {
        let (g, volume) = volume_gradients(&q.nodes, t)?;
        let mut ke = SMatrix::<f64, 30, 30>::zeros();
        for (l, share, stiffness) in filling.points(e) {
            let b = strain(&g, l);
            ke += b.transpose() * (d * b) * (volume * share * stiffness);
        }
        for (a, &row) in t.iter().enumerate() {
            for (c, &col) in t.iter().enumerate() {
                k.add(row, col, |i, j| ke[(3 * a + i, 3 * c + j)]);
            }
        }
    }
    let solver = Solver::new(&k, &fixed, &q.middles);
    let u = solver.solve(&force, 1e-10)?;
    let mut ku = vec![0.; 3 * n];
    k.mul(&u, &mut ku);
    let mut reaction = Vector3::zeros();
    for i in (0..n).filter(|&i| fixed[i]) {
        reaction += Vector3::from_fn(|c, _| ku[3 * i + c] - force[3 * i + c]);
    }

    // Stress at the corners, averaged over the elements that share them.
    let corners = mesh.nodes_mm.len();
    let mut stress = vec![[0.; 6]; corners];
    let mut weight = vec![0.; corners];
    for t in &q.elements {
        let (g, volume) = volume_gradients(&q.nodes, t)?;
        let ue = SMatrix::<f64, 30, 1>::from_fn(|i, _| u[3 * t[i / 3] + i % 3]);
        for corner in 0..4 {
            let l = std::array::from_fn(|i| if i == corner { 1. } else { 0. });
            let s = d * (strain(&g, l) * ue);
            for (sum, value) in stress[t[corner]].iter_mut().zip(s.iter()) {
                *sum += value * volume;
            }
            weight[t[corner]] += volume;
        }
    }
    let mut uses = vec![0.; corners];
    let mut worst = (0usize, 0., Mode::Tension);
    let mut max_von_mises_mpa = 0f64;
    for i in (0..corners).filter(|&i| weight[i] > 0.) {
        let s = stress[i].map(|x| x / weight[i]);
        let (share, mode) = material_use(&s, &case.limits, layer);
        let share = share * filling.use_ratio(i);
        uses[i] = share;
        max_von_mises_mpa = max_von_mises_mpa.max(von_mises(&s));
        if share > worst.1 {
            worst = (i, share, mode);
        }
    }
    let buckling = if stability { Some(buckling::buckling(&q, &filling, &solver, &fixed, &u, &d, worst.1)?) } else { None };
    let moved = |i: usize| [u[3 * i], u[3 * i + 1], u[3 * i + 2]];
    let max_displacement_mm = (0..n).map(|i| Vector3::from(moved(i)).norm()).fold(0., f64::max);
    if !(max_displacement_mm.is_finite() && worst.1.is_finite()) {
        return Err(Error::new("SOLID_STRENGTH_NUMERIC_RANGE", "The solution is not finite"));
    }

    let mut field = Field::default();
    let mut place = HashMap::new();
    for f in &mesh.boundary {
        field.triangles.push(f.nodes.map(|v| {
            *place.entry(v).or_insert_with(|| {
                field.vertices_mm.push(mesh.nodes_mm[v]);
                field.displacements_mm.push(moved(v));
                field.material_use.push(uses[v]);
                field.vertices_mm.len() - 1
            })
        }));
    }
    let (mut mesh_volume_mm3, mut plastic_volume_mm3) = (0., 0.);
    for (e, t) in mesh.tets.iter().enumerate() {
        let [a, b, c, d] = t.map(|v| mesh.nodes_mm[v]);
        let volume = crate::solid_mesh::tet_volume(a, b, c, d);
        mesh_volume_mm3 += volume;
        plastic_volume_mm3 += volume * filling.plastic(e);
    }
    let level = Level {
        cell_mm,
        elements: q.elements.len(),
        nodes: n,
        max_displacement_mm,
        max_use: worst.1,
        max_von_mises_mpa,
        mode: worst.2,
        critical_mm: mesh.nodes_mm[worst.0],
        critical_inside: filling.inside(worst.0),
        mesh_volume_mm3,
        plastic_volume_mm3,
        balance_error: (reaction + applied).norm() / applied.norm().max(f64::MIN_POSITIVE),
        buckling,
    };
    Ok((level, field))
}

/// Solves the case on a mesh with cells of `cell_mm` and on a coarser one
/// (cells 1.5 times as large), so that the change shows the error of the mesh.
pub fn study(surface: &Surface, case: &Case, cell_mm: f64) -> Result<Study> {
    let layer = check(case)?;
    let mut levels = Vec::new();
    let mut field = Field::default();
    // Folding is a smooth shape of the whole body, which the coarse mesh follows.
    for (size, stability) in [(cell_mm * 1.5, true), (cell_mm, false)] {
        let options = MeshOptions { target_size_mm: size, ..MeshOptions::default() };
        let mesh = mesh_surface(surface, options)?.mesh;
        let (level, values) = solve_level(surface, &mesh, size, case, &layer, stability)?;
        levels.push(level);
        field = values;
    }
    let change = |value: fn(&Level) -> f64| {
        let (coarse, fine) = (value(&levels[0]), value(&levels[1]));
        if fine == 0. { 0. } else { (fine - coarse).abs() / fine }
    };
    Ok(Study {
        displacement_change: change(|l| l.max_displacement_mm),
        use_change: change(|l| l.max_use),
        body_volume_mm3: surface.volume(),
        buckling: levels[0].buckling.unwrap_or(Buckling { factor: None, settled: false }),
        levels,
        field,
    })
}

#[cfg(test)]
#[path = "tests/solid_strength.rs"]
mod tests;
