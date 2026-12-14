//! Regularized miter shells for orthogonal solids. The arrangement contains
//! every original coordinate and both offset events. No midpoint ray, rounded
//! vertex welding, or mesh classification enters the material decision.
use super::*;

const LIMIT: usize = 96;
const MAX_CROSSINGS: usize = 4_000_000;
const REFUSE: &str = "BREP_ORTHOGONAL_SHELL_UNPROVED";
const COLLAPSE: &str = "BREP_ANALYTIC_SHELL_COLLAPSE_REFUSED";
type Cell = [usize; 3];

fn invalid(message: &str) -> Error {
    Error::new(REFUSE, message)
}
fn resource() -> Error {
    Error::new(
        "BREP_RESOURCE_LIMIT",
        "Orthogonal offset arrangement exceeds its work bound",
    )
}

struct Cuts {
    points: Vec<f64>,
    // Index of the shifted plane at every source event (minus, plus).
    shifted: Vec<[usize; 2]>,
    // Openings retain their source plane. Two opposite uses at the same
    // coordinate need not have the same opening policy.
    open: Vec<[Option<bool>; 2]>,
}

fn sum(a: f64, b: f64) -> (f64, f64) {
    let c = a + b;
    let t = c - a;
    (c, (a - (c - t)) + (b - t))
}

impl Cuts {
    fn new(model: &Model, axis: usize, t: f64) -> Result<Self> {
        let mut source: Vec<_> = model.vertices.iter().map(|v| v.point[axis]).collect();
        source.sort_by(f64::total_cmp);
        source.dedup();
        if source.len() < 2 {
            return Err(invalid("A shell requires three nonzero extents"));
        }
        if source.len() > LIMIT {
            return Err(resource());
        }
        let mut events = Vec::new();
        for &p in &source {
            for d in [-t, 0., t] {
                let (x, loss) = sum(p, d);
                if !x.is_finite() || !loss.is_finite() || loss.abs() > model.tolerance_mm / 8. {
                    return Err(invalid("Offset support exceeds the rounding allowance"));
                }
                events.push((x, loss));
            }
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        events.dedup();
        if events.len() > LIMIT {
            return Err(resource());
        }
        if events
            .windows(2)
            .any(|d| d[1].0 - d[0].0 <= 8. * model.tolerance_mm)
        {
            return Err(invalid(
                "Distinct offset support events are inside the sewing tolerance",
            ));
        }
        let mut cuts = Self {
            shifted: vec![[usize::MAX; 2]; events.len()],
            open: vec![[None; 2]; events.len()],
            points: events.into_iter().map(|(x, _)| x).collect(),
        };
        for x in source {
            let i = cuts.index(x)?;
            cuts.shifted[i] = [cuts.index(x - t)?, cuts.index(x + t)?];
        }
        Ok(cuts)
    }

    fn index(&self, x: f64) -> Result<usize> {
        self.points
            .binary_search_by(|p| p.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Less))
            .map_err(|_| invalid("Missing input support plane"))
    }
    fn moved(&self, i: usize, high: bool, inward: bool) -> Result<usize> {
        let lock = self.open[i][usize::from(high)]
            .ok_or_else(|| invalid("Offset boundary has no source support"))?;
        if lock {
            return Ok(i);
        }
        let at = self.shifted[i][usize::from(high != inward)];
        if at == usize::MAX {
            return Err(invalid("No offset event for a generated boundary"));
        }
        Ok(at)
    }
}

struct Arrangement {
    cuts: [Cuts; 3],
    dims: Cell,
    stride: Cell,
    cells: usize,
}

impl Arrangement {
    fn new(model: &Model, t: f64, max_cells: usize) -> Result<Self> {
        let cuts = [
            Cuts::new(model, 0, t)?,
            Cuts::new(model, 1, t)?,
            Cuts::new(model, 2, t)?,
        ];
        let dims = cuts.each_ref().map(|c| c.points.len() - 1);
        let cells = dims.iter().product();
        if cells > max_cells {
            return Err(resource());
        }
        Ok(Self {
            cuts,
            dims,
            stride: [1, dims[0], dims[0] * dims[1]],
            cells,
        })
    }

