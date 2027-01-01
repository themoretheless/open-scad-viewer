//! Which triangles belong to the object: loose specks far from it and the support it
//! stands on are left out, because the grid is laid around everything that stays.
use super::{BasePlane, Surface, grid::Grid};
use crate::{Result, math::*};

pub(super) struct Selection {
    pub kept: Vec<u32>,
    pub grid: Grid,
    /// Height over the base plane up to which flat surface was taken for the support.
    pub layer: f64,
    pub strays: usize,
}

/// A tangent plane within 45 degrees of the base counts as flat.
const FLAT: f64 = 0.7;
/// Deviations of a measured support that its layer has to hold.
const SPREADS: f64 = 5.;
/// Share of the support near the plane that has to lie under it before its spread can
/// be read there. A plane through the middle of the support has one half.
const MIN_UNDER: f64 = 0.05;
/// Layer in grid steps if the spread is known, and if it is not.
const KNOWN_LAYER: f64 = 0.25;
const GUESSED_LAYER: f64 = 1.5;
/// A wall is dropped as well where it does not leave this share of the layer.
const BURIED: f64 = 1. / 6.;
/// Largest spread that is believed, as a share of the scene.
const MAX_SPREAD: f64 = 0.006;
const TRIALS: usize = 14;

pub(super) fn select(
    surface: &Surface,
    inside: &[u32],
    base: Option<&BasePlane>,
    cells: usize,
    stray_share: f64,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<Selection> {
    let Some(plane) = base else {
        let mut kept = inside.to_vec();
        let strays = drop_strays(surface, &mut kept, stray_share, progress)?;
        let grid = Grid::around(surface, &kept, None, cells)?;
        return Ok(Selection {
            kept,
            grid,
            layer: 0.,
            strays,
        });
    };
    let foot = Foot::new(surface, inside, plane, progress)?;
    let attempt = |layer: f64, progress: &mut _| -> Result<Option<Selection>> {
        let mut kept = foot.above(surface, inside, layer);
        if kept.is_empty() {
            return Ok(None);
        }
        let strays = drop_strays(surface, &mut kept, stray_share, progress)?;
        let grid = Grid::around(surface, &kept, Some(plane), cells)?;
        Ok(Some(Selection {
            kept,
            grid,
            layer,
            strays,
        }))
    };
    // The layer has to be at least a part of a grid step thick, while the step depends
    // on what the layer removes. A thicker layer never gives a larger step, so there is
    // a thinnest layer that fits its own step. A thicker one could swallow a flat
    // object lying on a large support.
    let mut low = foot.thickness;
    let Some(first) = attempt(low, progress)? else {
        return Err(crate::error(format!(
            "No surface is left above the base plane; everything lies within {low} of it or below"
        )));
    };
    let steps = if foot.measured {
        KNOWN_LAYER
    } else {
        GUESSED_LAYER
    };
    let fits = |s: &Selection| s.layer >= steps * s.grid.step * (1. - 1e-9);
    if fits(&first) {
        return Ok(first);
    }
    low = low.max(foot.extent * 1e-7);
    let mut next = steps * first.grid.step;
    let mut best = None;
    for trial in 0..TRIALS {
        super::cancelled(progress, "close-object", trial, TRIALS)?;
        let high = next;
        let tried = attempt(next, progress)?;
        match tried {
            Some(s) if fits(&s) => {
                let tight = steps * s.grid.step;
                best = Some(s);
                if tight > 0.98 * high {
                    break;
                }
                next = if tight > low {
                    tight
                } else {
                    (low * high).sqrt()
                };
            }
            // Too thick: nothing of the object reaches out of it.
            None => next = (low * high).sqrt(),
            // Too thin: the support is still there and keeps the grid coarse.
            Some(_) => {
                low = high;
                let Some(s) = &best else { break };
                next = (low * s.layer).sqrt();
            }
        }
        let top = best.as_ref().map_or(f64::INFINITY, |s: &Selection| s.layer);
        if low.max(next) > 0.97 * top || next <= low * 1.02 {
            break;
        }
    }
    Ok(best.unwrap_or(first))
}

/// How the surface meets the support.
struct Foot {
    /// Highest and mean height of every triangle over the plane.
    heights: Vec<[f64; 2]>,
    /// Whether a triangle lies flat, and whether the surface around it does.
    flat: Vec<[bool; 2]>,
    /// Height up to which the support reaches over the plane, as far as it was measured.
    thickness: f64,
    measured: bool,
    extent: f64,
}
impl Foot {
    fn new(
        surface: &Surface,
        inside: &[u32],
        plane: &BasePlane,
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<Self> {
        let heights: Vec<f64> = surface.positions.iter().map(|&p| plane.height(p)).collect();
        let normals = broad_normals(surface, inside, progress)?;
        let lies = |n: V3| dot(n, plane.normal) > FLAT * norm(n);
        let flat: Vec<[bool; 2]> = inside
            .iter()
            .zip(&normals)
            .map(|(&t, &broad)| {
                let p = surface.triangles[t as usize].map(|v| surface.positions[v as usize]);
                [lies(cross(sub(p[1], p[0]), sub(p[2], p[0]))), lies(broad)]
            })
            .collect();
        let (low, high) = bounds(surface, inside);
        let extent = (0..3).map(|k| high[k] - low[k]).fold(0., f64::max);
        let (thickness, measured) = thickness(surface, inside, &heights, &flat, extent);
        let heights = inside
            .iter()
            .map(|&t| {
                let h = surface.triangles[t as usize].map(|v| heights[v as usize]);
                [h[0].max(h[1]).max(h[2]), (h[0] + h[1] + h[2]) / 3.]
            })
            .collect();
        Ok(Self {
            heights,
            flat,
            thickness,
            measured,
            extent,
        })
    }

    /// Triangles over the layer, and the walls inside it that lead up to them.
    fn above(&self, surface: &Surface, inside: &[u32], layer: f64) -> Vec<u32> {
        let layer = layer.max(1e-300);
        let stays = |i: usize| {
            let ([top, mean], [lies, around]) = (self.heights[i], self.flat[i]);
            if top > layer {
                // A flat piece mostly inside is the support with one corner on a wall, or
                // with one point far off.
                mean > layer || !lies
            } else {
                // Next to a low wall the surface around the support leans too, and noise
                // turns single triangles of it, so both have to stand upright.
                !lies && !around && top > BURIED * layer
            }
        };
        let mut parent: Vec<u32> = (0..surface.positions.len() as u32).collect();
        for (i, &t) in inside.iter().enumerate() {
            if stays(i) {
                let t = surface.triangles[t as usize];
                for k in 1..3 {
                    let (a, b) = (root(&mut parent, t[0]), root(&mut parent, t[k]));
                    parent[a.max(b) as usize] = a.min(b);
                }
            }
        }
        let mut rises = vec![false; parent.len()];
        for (i, &t) in inside.iter().enumerate() {
            if self.heights[i][0] > layer && stays(i) {
                let v = surface.triangles[t as usize][0];
                rises[root(&mut parent, v) as usize] = true;
            }
        }
        inside
            .iter()
            .enumerate()
            .filter(|&(i, &t)| {
                stays(i) && {
                    let v = surface.triangles[t as usize][0];
                    rises[root(&mut parent, v) as usize]
                }
            })
            .map(|(_, &t)| t)
            .collect()
    }
}

pub(super) fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

/// Normals of the surface around each triangle, about three edges wide. Noise that
/// turns single triangles of a flat table on their side cancels in the sum, because
/// the area vectors of a sheet add up to what its rim alone decides.
fn broad_normals(
    surface: &Surface,
    inside: &[u32],
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<Vec<V3>> {
    const ROUNDS: usize = 12;
    let mut normals: Vec<V3> = inside
        .iter()
        .map(|&t| {
            let p = surface.triangles[t as usize].map(|v| surface.positions[v as usize]);
            cross(sub(p[1], p[0]), sub(p[2], p[0]))
        })
        .collect();
    let mut corners = vec![[0.; 3]; surface.positions.len()];
    for round in 0..ROUNDS {
        super::cancelled(progress, "close-object", round, ROUNDS)?;
        corners.fill([0.; 3]);
        for (&t, &n) in inside.iter().zip(&normals) {
            for v in surface.triangles[t as usize] {
                let sum = &mut corners[v as usize];
                *sum = add(*sum, n);
            }
        }
        for (&t, n) in inside.iter().zip(&mut normals) {
            let [a, b, c] = surface.triangles[t as usize].map(|v| corners[v as usize]);
            // Six triangles meet in a usual corner; this keeps the numbers in range.
            *n = scale(add(add(a, b), c), 1. / 18.);
        }
    }
    Ok(normals)
}

/// How far the noise of the support reaches over the plane. It is read from what lies
/// under the plane, because over it the object may have flat parts of its own.
fn thickness(
    surface: &Surface,
    inside: &[u32],
    heights: &[f64],
    flat: &[[bool; 2]],
    extent: f64,
) -> (f64, bool) {
    /// Deviation of one half of a normal distribution from its own mean.
    const HALF: f64 = 0.6028;
    let rounding = extent * 1e-9;
    let mut window = extent * 0.03;
    let mut thickness = 0.;
    for _ in 0..24 {
        let (mut under, mut over, mut mean, mut square) = (0., 0., 0., 0.);
        for (&t, _) in inside.iter().zip(flat).filter(|(_, flat)| flat[1]) {
            let t = surface.triangles[t as usize];
            let p = t.map(|v| surface.positions[v as usize]);
            let area = norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            for v in t {
                let depth = -heights[v as usize];
                if depth >= -rounding && depth <= window {
                    under += area;
                    mean += area * depth;
                    square += area * depth * depth;
                } else if depth < 0. && -depth <= window {
                    over += area;
                }
            }
        }
        if under <= 0. || under < MIN_UNDER * (under + over) {
            return (0., false);
        }
        mean /= under;
        let spread = (square / under - mean * mean).max(0.).sqrt() / HALF;
        // If less than one half is under the plane, that part is the narrow tail of a
        // support whose middle lies higher. Straight lines follow the normal
        // distribution well enough down to the smallest accepted share.
        let share = (under / (under + over)).min(0.5);
        let deviation = (spread / (0.62 + 0.76 * share)).min(extent * MAX_SPREAD);
        thickness = deviation * (SPREADS + 3.3 * (0.5 - share));
        let tighter = (mean + SPREADS * spread).max(rounding);
        // Things far below the plane widen the first guesses and then drop out.
        if tighter >= window * 0.99 {
            break;
        }
        window = tighter;
    }
    (thickness, true)
}

fn bounds(surface: &Surface, kept: &[u32]) -> (V3, V3) {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for &t in kept {
        for v in surface.triangles[t as usize] {
            let p = surface.positions[v as usize];
            low = std::array::from_fn(|k| low[k].min(p[k]));
            high = std::array::from_fn(|k| high[k].max(p[k]));
        }
    }
    (low, high)
}

/// Cells along the longest side of the coarse picture in which pieces are told apart.
const SIDE: usize = 64;
/// Cells visited in one round. Only many large triangles on top of each other need
/// more; the search is then given up and everything stays.
const MAX_VISITS: usize = 20_000_000;
const MAX_ROUNDS: usize = 16;

/// Leave out pieces that lie apart from the rest, cover less than `share` of what the
/// largest piece covers, and reach out of the box around the large ones. One such speck
/// would stretch the grid and leave few cells for the object. Specks inside the box do
/// no harm and may be islands of a badly matched area. Returns the number dropped.
pub(super) fn drop_strays(
    surface: &Surface,
    kept: &mut Vec<u32>,
    share: f64,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<usize> {
    let before = kept.len();
    if share <= 0. {
        return Ok(0);
    }
    for round in 0..MAX_ROUNDS {
        super::cancelled(progress, "close-strays", round, MAX_ROUNDS)?;
        // Without a stray the cells get no finer, so the next round has nothing to add.
        let Some(large) = large_pieces(surface, kept, share) else {
            break;
        };
        let (low, high) = {
            let list: Vec<u32> = kept
                .iter()
                .zip(&large)
                .filter(|(_, large)| **large)
                .map(|(&t, _)| t)
                .collect();
            bounds(surface, &list)
        };
        let count = kept.len();
        let mut flags = large.into_iter();
        kept.retain(|&t| {
            flags.next().unwrap_or(true)
                || surface.triangles[t as usize].iter().all(|&v| {
                    let p = surface.positions[v as usize];
                    (0..3).all(|k| p[k] >= low[k] && p[k] <= high[k])
                })
        });
        if kept.len() == count {
            break;
        }
    }
    Ok(before - kept.len())
}

/// For every triangle whether its piece is large; none if all are, or if the search is
/// too long.
fn large_pieces(surface: &Surface, kept: &[u32], share: f64) -> Option<Vec<bool>> {
    let (low, high) = bounds(surface, kept);
    let extent = (0..3).map(|k| high[k] - low[k]).fold(0., f64::max);
    let cell = extent / SIDE as f64;
    if !cell.is_finite() || cell <= 0. {
        return None;
    }
    let index = |p: V3| {
        (0..3).rev().fold(0, |i, k| {
            i * SIDE + (((p[k] - low[k]) / cell).max(0.) as usize).min(SIDE - 1)
        })
    };
    let mut cover = vec![0f64; SIDE * SIDE * SIDE];
    let mut touched = vec![false; cover.len()];
    let mut visits = 0usize;
    for &t in kept {
        let p = surface.triangles[t as usize].map(|v| surface.positions[v as usize]);
        let (a, b) = (sub(p[1], p[0]), sub(p[2], p[0]));
        let longest = norm(a).max(norm(b)).max(norm(sub(b, a)));
        // Points no further apart than a cell leave no gap between touched cells.
        // No side is longer than the diagonal of the box, which bounds the count.
        let n = ((longest / cell).ceil() as usize).clamp(1, 2 * SIDE);
        let points = (n + 1) * (n + 2) / 2;
        visits += points;
        if visits > MAX_VISITS {
            return None;
        }
        let part = norm(cross(a, b)) * 0.5 / (cell * cell) / points as f64;
        for i in 0..=n {
            for j in 0..=n - i {
                let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                let at = index(add(p[0], add(scale(a, u), scale(b, v))));
                cover[at] += part;
                touched[at] = true;
            }
        }
    }
    let (piece, covers) = pieces(&touched, &cover);
    let limit = covers.iter().copied().fold(0., f64::max) * share;
    if covers.iter().all(|&c| c >= limit) {
        return None;
    }
    Some(
        kept.iter()
            .map(|&t| {
                let v = surface.triangles[t as usize][0];
                covers[piece[index(surface.positions[v as usize])] as usize] >= limit
            })
            .collect(),
    )
}

/// Connected sets of touched cells and the area of each in cell faces. Patches lying
/// over each other count once, so the number of photos does not weigh.
fn pieces(touched: &[bool], cover: &[f64]) -> (Vec<u32>, Vec<f64>) {
    let mut piece = vec![u32::MAX; touched.len()];
    let mut covers = Vec::new();
    let mut stack = Vec::new();
    for start in 0..touched.len() {
        if !touched[start] || piece[start] != u32::MAX {
            continue;
        }
        let id = covers.len() as u32;
        let mut sum = 0.;
        piece[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            sum += cover[i].min(1.);
            let c = [i % SIDE, i / SIDE % SIDE, i / (SIDE * SIDE)];
            let span = |k: usize| c[k].saturating_sub(1)..=(c[k] + 1).min(SIDE - 1);
            for z in span(2) {
                for y in span(1) {
                    for x in span(0) {
                        let j = x + SIDE * (y + SIDE * z);
                        if touched[j] && piece[j] == u32::MAX {
                            piece[j] = id;
                            stack.push(j);
                        }
                    }
                }
            }
        }
        covers.push(sum);
    }
    (piece, covers)
}
