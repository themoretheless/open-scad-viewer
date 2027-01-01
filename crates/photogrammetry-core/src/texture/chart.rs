//! Charts: connected triangles of one view, laid out without overlap and packed.
//!
//! A view chart uses the undistorted photo position of each vertex, so the
//! atlas has the resolution the photo has. Triangles no photo shows are laid
//! flat along the closest coordinate axis.
use super::{
    mesh::{Mesh, NONE, flood},
    select::SMALL_REGION,
    view::View,
    wide::Wide,
    work::Work,
};
use crate::{Result, math::*};
use std::collections::BTreeMap;

/// Labels at and above this value mean "flat along an axis", not a photo.
pub(super) const AXIS: u32 = 1 << 20;
/// The same for triangles that photos show but that no single one can carry.
pub(super) const WIDE: u32 = AXIS + 8;
/// Charts shrink no further than this; then the atlas is too small.
const MIN_SCALE: f64 = 1. / 64.;

pub(super) struct Chart {
    pub label: u32,
    pub triangles: Vec<u32>,
    /// Lowest chart coordinate and extent, in chart units.
    pub low: [f64; 2],
    pub size: [f64; 2],
    /// Top left texel and size of the packed rectangle, padding included.
    pub at: [usize; 2],
    pub texels: [usize; 2],
}

/// Turns vertices into chart coordinates.
pub(super) struct Layout<'a, 'b> {
    pub mesh: &'a Mesh<'a>,
    pub views: &'a [Option<View<'b>>],
    /// Chart units per scene unit for triangles no photo shows.
    pub density: f64,
    pub wide: &'a BTreeMap<u32, Wide>,
}
impl Layout<'_, '_> {
    pub fn corners(&self, label: u32, t: usize) -> Result<[[f64; 2]; 3]> {
        let world = self.mesh.corners(t);
        if label >= AXIS {
            let (_, [i, j]) = axis_of(label);
            let wide = self.wide.get(&(t as u32)).filter(|_| label >= WIDE);
            let density = wide.map_or(self.density, |w| w.density);
            return Ok(world.map(|p| [p[i] * density, p[j] * density]));
        }
        self.views[label as usize]
            .as_ref()
            .and_then(|view| super::select::chart_points(view, world))
            .ok_or_else(|| crate::error("Texture chart lost its view"))
    }
}

/// Axis a label looks along, and the two axes of its charts.
pub(super) fn axis_of(label: u32) -> (usize, [usize; 2]) {
    let axis = ((label - AXIS) % 8) as usize / 2;
    (axis, [(axis + 1) % 3, (axis + 2) % 3])
}

/// Direction label of a triangle without a photo chart. Small unseen pieces
/// follow the calm direction of their surroundings, unless that would squeeze
/// the triangle to a line.
pub(super) fn axis_label(mesh: &Mesh, t: usize, wide: bool) -> u32 {
    let own = mesh.normal(t);
    let largest = |n: V3| (0..3).fold(0, |b, k| if n[k].abs() > n[b].abs() { k } else { b });
    let calm = mesh.calm(t);
    let axis = largest(calm);
    let (axis, sign) = if wide || own[axis].abs() < 0.2 * norm(own) {
        (largest(own), own[largest(own)])
    } else {
        (axis, calm[axis])
    };
    let base = if wide { WIDE } else { AXIS };
    base + 2 * axis as u32 + u32::from(sign < 0.)
}

/// True when the interiors overlap; shared edges and corners do not count.
fn overlap(a: &[[f64; 2]; 3], b: &[[f64; 2]; 3], slack: f64) -> bool {
    let split = |a: &[[f64; 2]; 3], b: &[[f64; 2]; 3]| {
        let area =
            (a[1][0] - a[0][0]) * (a[2][1] - a[0][1]) - (a[1][1] - a[0][1]) * (a[2][0] - a[0][0]);
        let sign = if area < 0. { -1. } else { 1. };
        (0..3).any(|i| {
            let (p, q) = (a[i], a[(i + 1) % 3]);
            let edge = [q[0] - p[0], q[1] - p[1]];
            let length = edge[0].hypot(edge[1]) * slack;
            b.iter()
                .all(|r| sign * (edge[0] * (r[1] - p[1]) - edge[1] * (r[0] - p[0])) <= length)
        })
    };
    !split(a, b) && !split(b, a)
}

