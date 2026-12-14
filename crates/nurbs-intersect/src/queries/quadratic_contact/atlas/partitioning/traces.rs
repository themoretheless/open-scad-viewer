//! Compose the *same* unrounded parameter trace with all source charts.
//! If y=N(x)/D(x), a term h_ij x^i y^j lifts to h_ij x^i N^j D^(q-j).
//! The common positive denominator makes every outer wall a true ruled
//! interpolation of the two boundary curves. Round once per stored pole.
use super::*;
use profiles::trim;

pub(super) fn bezier(h: &[Poly], n: usize) -> Option<Curve> {
    let controls = h
        .iter()
        .map(|p| equation::bernstein(p, n))
        .collect::<Vec<_>>();
    let weights = controls.last()?;
    if !weights.iter().all(Signed::is_positive) {
        return None;
    }
    let mut w = Vec::with_capacity(n + 1);
    let mut points = Vec::with_capacity(n + 1);
    for (i, y) in weights.iter().enumerate() {
        w.push((y / &weights[0]).to_f64()?);
        points.push(
            controls[..h.len() - 1]
                .iter()
                .map(|p| (&p[i] / y).to_f64())
                .collect::<Option<Vec<_>>>()?,
        );
    }
    let curve = Curve {
        degree: n,
        knots: [vec![0.; n + 1], vec![1.; n + 1]].concat(),
        control_points: points,
        weights: w,
        periodic: false,
    };
    curve.validate().ok()?;
    Some(curve)
}

pub(super) fn degree<'a>(p: impl Iterator<Item = &'a Poly>) -> Option<usize> {
    let n = p
        .map(|p| p.iter().rposition(|x| !x.is_zero()).unwrap_or(0))
        .max()?
        .max(1);
    (n <= 25).then_some(n)
}
pub(super) fn powers(a: &Poly, n: usize) -> Vec<Poly> {
    let mut p = vec![vec![Q::one()]];
    for i in 0..n {
        p.push(product(&p[i], a));
    }
    p
}
fn line(v: &[Q; 2]) -> Poly {
    trim(vec![v[0].clone(), &v[1] - &v[0]])
}
struct Path {
    x: Poly,
    num: Poly,
    den: Poly,
    cell: usize,
}
pub(super) struct Lift<'a> {
    pub sheets: &'a [Vec<Piece>],
    pub clocks: Clocks,
    pub axis: usize,
    pub degree: [usize; 2],
    pub coord: usize,
}

