//! Walls and infill: a printed body is solid near its surface and cellular inside.
//!
//! The cells are smeared into a weaker material. Gibson and Ashby give an open
//! cellular solid of relative density `r` the stiffness `r²` and the strength
//! `0.3 r^1.5` of the solid. Patterns whose walls line up with the force carry
//! more, so the result is on the safe side for them. The fold of a single thin
//! wall between two cells is not covered.

use super::{EDGES, invalid};
use crate::Result;
use crate::solid_mesh::{Surface, TetMesh};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Infill {
    /// Solid material below every part of the surface, the top and bottom included.
    pub wall_mm: f64,
    /// Share of the inside filled with material, from 0.05 to 0.5.
    pub density: f64,
}

impl Infill {
    pub(super) fn check(&self) -> Result<()> {
        if !(self.wall_mm.is_finite() && self.wall_mm > 0.) {
            return Err(invalid("The wall thickness must be positive"));
        }
        // Denser cells no longer bend, and the law above would be far too weak.
        if !(0.05..=0.5).contains(&self.density) {
            return Err(invalid("The infill density must be from 0.05 to 0.5"));
        }
        Ok(())
    }
    pub(super) fn stiffness(&self) -> f64 {
        self.density.powi(2)
    }
    /// Use of the infill when the same strain uses the solid material fully.
    pub(super) fn use_ratio(&self) -> f64 {
        self.stiffness() / (0.3 * self.density.powf(1.5))
    }
}

/// Points of the eight halves-by-edge parts of an element, four in each, all of equal weight.
pub(super) fn fine_points() -> Vec<[f64; 4]> {
    let corner = |i: usize| -> [f64; 4] { std::array::from_fn(|k| if k == i { 1. } else { 0. }) };
    let [ab, bc, ac, ad, bd, cd] = EDGES.map(|(i, j)| {
        let (p, q) = (corner(i), corner(j));
        std::array::from_fn::<f64, 4, _>(|k| (p[k] + q[k]) / 2.)
    });
    let [a, b, c, d] = [0, 1, 2, 3].map(corner);
    let parts = [
        [a, ab, ac, ad],
        [ab, b, bc, bd],
        [ac, bc, c, cd],
        [ad, bd, cd, d],
        [ab, cd, ac, ad],
        [ab, cd, ad, bd],
        [ab, cd, bd, bc],
        [ab, cd, bc, ac],
    ];
    parts
        .iter()
        .flat_map(|part| {
            super::volume_points().map(|w| std::array::from_fn(|k| (0..4).map(|i| w[i] * part[i][k]).sum()))
        })
        .collect()
}

/// Material of the elements: the points to integrate at, each with its share of
/// the volume and its stiffness relative to the solid.
pub(super) struct Filling {
    parts: Option<Parts>,
}

struct Parts {
    infill: Infill,
    fine: Vec<[f64; 4]>,
    /// Which of the 32 fine points of each element lie in the walls, one bit each.
    walls: Vec<u32>,
    /// Corners in the infill.
    inside: Vec<bool>,
}

impl Parts {
    fn new(infill: Infill, surface: &Surface, mesh: &TetMesh) -> Self {
        let fine = fine_points();
        let depth: Vec<f64> = mesh.nodes_mm.iter().map(|p| length(*p, surface.closest_point(*p).0)).collect();
        let mut near = Vec::new();
        let walls = mesh
            .tets
            .iter()
            .map(|t| {
                let start = mesh.nodes_mm[t[0]];
                let reach = t.iter().map(|&v| length(start, mesh.nodes_mm[v])).fold(0., f64::max);
                if depth[t[0]] - reach >= infill.wall_mm {
                    return 0;
                }
                if depth[t[0]] + reach < infill.wall_mm {
                    return u32::MAX;
                }
                // No other triangle can be the closest one to a point of this element.
                near.clear();
                near.extend(
                    (0..surface.triangles.len())
                        .filter(|&i| surface.distance_to(start, i) <= depth[t[0]] + 2. * reach),
                );
                fine.iter().enumerate().fold(0, |bits, (point, l)| {
                    let p = std::array::from_fn(|k| (0..4).map(|i| l[i] * mesh.nodes_mm[t[i]][k]).sum());
                    let solid = near.iter().any(|&i| surface.distance_to(p, i) < infill.wall_mm);
                    bits | u32::from(solid) << point
                })
            })
            .collect();
        Self { infill, fine, walls, inside: depth.iter().map(|d| *d >= infill.wall_mm).collect() }
    }
}

fn length(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

impl Filling {
    pub(super) fn new(infill: Option<Infill>, surface: &Surface, mesh: &TetMesh) -> Self {
        Self { parts: infill.map(|infill| Parts::new(infill, surface, mesh)) }
    }
    pub(super) fn points(&self, element: usize) -> Vec<([f64; 4], f64, f64)> {
        let even = |stiffness| super::volume_points().map(|l| (l, 0.25, stiffness)).to_vec();
        let Some(parts) = &self.parts else { return even(1.) };
        let weak = parts.infill.stiffness();
        match parts.walls[element] {
            u32::MAX => even(1.),
            0 => even(weak),
            bits => {
                let share = 1. / parts.fine.len() as f64;
                let stiffness = |point: usize| if bits >> point & 1 == 1 { 1. } else { weak };
                parts.fine.iter().enumerate().map(|(point, l)| (*l, share, stiffness(point))).collect()
            }
        }
    }
    /// Share of the element's volume that is plastic.
    pub(super) fn plastic(&self, element: usize) -> f64 {
        let Some(parts) = &self.parts else { return 1. };
        let solid = f64::from(parts.walls[element].count_ones()) / 32.;
        solid + (1. - solid) * parts.infill.density
    }
    pub(super) fn inside(&self, corner: usize) -> bool {
        self.parts.as_ref().is_some_and(|parts| parts.inside[corner])
    }
    /// Factor from the use of the solid material at a corner to the use of what is there.
    pub(super) fn use_ratio(&self, corner: usize) -> f64 {
        match &self.parts {
            Some(parts) if self.inside(corner) => parts.infill.use_ratio(),
            _ => 1.,
        }
    }
}