/// Keep triangles that do not cover each other, in order; return the rest.
fn separate(
    triangles: &[u32],
    corners: &[[[f64; 2]; 3]],
    work: &mut Work,
) -> Result<(Vec<u32>, Vec<u32>)> {
    let (low, size) = bounds(corners);
    let extent = size[0].max(size[1]);
    let n = triangles.len();
    if n == 1 || extent <= 0. {
        return Ok((triangles.to_vec(), Vec::new()));
    }
    let side = (n as f64).sqrt().ceil().max(1.);
    let cell = (size[0] * size[1]).sqrt().max(extent / side) / side;
    let columns = (size[0] / cell) as usize + 1;
    let rows = (size[1] / cell) as usize + 1;
    let mut head = vec![NONE; columns * rows];
    let mut links: Vec<(u32, u32)> = Vec::with_capacity(n * 2);
    let (mut kept, mut rest) = (Vec::with_capacity(n), Vec::new());
    let slack = extent * 1e-9;
    for (i, c) in corners.iter().enumerate() {
        let (from, to) = bounds(std::slice::from_ref(c));
        let column = |x: f64| (((x - low[0]) / cell) as usize).min(columns - 1);
        let row = |y: f64| (((y - low[1]) / cell) as usize).min(rows - 1);
        let (x0, x1) = (column(from[0]), column(from[0] + to[0]));
        let (y0, y1) = (row(from[1]), row(from[1] + to[1]));
        let mut free = true;
        'cells: for y in y0..=y1 {
            for x in x0..=x1 {
                let mut link = head[y * columns + x];
                work.spend(1)?;
                while link != NONE {
                    let (other, next) = links[link as usize];
                    work.spend(4)?;
                    if overlap(c, &corners[other as usize], slack) {
                        free = false;
                        break 'cells;
                    }
                    link = next;
                }
            }
        }
        if !free {
            rest.push(triangles[i]);
            continue;
        }
        kept.push(triangles[i]);
        for y in y0..=y1 {
            for x in x0..=x1 {
                // Four links per triangle are normal; the cap keeps slivers
                // across a fine grid from filling the memory.
                if links.len() >= 64_000_000 {
                    return Err(crate::error(
                        "Texture chart index exceeds the limit of 64000000 links",
                    ));
                }
                links.push((i as u32, head[y * columns + x]));
                head[y * columns + x] = links.len() as u32 - 1;
            }
        }
    }
    Ok((kept, rest))
}

