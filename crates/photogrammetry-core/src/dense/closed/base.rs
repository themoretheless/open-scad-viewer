//! The plane an object stands on: given, seen, or read off the open underside.
use super::{Surface, cancelled, object::root};
use crate::{Reconstruction, Result, math::*};

/// Points p with normal . p = offset; the object is where the product is larger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BasePlane {
    pub normal: V3,
    pub offset: f64,
}
impl BasePlane {
    pub fn height(&self, p: V3) -> f64 {
        dot(self.normal, p) - self.offset
    }
    pub(super) fn normalized(&self) -> Result<Self> {
        let length = norm(self.normal);
        if !length.is_finite() || !self.offset.is_finite() || length <= 1e-150 {
            return Err(crate::error("Invalid base plane"));
        }
        Ok(Self {
            normal: scale(self.normal, 1. / length),
            offset: self.offset / length,
        })
    }
}

const CANDIDATES: usize = 16;
const LAYERS: usize = 400;
/// Tolerances as shares of the size of the scene.
const FLATNESS: f64 = 0.01;
const ROUGHNESS: f64 = 0.03;
/// Shares of the total area.
const MAX_BELOW: f64 = 0.02;
const MIN_SUPPORT: f64 = 0.08;
const MIN_ABOVE: f64 = 0.01;
const CAMERAS_ABOVE: f64 = 0.8;

struct Facet {
    middle: V3,
    normal: V3,
    area: f64,
}
struct Scene {
    facets: Vec<Facet>,
    area: f64,
    size: f64,
    cameras: Vec<V3>,
}