    // Scan the projected loops at the interior of each elementary strip.
    // Every perpendicular edge crosses a complete strip or none of it.
    fn add_face(
        &mut self,
        model: &Model,
        id: usize,
        events: &mut [Vec<u32>; 3],
        work: &mut usize,
    ) -> Result<usize> {
        let f = &model.faces[id];
        let plane = face_plane(model, id)?;
        let axis = (0..3)
            .find(|&a| plane.normal[a].abs() > 1. - 1e-12)
            .ok_or_else(|| invalid("Shell face requires an orthogonal plane"))?;
        let a = (axis + 1) % 3;
        let b = (axis + 2) % 3;
        let mut rows = vec![Vec::new(); self.dims[b]];
        let x = f.surface.control_points[0][0][axis];
        let level = self.cuts[axis].index(x)?;
        if level == 0
            || level >= self.dims[axis]
            || f.surface
                .control_points
                .iter()
                .flatten()
                .any(|p| p[axis] != x)
        {
            return Err(invalid("A complete surface is not on its assigned plane"));
        }
        for &wire in std::iter::once(&f.outer).chain(&f.holes) {
            for c in &model.loops[wire].coedges {
                let edge = &model.edges[c.edge];
                let [p, q] = edge.vertices.map(|i| model.vertices[i].point);
                if p[axis] != x
                    || q[axis] != x
                    || (p[a] == q[a]) == (p[b] == q[b])
                    || edge.curve.degree != 1
                    || edge.curve.control_points.len() != 2
                    || edge.curve.control_points[0] != p
                    || edge.curve.control_points[1] != q
                {
                    return Err(invalid(
                        "Orthogonal shell requires axis-aligned trimmed segments",
                    ));
                }
                if p[b] == q[b] {
                    continue;
                }
                let i = self.cuts[a].index(p[a])?;
                let j = self.cuts[b].index(p[b])?;
                let k = self.cuts[b].index(q[b])?;
                *work = work.checked_sub(j.abs_diff(k)).ok_or_else(resource)?;
                for row in &mut rows[j.min(k)..j.max(k)] {
                    row.push(i);
                }
            }
        }
        let mut tiles = 0usize;
        for (v, mut row) in rows.into_iter().enumerate() {
            row.sort_unstable();
            if row.len() % 2 != 0 || row.windows(2).any(|w| w[0] == w[1]) {
                return Err(invalid("Ambiguous projected face boundary"));
            }
            for ab in row.chunks_exact(2) {
                let origin = level * self.stride[axis] + v * self.stride[b];
                for u in ab[0]..ab[1] {
                    let slot = &mut events[axis][origin + u * self.stride[a]];
                    if *slot != 0 {
                        return Err(invalid("Overlapping trims occupy one shell tile"));
                    }
                    *slot = u32::try_from(id + 1).map_err(|_| resource())?;
                    tiles += 1;
                }
            }
        }
        if tiles == 0 {
            return Err(invalid("No area for shell face"));
        }
        Ok(axis)
    }

    fn stock(&mut self, model: &Model, open: &[usize]) -> Result<(Vec<bool>, [Vec<u32>; 3])> {
        let mut events = std::array::from_fn(|_| vec![0u32; self.cells]);
        let mut work = MAX_CROSSINGS;
        for id in 0..model.faces.len() {
            self.add_face(model, id, &mut events, &mut work)?;
        }
        let mut material = vec![false; self.cells];
        for (axis, planes) in events.iter().enumerate() {
            let a = (axis + 1) % 3;
            let b = (axis + 2) % 3;
            for v in 0..self.dims[b] {
                for u in 0..self.dims[a] {
                    let origin = u * self.stride[a] + v * self.stride[b];
                    let mut inside = false;
                    for i in 0..self.dims[axis] {
                        let k = origin + i * self.stride[axis];
                        if planes[k] != 0 {
                            let selected = open.binary_search(&(planes[k] as usize - 1)).is_ok();
                            let policy = &mut self.cuts[axis].open[i][usize::from(inside)];
                            if policy.is_some_and(|old| old != selected) {
                                return Err(invalid(
                                    "Select all coplanar parts of an oriented opening",
                                ));
                            }
                            *policy = Some(selected);
                            inside = !inside;
                        }
                        if axis == 0 {
                            material[k] = inside
                        } else if material[k] != inside {
                            return Err(invalid("Disagreement in the three shell occupancy sweeps"));
                        }
                    }
                    if inside {
                        return Err(invalid("Open boundary in shell occupancy sweep"));
                    }
                }
            }
        }
        Ok((material, events))
    }