fn bounds(corners: &[[[f64; 2]; 3]]) -> ([f64; 2], [f64; 2]) {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for p in corners.iter().flatten() {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    (low, [high[0] - low[0], high[1] - low[1]])
}

/// Triangles pushed out of a chart: one group per connected piece, or a single
/// group when many small pieces with their padding would need more room.
fn regroup(
    rest: Vec<u32>,
    label: u32,
    neighbours: &[[u32; 3]],
    layout: &Layout,
    member: &mut [bool],
    padding: usize,
) -> Result<Vec<Vec<u32>>> {
    let room = |piece: &[u32]| -> Result<f64> {
        let corners = piece
            .iter()
            .map(|&t| layout.corners(label, t as usize))
            .collect::<Result<Vec<_>>>()?;
        let border = 1. + 2. * padding as f64;
        let (_, size) = bounds(&corners);
        Ok((size[0] + border) * (size[1] + border))
    };
    for &t in &rest {
        member[t as usize] = true;
    }
    let mut pieces = Vec::new();
    let mut total = 0.;
    for &t in &rest {
        if !member[t as usize] {
            continue;
        }
        member[t as usize] = false;
        let mut piece = vec![t];
        let mut next = 0;
        while next < piece.len() {
            for &n in &neighbours[piece[next] as usize] {
                if n != NONE && member[n as usize] {
                    member[n as usize] = false;
                    piece.push(n);
                }
            }
            next += 1;
        }
        total += room(&piece)?;
        pieces.push(piece);
    }
    if pieces.len() > 1 && room(&rest)? <= total {
        return Ok(vec![rest]);
    }
    Ok(pieces)
}

/// Split the surface into charts that do not overlap themselves. Triangles
/// without area never make a chart: those left alone are marked as parked.
pub(super) fn charts(
    label: &[u32],
    layout: &Layout,
    padding: usize,
    parked: &mut [bool],
    work: &mut Work,
) -> Result<Vec<Chart>> {
    let neighbours = &layout.mesh.neighbours;
    let empty = &layout.mesh.empty;
    let mut seen = parked.to_vec();
    let mut result = Vec::new();
    let mut member = vec![false; label.len()];
    for start in 0..label.len() {
        if seen[start] {
            continue;
        }
        let region = flood(start, neighbours, &mut seen, |t| label[t] == label[start]);
        let mut queue = vec![region];
        while let Some(region) = queue.pop() {
            work.spend(region.len() as u64 * 8)?;
            let corners = region
                .iter()
                .map(|&t| layout.corners(label[start], t as usize))
                .collect::<Result<Vec<_>>>()?;
            let (mut kept, mut rest) = separate(&region, &corners, work)?;
            let mut park = |list: &mut Vec<u32>| {
                list.retain(|&t| {
                    parked[t as usize] |= empty[t as usize];
                    !empty[t as usize]
                });
            };
            park(&mut rest);
            if kept.iter().all(|&t| empty[t as usize]) {
                park(&mut kept);
            }
            if !rest.is_empty() {
                queue.extend(regroup(
                    rest,
                    label[start],
                    neighbours,
                    layout,
                    &mut member,
                    padding,
                )?);
            }
            let corners = if kept.len() == region.len() {
                corners
            } else {
                kept.iter()
                    .map(|&t| layout.corners(label[start], t as usize))
                    .collect::<Result<Vec<_>>>()?
            };
            if kept.is_empty() {
                continue;
            }
            let (low, size) = bounds(&corners);
            result.push(Chart {
                label: label[start],
                triangles: kept,
                low,
                size,
                at: [0; 2],
                texels: [0; 2],
            });
        }
    }
    Ok(result)
}

/// Take out the charts that are mostly padding: a few triangles that cover less
/// of the photo than their padding takes in the atlas, and that touch a real
/// photo chart with a corner each. The corner can lend them its colour. With
/// `seen` false only parts no photo shows are taken.
pub(super) fn split_specks(
    charts: Vec<Chart>,
    layout: &Layout,
    padding: usize,
    seen: bool,
) -> (Vec<Chart>, Vec<Chart>) {
    let mesh = layout.mesh;
    let small = |c: &Chart| {
        let grow = match c.label {
            0..AXIS => 1.,
            AXIS..WIDE => 1. / super::UNSEEN_RESOLUTION,
            _ => return false,
        };
        (seen || c.label >= AXIS)
            && c.triangles.len() < SMALL_REGION
            && c.size[0] * c.size[1] * grow * grow < (1. + 2. * padding as f64).powi(2)
    };
    let mut beside = vec![false; mesh.surface.positions.len()];
    for c in charts.iter().filter(|c| c.label < AXIS && !small(c)) {
        for &v in c.triangles.iter().flat_map(|&t| &mesh.joined[t as usize]) {
            beside[v as usize] = true;
        }
    }
    charts.into_iter().partition(|c| {
        let touches = |&t: &u32| mesh.joined[t as usize].iter().any(|&v| beside[v as usize]);
        !(small(c) && c.triangles.iter().all(touches))
    })
}

/// Place all charts on shelves, tallest first. False when they do not fit.
fn place(charts: &mut [Chart], scale: f64, padding: usize, width: usize, height: usize) -> bool {
    for c in charts.iter_mut() {
        for k in 0..2 {
            let texels = (c.size[k] * scale).ceil();
            if texels > width.max(height) as f64 {
                return false;
            }
            // One texel more, so the last vertex still sits on a texel centre
            // or before it, and both sides get their padding.
            c.texels[k] = texels as usize + 1 + 2 * padding;
        }
    }
    let mut order: Vec<usize> = (0..charts.len()).collect();
    order.sort_by(|&a, &b| {
        let (p, q) = (&charts[a].texels, &charts[b].texels);
        q[1].cmp(&p[1]).then(q[0].cmp(&p[0])).then(a.cmp(&b))
    });
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    for i in order {
        let [w, h] = charts[i].texels;
        if x + w > width {
            y += shelf;
            x = 0;
            shelf = 0;
        }
        if w > width || y + h > height {
            return false;
        }
        charts[i].at = [x, y];
        x += w;
        shelf = shelf.max(h);
    }
    true
}

/// Smallest power-of-two atlas that holds the charts at photo resolution, or
/// the largest allowed one with every chart shrunk by the same factor.
pub(super) fn pack(
    charts: &mut [Chart],
    padding: usize,
    max_side: usize,
    work: &mut Work,
) -> Result<(usize, usize, f64)> {
    let effort = charts.len() as u64 * 8 + 1;
    let mut side = 64;
    while side <= max_side {
        for height in [side / 2, side] {
            work.spend(effort)?;
            if place(charts, 1., padding, side, height) {
                return Ok((side, height, 1.));
            }
        }
        side *= 2;
    }
    if !place(charts, MIN_SCALE, padding, max_side, max_side) {
        return Err(crate::error(format!(
            "Texture atlas of {max_side} pixels cannot hold {} charts; {}simplify the surface",
            charts.len(),
            if max_side < super::MAX_ATLAS_SIDE {
                "raise max_side or "
            } else {
                ""
            }
        )));
    }
    let (mut fits, mut fails) = (MIN_SCALE, 1f64);
    for _ in 0..16 {
        work.spend(effort)?;
        let middle = (fits * fails).sqrt();
        if place(charts, middle, padding, max_side, max_side) {
            fits = middle;
        } else {
            fails = middle;
        }
    }
    place(charts, fits, padding, max_side, max_side);
    Ok((max_side, max_side, fits))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_full_atlas_only_advises_what_still_helps() {
        let refuse = |max_side: usize, count: usize| {
            let chart = |t: usize| Chart {
                label: 0,
                triangles: vec![t as u32],
                low: [0.; 2],
                size: [1.; 2],
                at: [0; 2],
                texels: [0; 2],
            };
            let mut charts: Vec<Chart> = (0..count).map(chart).collect();
            let mut progress = |_: &str, _: usize, _: usize| true;
            let work = &mut Work::new(&mut progress);
            pack(&mut charts, 4, max_side, work).unwrap_err().message
        };
        assert!(refuse(256, 1000).contains("raise max_side or simplify"));
        let message = refuse(crate::texture::MAX_ATLAS_SIDE, 200_000);
        assert!(!message.contains("raise") && message.contains("simplify"));
    }
}
