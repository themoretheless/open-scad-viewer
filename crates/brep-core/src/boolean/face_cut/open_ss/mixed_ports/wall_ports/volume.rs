//! Outward integral of a positive rational graph clipped between two planes.
use super::*;
use nurbs_core::{
    interval_eval::Interval as I, surface::Surface, surface_injectivity::affine_graph_frame,
};

type Pole = [I; 2];
type Net = Vec<Vec<Pole>>;
fn bisect_line(mut row: Vec<Pole>) -> Result<[Vec<Pole>; 2]> {
    let mut left = vec![row[0]];
    let mut right = vec![*row.last().unwrap()];
    for n in (1..row.len()).rev() {
        for i in 0..n {
            for k in 0..2 {
                row[i][k] = row[i][k].add(row[i + 1][k])?.mul(I::point(0.5))?;
            }
        }
        left.push(row[0]);
        right.push(row[n - 1]);
    }
    right.reverse();
    Ok([left, right])
}
fn bisect(net: Net, along_u: bool) -> Result<[Net; 2]> {
    if along_u {
        let n = net.len();
        let mut parts = [vec![Vec::new(); n], vec![Vec::new(); n]];
        for j in 0..net[0].len() {
            let lines = bisect_line(net.iter().map(|r| r[j]).collect())?;
            for (rows, line) in parts.iter_mut().zip(lines) {
                for (r, p) in rows.iter_mut().zip(line) {
                    r.push(p);
                }
            }
        }
        Ok(parts)
    } else {
        let mut parts = [Vec::new(), Vec::new()];
        for row in net {
            for (rows, line) in parts.iter_mut().zip(bisect_line(row)?) {
                rows.push(line);
            }
        }
        Ok(parts)
    }
}
fn cell(net: &Net, area: I, slab: I, polynomial: bool) -> Result<(I, bool)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut sum = I::point(0.);
    for &[n, w] in net.iter().flatten() {
        let h = if polynomial { n } else { n.div(w)? };
        lo = lo.min(h.lo);
        hi = hi.max(h.hi);
        if polynomial {
            sum = sum.add(h)?;
        }
    }
    if hi <= 0. {
        return Ok((I::point(0.), true));
    }
    if lo >= slab.hi {
        return Ok((area.mul(slab)?, true));
    }
    if polynomial && lo >= 0. && hi <= slab.lo {
        return Ok((
            area.mul(sum.div(I::point((net.len() * net[0].len()) as f64))?)?,
            true,
        ));
    }
    Ok((
        area.mul(I::new(lo.max(0.).min(slab.lo), hi.max(0.).min(slab.hi))?)?,
        false,
    ))
}
fn integral(
    s: &Surface,
    height: usize,
    planes: [f64; 2],
    area: I,
    below: bool,
    error: f64,
    max_cells: usize,
) -> Result<[f64; 2]> {
    if max_cells == 0 {return Err(unproven("No integration cells left for graph interval"));}
    let [lo, hi] = planes.map(I::point);
    let slab = hi.sub(lo)?;
    let polynomial = s.weights.iter().flatten().all(|w| *w == s.weights[0][0]);
    let mut net = vec![];
    for (row, weights) in s.control_points.iter().zip(&s.weights) {
        let mut out = vec![];
        for (p, w) in row.iter().zip(weights) {
            let z = I::point(p[height]);
            let gap = if below { z.sub(lo)? } else { hi.sub(z)? };
            let w = I::point(if polynomial { 1. } else { *w });
            out.push([if polynomial { gap } else { gap.mul(w)? }, w]);
        }
        net.push(out);
    }
    let mut active = vec![(net, area)];
    let mut fixed = I::point(0.);
    let mut used = 0;
    for depth in 0..64 {
        let mut total = fixed;
        let mut pending = vec![];
        for (net, area) in active {
            used += 1;
            let (bounds, done) = cell(&net, area, slab, polynomial)?;
            total = total.add(bounds)?;
            if done {
                fixed = fixed.add(bounds)?;
            } else {
                pending.push((net, area));
            }
        }
        if total.width() <= error {
            return Ok([total.lo.max(0.), total.hi]);
        }
        if pending.is_empty() || pending.len() * 2 > max_cells - used {
            break;
        }
        active = Vec::with_capacity(pending.len() * 2);
        for (net, area) in pending {
            let half = area.mul(I::point(0.5))?;
            active.extend(bisect(net, depth % 2 == 0)?.map(|n| (n, half)));
        }
    }
    Err(unproven(
        "Clipped graph volume did not reach requested interval width",
    ))
}

#[derive(Clone, Copy, PartialEq)]
enum MaterialVolume { Intersection, SlabOutside, GraphOutside, WholeSlab }