    // For one coordinate, move endpoints of each material interval,
    // discarding collapsed spans and regularizing overlaps by set union.
    fn sweep(&self, source: &[bool], axis: usize, inward: bool) -> Result<Vec<bool>> {
        let mut out = vec![false; self.cells];
        let a = (axis + 1) % 3;
        let b = (axis + 2) % 3;
        let stride = self.stride[axis];
        let n = self.dims[axis];
        for u in 0..self.dims[a] {
            for v in 0..self.dims[b] {
                let origin = u * self.stride[a] + v * self.stride[b];
                let mut start = None;
                for i in 0..=n {
                    if i < n && source[origin + i * stride] {
                        if start.is_none() {
                            start = Some(i)
                        }
                    } else if let Some(lo) = start.take() {
                        let from = self.cuts[axis].moved(lo, false, inward)?;
                        let to = self.cuts[axis].moved(i, true, inward)?;
                        for j in from..to {
                            out[origin + j * stride] = true;
                        }
                    }
                }
            }
        }
        Ok(out)
    }
    fn offset(&self, stock: &[bool], order: Cell, inward: bool) -> Result<Vec<bool>> {
        let [a, b, c] = order;
        self.sweep(
            &self.sweep(&self.sweep(stock, a, inward)?, b, inward)?,
            c,
            inward,
        )
    }
}

pub(crate) fn shell(
    source: &Model,
    open: &[usize],
    thickness: f64,
    inward: bool,
    max_cells: usize,
) -> Result<(Model, usize)> {
    if source.bodies.len() != 1
        || open.iter().any(|&f| f >= source.faces.len())
        || open.len() == source.faces.len()
    {
        return Err(invalid(
            "A shell needs one body and at least one retained face",
        ));
    }
    let mut grid = Arrangement::new(source, thickness, max_cells)?;
    let (stock, events) = grid.stock(source, open)?;
    let displaced = grid.offset(&stock, [0, 1, 2], inward)?;
    if !displaced.iter().any(|&c| c) {
        return Err(Error::new(
            COLLAPSE,
            "Inward miter offset consumes the entire cavity",
        ));
    }
    // Uniform box erosion and dilation commute. For locked opening planes
    // explicitly prove order independence, even at shared reentrant corners.
    if !open.is_empty() {
        for order in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            if displaced != grid.offset(&stock, order, inward)? {
                return Err(invalid(
                    "Opening rim depends on the order of support offsets",
                ));
            }
        }
    }
    let mut exposed = vec![false; source.faces.len()];
    for axis in 0..3 {
        for (k, &f) in events[axis].iter().enumerate() {
            if f == 0 {
                continue;
            }
            let l = k - grid.stride[axis];
            if displaced[l] == stock[l] && displaced[k] == stock[k] {
                exposed[f as usize - 1] = true;
            }
        }
    }
    if open.iter().any(|&id| !exposed[id]) {
        return Err(Error::new(COLLAPSE, "Offset consumes an opening"));
    }
    let mut occupied = BTreeSet::new();
    for (i, (&before, &after)) in stock.iter().zip(&displaced).enumerate() {
        if before == after {
            continue;
        }
        if before != inward {
            return Err(invalid("Offset violates material containment"));
        }
        occupied.insert(std::array::from_fn(|a| (i / grid.stride[a]) % grid.dims[a]));
    }
    if occupied.is_empty() {
        return Err(invalid("The miter shell has no remaining wall"));
    }
    let points = grid.cuts.map(|c| c.points);
    let polys = super::orthogonal_boundary::polygons(&points, &occupied)?;
    let mut m = model_from_polygons(polys, source.tolerance_mm)?;
    m.inherit_topology_ids(&[source]);
    m.validate_continuous(100_000)?;
    Ok((m, grid.cells))
}
