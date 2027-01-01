//! Solids with known shape, repeatable noise and poses for the metrology tests.
use math_core::*;
use photogrammetry_core::metrology::*;
use std::f64::consts::{PI, TAU};

#[derive(Clone)]
pub struct Body {
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}
impl Body {
    pub fn mesh(&self) -> Mesh<'_> {
        Mesh {
            positions: &self.positions,
            triangles: &self.triangles,
        }
    }
    pub fn moved(&self, t: &Similarity) -> Self {
        Self {
            positions: self.positions.iter().map(|&p| t.apply(p)).collect(),
            triangles: self.triangles.clone(),
        }
    }
    /// Closed surface around the origin with the given radius per direction.
    pub fn round(rings: usize, radius: impl Fn(f64, f64) -> f64) -> Self {
        let sides = rings * 2;
        let mut positions = Vec::new();
        for j in 0..=rings {
            for i in 0..sides {
                let a = PI * j as f64 / rings as f64;
                let b = TAU * i as f64 / sides as f64;
                let r = if j % rings == 0 {
                    radius(a, 0.)
                } else {
                    radius(a, b)
                };
                positions.push([r * a.sin() * b.cos(), r * a.sin() * b.sin(), r * a.cos()]);
            }
        }
        let mut triangles = Vec::new();
        for j in 0..rings {
            for i in 0..sides {
                let at = |j: usize, i: usize| (j * sides + i % sides) as u32;
                let (a, b, c, d) = (at(j, i), at(j + 1, i), at(j + 1, i + 1), at(j, i + 1));
                if j + 1 < rings {
                    triangles.push([a, b, c]);
                }
                if j > 0 {
                    triangles.push([a, c, d]);
                }
            }
        }
        Self {
            positions,
            triangles,
        }
    }
    /// Extruded polygon, counter-clockwise, star-shaped around its first corner.
    pub fn prism(outline: &[[f64; 2]], height: f64) -> Self {
        let n = outline.len() as u32;
        let mut positions: Vec<V3> = outline.iter().map(|p| [p[0], p[1], 0.]).collect();
        positions.extend(outline.iter().map(|p| [p[0], p[1], height]));
        let mut triangles = Vec::new();
        for i in 1..n - 1 {
            triangles.push([0, i + 1, i]);
            triangles.push([n, n + i, n + i + 1]);
        }
        for i in 0..n {
            let j = (i + 1) % n;
            triangles.push([i, j, n + j]);
            triangles.push([i, n + j, n + i]);
        }
        Self {
            positions,
            triangles,
        }
    }
    pub fn bracket() -> Self {
        Self::prism(
            &[
                [0., 0.],
                [-20., 0.],
                [-20., -8.],
                [70., -8.],
                [70., 5.],
                [12., 5.],
                [12., 45.],
                [0., 45.],
            ],
            25.,
        )
    }
    pub fn cube(side: f64) -> Self {
        Self::prism(&[[0., 0.], [side, 0.], [side, side], [0., side]], side)
    }
    /// Every triangle cut into four, `times` over, with separate corners.
    pub fn refined(&self, times: usize) -> Self {
        let mut all: Vec<[V3; 3]> = self
            .triangles
            .iter()
            .map(|t| t.map(|i| self.positions[i as usize]))
            .collect();
        for _ in 0..times {
            all = all
                .into_iter()
                .flat_map(|[a, b, c]| {
                    let m = |p, q| scale(add(p, q), 0.5);
                    let (d, e, f) = (m(a, b), m(b, c), m(c, a));
                    [[a, d, f], [d, b, e], [f, e, c], [d, e, f]]
                })
                .collect();
        }
        Self {
            positions: all.iter().flatten().copied().collect(),
            triangles: (0..all.len() as u32)
                .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
                .collect(),
        }
    }
    pub fn lump() -> Self {
        Self::round(40, |a, b| {
            40. + 8. * (a.sin() * b.cos())
                + 6. * a.sin().powi(2) * (2. * b + 0.4).sin()
                + 5. * a.cos().powi(3)
                + 4. * a.sin().powi(3) * (3. * b).cos()
        })
    }
}

/// Repeatable normal noise.
pub struct Noise(pub u64);
impl Noise {
    pub fn flat(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn normal(&mut self) -> f64 {
        (-2. * (1. - self.flat()).ln()).sqrt() * (TAU * self.flat()).cos()
    }
    pub fn vector(&mut self, size: f64) -> V3 {
        [0; 3].map(|_| size * self.normal())
    }
}

pub fn pose(scale: f64, turn: V3, translation: V3) -> Similarity {
    Similarity {
        scale,
        rotation: rotation(turn),
        translation,
    }
}

pub fn compare(a: &Body, b: &Body, options: &CompareOptions) -> SurfaceComparison {
    compare_to_reference(a.mesh(), b.mesh(), options, |_, _, _| true).unwrap()
}

/// Largest error of a pose over the corners of a body, in the target unit.
pub fn pose_error(body: &Body, found: &Similarity, truth: &Similarity) -> f64 {
    body.positions
        .iter()
        .map(|&p| norm(sub(found.apply(p), truth.apply(p))))
        .fold(0., f64::max)
}