impl MixedWallCapAssembly<'_> {
    pub fn intersection_volume_bounds(&self, error: f64, max_cells: usize) -> Result<[f64; 2]> {
        self.slab_volume_bounds(error,max_cells,MaterialVolume::Intersection)
    }

    pub fn target_difference_volume_bounds(&self, error: f64, max_cells: usize) -> Result<[f64; 2]> {
        self.slab_volume_bounds(error,max_cells,MaterialVolume::SlabOutside)
    }

    pub fn source_difference_volume_bounds(&self, error: f64, max_cells: usize) -> Result<[f64; 2]> {
        self.slab_volume_bounds(error,max_cells,MaterialVolume::GraphOutside)
    }

    pub fn combined_volume_bounds(&self, error:f64, max_cells:usize, xor:bool) -> Result<[f64;2]> {
        let graph = self.source_difference_volume_bounds(error*0.49,max_cells/2)?;
        let material = if xor {MaterialVolume::SlabOutside} else {MaterialVolume::WholeSlab};
        let slab = self.slab_volume_bounds(error*0.49,max_cells/2,material)?;
        let total=I::new(graph[0],graph[1])?.add(I::new(slab[0],slab[1])?)?;
        if total.width()>error {return Err(unproven("Combined graph volume exceeds requested width"));}
        Ok([total.lo.max(0.),total.hi])
    }

    fn slab_volume_bounds(&self, error: f64, max_cells: usize, material: MaterialVolume) -> Result<[f64; 2]> {
        if !error.is_finite() || error <= 0. || !(1..=1_000_000).contains(&max_cells) {
            return Err(invalid("Invalid clipped graph volume budget"));
        }
        let roof = self.opposite_pair.first();
        let caps = [self.primary.source().second(), self.opposite_pair.second()];
        let constant = |s: &Surface, k: usize| {
            let v = s.control_points[0][0][k];
            s.control_points
                .iter()
                .flatten()
                .all(|p| p[k] == v)
                .then_some(v)
        };
        let (height, mut planes) = (0..3)
            .find_map(|k| Some((k, [constant(caps[0], k)?, constant(caps[1], k)?])))
            .ok_or_else(|| unproven("Volume needs parallel coordinate caps"))?;
        planes.sort_by(f64::total_cmp);
        if planes[0] >= planes[1] {
            return Err(unproven("Slab thickness is not positive"));
        }
        let ij = [(height + 1) % 3, (height + 2) % 3];
        let frame = |s: &Surface| -> Result<[[f64; 2]; 2]> {
            let mut axes = ij;
            if affine_graph_frame(s, axes).is_err() {
                axes.swap(0, 1);
                affine_graph_frame(s, axes)?;
            }
            Ok(ij.map(|k| {
                let mut range = [
                    s.control_points[0][0][k],
                    s.control_points[s.degree_u][s.degree_v][k],
                ];
                range.sort_by(f64::total_cmp);
                range
            }))
        };
        let footprint = frame(roof)?;
        if frame(caps[0])? != footprint || frame(caps[1])? != footprint {
            return Err(unproven("Cap footprints differ from roof domain"));
        }
        let side = |s: &Surface| {
            ij.iter()
                .enumerate()
                .any(|(i, &k)| constant(s, k).is_some_and(|v| footprint[i].contains(&v)))
        };
        for f in &self.target_model.faces {
            if !side(&f.surface) && !caps.contains(&&f.surface) {
                return Err(unproven("Additional target face enters graph column"));
            }
        }
        let mut below = None;
        let mut back = None;
        for (id, f) in self.source_model.faces.iter().enumerate() {
            if id == self.source_face || side(&f.surface) {
                continue;
            }
            let all = || f.surface.control_points.iter().flatten();
            let low = all().all(|p| p[height] < planes[0]);
            if !low && !all().all(|p| p[height] > planes[1]) {
                return Err(unproven("Source back face enters clipped graph column"));
            }
            if material == MaterialVolume::GraphOutside {
                let z = constant(&f.surface,height).ok_or_else(||unproven("Exterior graph volume requires a parallel back plane"))?;
                if back.replace(z).is_some() || frame(&f.surface)? != footprint {
                    return Err(unproven("Exterior graph volume needs one full back plane"));
                }
            }
            if below.replace(low).is_some_and(|v| v != low) {
                return Err(unproven("Ambiguous source column orientation"));
            }
        }
        let below = below.ok_or_else(|| unproven("Graph column needs a source back face"))?;
        let [x, y] = footprint;
        let area = I::point(x[1])
            .sub(I::point(x[0]))?
            .mul(I::point(y[1]).sub(I::point(y[0]))?)?;
        if material==MaterialVolume::WholeSlab {
            let volume=area.mul(I::point(planes[1]).sub(I::point(planes[0]))?)?;
            return Ok([volume.lo,volume.hi]);
        }
        if let Some(back) = back {
            let heights = roof.control_points.iter().flatten().map(|p|p[height]);
            let bounds = heights.fold([f64::INFINITY,f64::NEG_INFINITY],|[lo,hi],z|[lo.min(z),hi.max(z)]);
            let outer = if below { [back,bounds[1]] } else { [bounds[0],back] };
            let mut total = I::point(0.);
            for interval in [[outer[0],planes[0]], [planes[1],outer[1]]] {
                if interval[0] < interval[1] {
                    let [lo,hi]=integral(roof,height,interval,area,below,error*0.49,max_cells/2)?;
                    total=total.add(I::new(lo,hi)?)?;
                }
            }
            if total.width()>error {return Err(unproven("Exterior volume exceeds requested width"));}
            return Ok([total.lo.max(0.),total.hi]);
        }
        integral(roof, height, planes, area, below != (material==MaterialVolume::SlabOutside), error, max_cells)
    }
}