impl Lift<'_> {
    fn segment(&self, p: Path, work: &mut Work) -> Option<RuledRim> {
        let y = self.axis;
        let x = 1 - y;
        let (a, b) = (self.degree[x], self.degree[y]);
        if a * (p.x.len() - 1) + b * (p.num.len().max(p.den.len()) - 1) > 36 {
            return None;
        }
        work.charge(self.sheets.len() * (a + 1) * (b + 1))?;
        let mut global = [product(&p.x, &p.den), p.num.clone(), p.den.clone()];
        if y == 0 {
            global.swap(0, 1);
        }
        let pcurves = self.clocks.lift(&global)?;
        let uv = pcurves[0].clone();
        let clock = if p.x.len() == 2 { x } else { y };
        if !uv
            .control_points
            .windows(2)
            .all(|w| w[0][clock] <= w[1][clock])
            || uv.control_points[0][clock] >= uv.control_points[uv.degree][clock]
        {
            return None;
        }
        let xs = powers(&p.x, a);
        let ns = powers(&p.num, b);
        let ds = powers(&p.den, b);
        let mut basis = Vec::new();
        for (j, n) in ns.iter().enumerate() {
            let yj = product(n, &ds[b - j]);
            for (i, xi) in xs.iter().enumerate() {
                let (u, v) = if y == 1 { (i, j) } else { (j, i) };
                basis.push((u, v, product(xi, &yj)));
            }
        }
        let apply = |g: &Grid| {
            let mut z = vec![Q::zero()];
            for &(i, j, ref row) in &basis {
                if let Some(c) = g.0.get(i).and_then(|v| v.get(j))
                    && !c.is_zero()
                {
                    z = plus(&z, &scale(row, c));
                }
            }
            trim(z)
        };
        let world = self
            .sheets
            .iter()
            .map(|s| s[p.cell].h.each_ref().map(apply))
            .collect::<Vec<_>>();
        let mut order = (0..world.len())
            .map(|i| (value(&world[i][self.coord], &Q::new(1.into(), 2.into())), i))
            .collect::<Vec<_>>();
        order.sort_unstable();
        let mut ranks = vec![0; world.len()];
        for (rank, group) in order.chunk_by(|a, b| a.0 == b.0).enumerate() {
            for &(_, i) in group {
                // A shared trim must be an identity of H, not just a
                // coincidence of rounded samples at the two ends.
                if world[i] != world[group[0].1] {
                    return None;
                }
                ranks[i] = rank;
            }
        }
        let n = degree(world.iter().flatten())?;
        let images = world
            .iter()
            .map(|h| bezier(h, n))
            .collect::<Option<Vec<_>>>()?;
        Some(RuledRim {
            uv,
            pcurves,
            images,
            ranks,
            seam: false,
            adjacent_panel: None,
        })
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Edge {
    Graph(usize, usize),
    Vertical(usize, usize),
}

fn horizontal(cell: usize, range: &[Q; 2], branch: &Branch) -> Option<Path> {
    let mut num = polynomial::on_interval(&branch.num, range);
    let mut den = polynomial::on_interval(&branch.den, range);
    if den[0].is_negative() {
        den = scale(&den, &-Q::one());
        num = scale(&num, &-Q::one());
    }
    Some(Path {
        cell,
        x: line(range),
        num,
        den,
    })
}

type Wire = Vec<(Option<Edge>, bool, RuledRim)>;
impl Lift<'_> {
    // Round common positions just once from the quadratic extension.
    // In particular, constant Z=0 must not leave a residual endpoint at
    // Z=1e-34 on the neighbouring sloped sheet.
    fn end(
        &self,
        edge: &mut RuledRim,
        last: bool,
        cell: usize,
        x: &radical::Height,
        y: &radical::Height,
        work: &mut Work,
    ) -> Option<()> {
        if x.radicand.is_zero() && y.radicand.is_zero() {
            return Some(());
        }
        work.charge(self.sheets.len() * (self.degree[0] + 1) * (self.degree[1] + 1))?;
        let mut p = [vec![x.value()], vec![y.value()], vec![Q::one()]];
        if self.axis == 0 {
            p.swap(0, 1);
        }
        let points = self.clocks.lift(&p)?;
        for (uv, h) in edge.pcurves.iter_mut().zip(points) {
            let id = if last { uv.degree } else { 0 };
            uv.control_points[id] = h.control_points[0].clone();
        }
        edge.uv = edge.pcurves[0].clone();
        for (curve, point) in
            edge.images
                .iter_mut()
                .zip(radical::images(self.sheets, cell, self.axis, x, y)?)
        {
            let id = if last { curve.degree } else { 0 };
            curve.control_points[id] = point;
        }
        Some(())
    }

    fn vertical_ranks(
        &self,
        arc: &mut RuledRim,
        cell: usize,
        x: &radical::Height,
        y: &Q,
    ) -> Option<()> {
        if x.radicand.is_zero() {
            return Some(());
        }
        let ranks = x.ranks(self.sheets, cell, self.coord, y, 1 - self.axis);
        for (i, r) in ranks.iter().enumerate() {
            if let Some(j) = ranks[..i].iter().position(|v| v == r) {
                let a = &self.sheets[i][cell].h[self.coord];
                let b = &self.sheets[j][cell].h[self.coord];
                // Equalities must hold on the entire exceptional fibre.
                // More than degree exact zeros prove the polynomial identity.
                for t in 0..=self.degree[self.axis] {
                    if x.at(a, &int(t), 1 - self.axis) != x.at(b, &int(t), 1 - self.axis) {
                        return None;
                    }
                }
                arc.images[i] = arc.images[j].clone();
            }
        }
        arc.ranks = ranks;
        Some(())
    }

    fn panel(
        &self,
        a: &columns::Arrangement,
        col: usize,
        row: usize,
        work: &mut Work,
    ) -> Option<Wire> {
        let column = &a.columns[col];
        let cell = column.cells[row];
        let mut wire = vec![];
        for k in 0..=1 {
            // Horizontal runs at lower and upper ordinates. The other
            // direction follows a common, possibly subdivided vertical.
            let id = row + k;
            let out = id == 0 || id == column.cells.len();
            let law = &column.edges[id];
            let mut edge = if law.radical.is_some() {
                radical::lift(self, cell, column, law, work)?
            } else {
                self.segment(horizontal(cell, &column.range, law)?, work)?
            };
            for (i, x) in column.ends.iter().enumerate() {
                self.end(&mut edge, i == 1, cell, x, &x.ordinate(law)?, work)?;
            }
            wire.push(((!out).then_some(Edge::Graph(col, id)), k == 1, edge));
            let side = col + 1 - k;
            let x = &column.range[1 - k];
            let exact = &column.ends[1 - k];
            let min = exact.ordinate(&column.edges[row])?.value();
            let max = exact.ordinate(&column.edges[row + 1])?.value();
            if min == max {
                continue;
            }
            let mut rim = vec![];
            let y = a.vertical[side].keys().collect::<Vec<_>>();
            for (j, pair) in y.windows(2).enumerate() {
                if pair[0] < &min || pair[1] > &max {
                    continue;
                }
                let path = Path {
                    cell,
                    x: vec![x.clone()],
                    num: line(&[pair[0].clone(), pair[1].clone()]),
                    den: vec![Q::one()],
                };
                let shared = side != 0 && side != a.columns.len();
                let mut arc = self.segment(path, work)?;
                let mid = (pair[0] + pair[1]) / int(2);
                if mid <= a.vertical[side].get(pair[0])?.hi
                    || mid >= a.vertical[side].get(pair[1])?.lo
                {
                    return None;
                }
                self.vertical_ranks(&mut arc, cell, exact, &mid)?;
                for (i, h) in pair.iter().enumerate() {
                    self.end(
                        &mut arc,
                        i == 1,
                        cell,
                        exact,
                        a.vertical[side].get(*h)?,
                        work,
                    )?;
                }
                rim.push((shared.then_some(Edge::Vertical(side, j)), k == 1, arc));
            }
            if rim.is_empty() {
                return None;
            }
            if k == 1 {
                rim.reverse();
            }
            wire.extend(rim);
        }
        if self.axis == 0 {
            wire.reverse();
            wire.iter_mut().for_each(|v| v.1 = !v.1);
        }
        Some(wire)
    }
}