pub(super) fn estimate(
    surface: &Surface,
    inside: &[u32],
    sparse: &Reconstruction,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<BasePlane> {
    let used: Vec<[u32; 3]> = inside
        .iter()
        .map(|&t| surface.triangles[t as usize])
        .collect();
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for &i in used.iter().flatten() {
        let p = surface.positions[i as usize];
        low = std::array::from_fn(|k| low[k].min(p[k]));
        high = std::array::from_fn(|k| high[k].max(p[k]));
    }
    let center = scale(add(low, high), 0.5);
    let size = norm(sub(high, low));
    if used.is_empty() || !size.is_finite() || size <= 0. {
        return Err(crate::error("No surface is left to find a base plane in"));
    }
    // A scene of size one around zero, whatever its unit and place.
    let place = |p: V3| scale(sub(p, center), 1. / size);
    let facets: Vec<Facet> = used
        .iter()
        .filter_map(|t| {
            let p = t.map(|i| place(surface.positions[i as usize]));
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let length = norm(n);
            (length > 1e-15).then(|| Facet {
                middle: scale(add(add(p[0], p[1]), p[2]), 1. / 3.),
                normal: scale(n, 1. / length),
                area: length * 0.5,
            })
        })
        .collect();
    let scene = Scene {
        area: facets.iter().map(|f| f.area).sum(),
        facets,
        size,
        cameras: sparse
            .cameras
            .iter()
            .flatten()
            .map(|c| place(c.center()))
            .collect(),
    };
    let found = match scene.seen_support(progress)? {
        Some(plane) => plane,
        None => scene
            .open_rim(&used, surface, &place, progress)?
            .ok_or_else(|| {
                crate::error(
                    "No base plane could be found; give the plane explicitly or close without one",
                )
            })?,
    };
    Ok(BasePlane {
        normal: found.normal,
        offset: found.offset * scene.size + dot(found.normal, center),
    })
}

impl Scene {
    fn below(&self, plane: &BasePlane, tolerance: f64) -> f64 {
        self.share(|f| plane.height(f.middle) < -tolerance)
    }
    fn share(&self, mut test: impl FnMut(&Facet) -> bool) -> f64 {
        let sum: f64 = self.facets.iter().filter(|f| test(f)).map(|f| f.area).sum();
        sum / self.area.max(1e-300)
    }
    fn cameras_above(&self, plane: &BasePlane) -> bool {
        let above = self
            .cameras
            .iter()
            .filter(|&&c| plane.height(c) > 0.)
            .count();
        above as f64 >= self.cameras.len() as f64 * CAMERAS_ABOVE
    }

    /// The largest flat piece with the rest of the scene on top of it.
    fn seen_support(
        &self,
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<Option<BasePlane>> {
        let mut best: Option<(f64, BasePlane)> = None;
        let directions = self.main_directions();
        for (i, &direction) in directions.iter().enumerate() {
            cancelled(progress, "close-base", i, directions.len())?;
            let Some((plane, roughness)) = self.fit_layer(direction) else {
                continue;
            };
            let support = self.share(|f| {
                plane.height(f.middle).abs() <= FLATNESS && dot(f.normal, plane.normal) > 0.9
            });
            // Even a thin object counts, if it stands out of the noise of the support.
            let clear = (6. * roughness).clamp(1e-6, 2. * FLATNESS);
            let above = self.share(|f| plane.height(f.middle) > clear);
            if support >= MIN_SUPPORT
                && above >= MIN_ABOVE
                && self.below(&plane, 2. * FLATNESS) <= MAX_BELOW
                && self.cameras_above(&plane)
                && best.as_ref().is_none_or(|(s, _)| support > *s)
            {
                best = Some((support, plane));
            }
        }
        Ok(best.map(|(_, plane)| plane))
    }

    /// Directions that much of the surface faces, each once: the mean normals of the best
    /// filled cells of a cube of directions, moved to the middle of their neighbourhood.
    /// A level table faces a corner of four cells, and noise spreads it over all of them.
    /// The mean of one cell is then tilted enough to fit a layer that runs through the
    /// table on one side and through the top of a flat object on the other.
    fn main_directions(&self) -> Vec<V3> {
        const SIDE: usize = 6;
        let mut cells = vec![([0.; 3], 0.); 6 * SIDE * SIDE];
        for f in &self.facets {
            let n = f.normal;
            let axis = (0..3).fold(0, |a, b| if n[b].abs() > n[a].abs() { b } else { a });
            let part = |k: usize| {
                let v = n[(axis + k) % 3] / n[axis].abs();
                (((v + 1.) * 0.5 * SIDE as f64) as usize).min(SIDE - 1)
            };
            let face = axis * 2 + usize::from(n[axis] < 0.);
            let cell = &mut cells[(face * SIDE + part(1)) * SIDE + part(2)];
            cell.0 = add(cell.0, scale(n, f.area));
            cell.1 += f.area;
        }
        cells.retain(|c| c.1 > 0.);
        cells.sort_by(|a, b| b.1.total_cmp(&a.1));
        cells.truncate(CANDIDATES);
        let mut directions: Vec<V3> = Vec::new();
        for (sum, _) in cells {
            let mut direction = sum;
            for cosine in [0.9, 0.95, 0.97, 0.97, 0.97, 0.97] {
                let length = norm(direction);
                if length <= 0. {
                    break;
                }
                let middle = scale(direction, 1. / length);
                direction = self
                    .facets
                    .iter()
                    .filter(|f| dot(f.normal, middle) > cosine)
                    .fold([0.; 3], |sum, f| add(sum, scale(f.normal, f.area)));
            }
            let length = norm(direction);
            if length > 0. {
                let direction = scale(direction, 1. / length);
                if directions.iter().all(|&d| dot(d, direction) < 1. - 1e-6) {
                    directions.push(direction);
                }
            }
        }
        directions
    }

    /// Plane of the best filled layer, and how far the surface in it strays from it.
    fn fit_layer(&self, direction: V3) -> Option<(BasePlane, f64)> {
        // Heights lie within the half diagonal, which is one half here.
        let mut layers = vec![0.; LAYERS];
        for f in self
            .facets
            .iter()
            .filter(|f| dot(f.normal, direction) > 0.9)
        {
            let at = (dot(f.middle, direction) + 0.5) * LAYERS as f64;
            layers[(at.max(0.) as usize).min(LAYERS - 1)] += f.area;
        }
        let filled = |k: usize| layers[k - 1] + layers[k] + layers[k + 1];
        let top = (1..LAYERS - 1).fold(1, |a, b| if filled(b) > filled(a) { b } else { a });
        let mut plane = BasePlane {
            normal: direction,
            offset: (top as f64 + 0.5) / LAYERS as f64 - 0.5,
        };
        let mut tolerance = 4. * FLATNESS;
        let mut roughness = tolerance;
        // The layer narrows down to the noise, or the top of a flat object in it would
        // lift the plane.
        for round in 0..16 {
            let layer: Vec<&Facet> = self
                .facets
                .iter()
                .filter(|f| {
                    plane.height(f.middle).abs() <= tolerance && dot(f.normal, plane.normal) > 0.8
                })
                .collect();
            plane = fit_plane(layer.iter().map(|f| (f.middle, f.area)), plane.normal)?;
            let (sum, area) = layer.iter().fold((0., 0.), |(sum, area), f| {
                (sum + f.area * plane.height(f.middle).powi(2), area + f.area)
            });
            roughness = (sum / area).sqrt();
            let next = tolerance
                .min((4. * FLATNESS / (round + 2) as f64).max(FLATNESS))
                .min((4. * roughness).max(1e-6));
            if round > 2 && next > 0.99 * tolerance {
                break;
            }
            tolerance = next;
        }
        Some((plane, roughness))
    }

    /// The plane through the longest flat rim that has the object on top of it.
    fn open_rim(
        &self,
        triangles: &[[u32; 3]],
        surface: &Surface,
        place: &impl Fn(V3) -> V3,
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<Option<BasePlane>> {
        cancelled(progress, "close-rim", 0, 1)?;
        let rims = rims(triangles, surface, place);
        let mut middle = [0.; 3];
        for f in &self.facets {
            middle = add(middle, scale(f.middle, f.area / self.area));
        }
        for rim in rims.iter().take(CANDIDATES) {
            let samples = rim
                .iter()
                .map(|&[a, b]| (scale(add(a, b), 0.5), norm(sub(b, a))));
            let Some(mut plane) = fit_plane(samples, [0., 0., 1.]) else {
                continue;
            };
            if plane.height(middle) < 0. {
                plane = BasePlane {
                    normal: scale(plane.normal, -1.),
                    offset: -plane.offset,
                };
            }
            let mut heights: Vec<f64> = rim.iter().map(|e| plane.height(e[0])).collect();
            let spread = heights.iter().map(|h| h * h).sum::<f64>() / heights.len() as f64;
            if spread.sqrt() > ROUGHNESS
                || self.below(&plane, ROUGHNESS) > MAX_BELOW
                || !self.cameras_above(&plane)
            {
                continue;
            }
            // The object rests on the lowest part of a ragged rim.
            heights.sort_unstable_by(f64::total_cmp);
            plane.offset += heights[heights.len() / 20];
            return Ok(Some(plane));
        }
        Ok(None)
    }
}

/// Connected sets of edges with a single triangle, the longest set first.
fn rims(triangles: &[[u32; 3]], surface: &Surface, place: &impl Fn(V3) -> V3) -> Vec<Vec<[V3; 2]>> {
    let mut edges: Vec<(u32, u32)> = triangles
        .iter()
        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
        .map(|(a, b)| (a.min(b), a.max(b)))
        .collect();
    edges.sort_unstable();
    let single: Vec<(u32, u32)> = edges
        .chunk_by(|a, b| a == b)
        .filter(|c| c.len() == 1)
        .map(|c| c[0])
        .collect();
    drop(edges);
    let mut parent: Vec<u32> = (0..surface.positions.len() as u32).collect();
    for &(a, b) in &single {
        let (a, b) = (root(&mut parent, a), root(&mut parent, b));
        parent[a.max(b) as usize] = a.min(b);
    }
    let mut rim_of = vec![u32::MAX; parent.len()];
    let mut rims: Vec<(f64, Vec<[V3; 2]>)> = Vec::new();
    for &(a, b) in &single {
        let r = root(&mut parent, a) as usize;
        if rim_of[r] == u32::MAX {
            rim_of[r] = rims.len() as u32;
            rims.push((0., Vec::new()));
        }
        let ends = [a, b].map(|i| place(surface.positions[i as usize]));
        let rim = &mut rims[rim_of[r] as usize];
        rim.0 += norm(sub(ends[1], ends[0]));
        rim.1.push(ends);
    }
    rims.sort_by(|a, b| b.0.total_cmp(&a.0));
    rims.into_iter().map(|(_, rim)| rim).collect()
}

/// Least squares plane through weighted points, its normal on the side of `toward`.
fn fit_plane(samples: impl Iterator<Item = (V3, f64)> + Clone, toward: V3) -> Option<BasePlane> {
    let (mut middle, mut weight, mut count) = ([0.; 3], 0., 0);
    for (p, w) in samples.clone() {
        middle = add(middle, scale(p, w));
        weight += w;
        count += 1;
    }
    if count < 3 || weight <= 0. {
        return None;
    }
    middle = scale(middle, 1. / weight);
    let mut spread = [[0.; 3]; 3];
    for (p, w) in samples {
        let d = sub(p, middle);
        for i in 0..3 {
            for j in 0..3 {
                spread[i][j] += w * d[i] * d[j];
            }
        }
    }
    let mut normal = flattest(spread)?;
    if dot(normal, toward) < 0. {
        normal = scale(normal, -1.);
    }
    Some(BasePlane {
        normal,
        offset: dot(normal, middle),
    })
}

/// Direction of the smallest spread, by Jacobi rotations; none if the points lie on
/// a line and every direction across it is as good.
fn flattest(mut a: [[f64; 3]; 3]) -> Option<V3> {
    let mut axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for _ in 0..12 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() <= 1e-300 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2. * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.).sqrt());
            let c = 1. / (t * t + 1.).sqrt();
            let s = t * c;
            for row in &mut a {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                (axes[p][k], axes[q][k]) = (
                    c * axes[p][k] - s * axes[q][k],
                    s * axes[p][k] + c * axes[q][k],
                );
            }
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|&i, &j| a[i][i].total_cmp(&a[j][j]));
    (a[order[1]][order[1]] > 1e-9 * a[order[2]][order[2]]).then(|| axes[order[0]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tilted_plane_is_fitted_exactly_and_a_line_is_refused() {
        let normal = scale([1., -2., 5.], 1. / 30f64.sqrt());
        let points: Vec<(V3, f64)> = (0..50)
            .map(|i| {
                let (x, y) = ((i % 7) as f64, (i * 3 % 11) as f64);
                (
                    [x, y, (2. - normal[0] * x - normal[1] * y) / normal[2]],
                    1. + x,
                )
            })
            .collect();
        let plane = fit_plane(points.iter().copied(), [0., 0., 1.]).unwrap();
        assert!(norm(sub(plane.normal, normal)) < 1e-9);
        assert!((plane.offset - 2.).abs() < 1e-9);
        let line = (0..9).map(|i| ([i as f64, 2. * i as f64, 0.], 1.));
        assert!(fit_plane(line, [0., 0., 1.]).is_none());
    }
}