pub(super) fn boundaries(
    s: &[&Surface],
    frame: &alignment::Frame,
    axis: usize,
    a: &columns::Arrangement,
    work: &mut Work,
) -> Option<RuledPartition> {
    let sheets = &frame.cells;
    let f = Lift {
        sheets,
        clocks: Clocks::new(s, &frame.maps)?,
        axis,
        degree: frame.degree,
        coord: frame.coordinate,
    };
    let mut wires = Vec::<Wire>::with_capacity(a.count);
    let mut levels = Vec::with_capacity(a.count);
    let mut pending = std::collections::BTreeMap::<Edge, (usize, usize)>::new();
    let mut seam_count = 0;
    for (i, column) in a.columns.iter().enumerate() {
        for (j, order) in column.levels.iter().enumerate() {
            let mut wire = f.panel(a, i, j, work)?;
            let idx = wires.len();
            levels.push(order.clone());
            for (node, (key, rev, rim)) in wire.iter_mut().enumerate() {
                let Some(key) = *key else {
                    continue;
                };
                if let Some((panel, prev)) = pending.remove(&key) {
                    let (_, reverse, other) = &mut wires[panel][prev];
                    if rev == reverse
                        || rim.pcurves != other.pcurves
                        || rim.images != other.images
                        || rim.ranks != other.ranks
                    {
                        return None;
                    }
                    rim.adjacent_panel = Some(panel);
                    other.adjacent_panel = Some(idx);
                    let count = 1 + *rim.ranks.iter().max()?;
                    if count < levels[idx].len().max(levels[panel].len()) {
                        rim.seam = true;
                        other.seam = true;
                        seam_count += 1;
                    }
                } else {
                    pending.insert(key, (idx, node));
                }
            }
            wires.push(wire);
        }
    }
    if !pending.is_empty() {
        return None;
    }
    let panels = wires
        .into_iter()
        .map(|wire| {
            wire.into_iter()
                .map(|(_, rev, mut rim)| {
                    if rev {
                        rim.reverse();
                    }
                    rim
                })
                .collect()
        })
        .collect();
    let mut result = RuledPartition {
        holes: vec![vec![]; levels.len()],
        footprints: a
            .columns
            .iter()
            .flat_map(|c| c.footprints.iter().cloned())
            .collect(),
        axis,
        orientation: frame.orientation,
        maps: frame.maps.clone(),
        seam_count,
        levels,
        panels,
        work: 0,
    };
    ovals::insert(&mut result, a, sheets, &f.clocks, work)?;
    if result.footprints.len() != result.levels.len() {
        return None;
    }
    result.work = work.used;
    Some(result)
}
