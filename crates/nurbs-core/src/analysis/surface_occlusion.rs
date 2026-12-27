//! What of a rational surface stands before a place of a sheet, seen along Z.
//!
//! The surface passes over a place where the polynomials `w (x - x0)` and `w (y - y0)` vanish together. A cell of its
//! parameters is left out when some line through the place has all the controls on one side, or when all of them lie
//! behind it. Newton's method only proposes the places that remain. The signs of the controls on the sides of a small
//! window then prove that its image covers the band around the place (the theorem of Poincaré and Miranda), and the
//! controls of the depth prove that the whole window stands before it. The controls are plain numbers with a bound of
//! their errors.
use crate::{Result, check, numerics::progress::poll, surface::Surface, surface_measure::jets};

pub type Rectangle = [[f64; 2]; 2];
type Flat = [f64; 2];
/// The controls `[w (x - x0), w (y - y0), w (z - z0)]` of a cell, one row after another.
type Net = Vec<[f64; 3]>;

pub struct Answer {
    /// Whether an admitted part of the surface covers the band and stands before it.
    pub hides: bool,
    /// How many cells it took. A search that used up all of them has proved nothing.
    pub cells: usize,
}
/// One knot rectangle with its controls `[w x, w y, w z, w]`.
struct Patch {
    uv: Rectangle,
    controls: Vec<[f64; 4]>,
    error: [f64; 4],
    bounds: [Flat; 3],
}
/// A surface in the frame of the sheet: X and Y on it, Z toward the viewer.
pub struct Occluder {
    /// Rows and columns of the controls of a patch.
    size: [usize; 2],
    /// Rows and columns of the patches.
    counts: [usize; 2],
    /// Whether the last patch of an axis continues in the first one.
    closed: [bool; 2],
    patches: Vec<Patch>,
}
/// A patch as seen from a place.
struct System {
    net: Net,
    error: f64,
    /// The largest control.
    most: f64,
    weight: f64,
}
struct Cell {
    low: Flat,
    width: Flat,
    net: Net,
    error: f64,
}

impl Occluder {
    pub fn new(s: &Surface) -> Result<Self> {
        s.validate()?;
        check(s.control_points.iter().flatten().all(|p| p.len() == 3), "A surface over a sheet needs three coordinates")?;
        let spans = |degree: usize, knots: &[f64], count: usize| -> Vec<usize> {
            (degree..count).filter(|i| knots[*i] < knots[i + 1]).collect()
        };
        let [rows, columns] = [s.control_points.len(), s.control_points[0].len()];
        let [across, along] = [spans(s.degree_u, &s.knots_u, rows), spans(s.degree_v, &s.knots_v, columns)];
        check(across.len() * along.len() <= 4096, "A surface over a sheet has at most 4096 knot rectangles")?;
        let mut patches = Vec::with_capacity(across.len() * along.len());
        for &u in &across {
            for &v in &along {
                patches.push(Patch::new(s, [u, v])?);
            }
        }
        // Equal clamped ends join the last patch to the first one.
        let clamped = |knots: &[f64], degree: usize, count: usize| {
            knots[..=degree].iter().all(|k| *k == knots[degree]) && knots[count..].iter().all(|k| *k == knots[count])
        };
        let same = |a: [usize; 2], b: [usize; 2]| {
            s.control_points[a[0]][a[1]] == s.control_points[b[0]][b[1]] && s.weights[a[0]][a[1]] == s.weights[b[0]][b[1]]
        };
        let closed = [
            clamped(&s.knots_u, s.degree_u, rows) && (0..columns).all(|j| same([0, j], [rows - 1, j])),
            clamped(&s.knots_v, s.degree_v, columns) && (0..rows).all(|i| same([i, 0], [i, columns - 1])),
        ];
        Ok(Self { size: [s.degree_u + 1, s.degree_v + 1], counts: [across.len(), along.len()], closed, patches })
    }
    /// A box that holds the surface.
    pub fn bounds(&self) -> [Flat; 3] {
        std::array::from_fn(|k| {
            let all = self.patches.iter().map(|patch| patch.bounds[k]);
            all.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], [a, b]| [low.min(a), high.max(b)])
        })
    }
    /// Whether the surface stands more than `band` before a place of the sheet, over all of the square that reaches
    /// `band` beside it. `admits` tells whether a rectangle of parameters belongs to the face.
    pub fn hides(
        &self,
        at: [f64; 3],
        band: f64,
        max_cells: usize,
        mut admits: impl FnMut(Rectangle) -> Result<bool>,
    ) -> Result<Answer> {
        check(at.iter().all(|x| x.is_finite()) && band > 0. && band.is_finite(), "Invalid place of a sheet")?;
        let at = [at[0], at[1], (at[2] + band).next_up()];
        let mut near: Vec<usize> = (0..self.patches.len())
            .filter(|i| {
                let [x, y, z] = self.patches[*i].bounds;
                z[1] > at[2] && x[0] <= at[0] && at[0] <= x[1] && y[0] <= at[1] && at[1] <= y[1]
            })
            .collect();
        // The nearest to the viewer is asked first.
        near.sort_by(|a, b| self.patches[*a].bounds[2][1].total_cmp(&self.patches[*b].bounds[2][1]));
        let mut answer = Answer { hides: false, cells: 0 };
        let mut stack = Vec::new();
        while let Some(patch) = near.pop() {
            let System { net, error, most, weight } = self.system(patch, at);
            stack.push(Cell { low: [0.; 2], width: [1.; 2], net, error });
            while let Some(cell) = stack.pop() {
                poll("occlusion")?;
                if answer.cells >= max_cells {
                    return Ok(answer);
                }
                answer.cells += 1;
                let behind = cell.net.iter().all(|p| p[2] <= -cell.error);
                if behind || apart(&cell.net, cell.error + 2. * f64::EPSILON * most) {
                    continue;
                }
                let Some(inverse) = straight(&cell.net, self.size) else {
                    // Where the surface turns away from the viewer no part of it covers the band.
                    if !narrow(&cell.net, 2. * weight * band) {
                        stack.extend(cell.halves(self.size, most));
                    }
                    continue;
                };
                let Some(root) = newton(&cell.net, self.size, inverse) else { continue };
                let root = [0, 1].map(|k| cell.low[k] + root[k] * cell.width[k]);
                answer.cells += 4;
                let Some(windows) = self.window(patch, root, at, band) else { continue };
                answer.hides = true;
                for window in windows {
                    answer.hides = answer.hides && admits(window)?;
                }
                if answer.hides {
                    return Ok(answer);
                }
            }
        }
        Ok(answer)
    }
    fn system(&self, patch: usize, at: [f64; 3]) -> System {
        let patch = &self.patches[patch];
        let mut system = System { net: Vec::with_capacity(patch.controls.len()), error: 0., most: 0., weight: 0. };
        for c in &patch.controls {
            let mut value = [0.; 3];
            for k in 0..3 {
                value[k] = c[k] - at[k] * c[3];
                let rounding = 2. * f64::EPSILON * (c[k].abs() + (at[k] * c[3]).abs());
                system.error = system.error.max(1.001 * (patch.error[k] + at[k].abs() * patch.error[3] + rounding));
                system.most = system.most.max(value[k].abs());
            }
            system.weight = system.weight.max(c[3] + patch.error[3]);
            system.net.push(value);
        }
        system
    }
    /// The parameters around a proposed root whose image certainly covers the band and stands before the place.
    fn window(&self, patch: usize, root: Flat, at: [f64; 3], band: f64) -> Option<Vec<Rectangle>> {
        let own = self.system(patch, at);
        let (_, slopes) = evaluate(&own.net, self.size, root);
        let inverse = invert(slopes)?;
        let reach = inverse.map(|row| row[0].abs() + row[1].abs());
        let half = reach.map(|reach| 3. * reach * (own.weight * band + own.error) + 1e-12);
        let across = self.parts(patch, 0, [root[0] - half[0], root[0] + half[0]])?;
        let along = self.parts(patch, 1, [root[1] - half[1], root[1] + half[1]])?;
        let mut windows = Vec::with_capacity(across.len() * along.len());
        for (i, &(row, u)) in across.iter().enumerate() {
            for (j, &(column, v)) in along.iter().enumerate() {
                let index = row * self.counts[1] + column;
                let mut system = self.system(index, at);
                restrict(&mut system.net, self.size, 0, u);
                restrict(&mut system.net, self.size, 1, v);
                let error = system.error + 8. * f64::EPSILON * system.most * (self.size[0] + self.size[1]) as f64;
                if system.net.iter().any(|p| p[2] <= error) {
                    return None;
                }
                // On the outer sides of the window the image lies beyond the band.
                let proved = (0..2).all(|k| {
                    let margin = 1.001 * reach[k] * (error + system.weight * band + 4. * f64::EPSILON * system.most);
                    let (lines, next, count, step) = lines(self.size, k);
                    let beyond = |start: usize, side: f64| {
                        (0..lines).all(|line| {
                            let p = &system.net[line * next + start];
                            side * (inverse[k][0] * p[0] + inverse[k][1] * p[1]) > margin
                        })
                    };
                    let (part, parts) = [(i, across.len()), (j, along.len())][k];
                    (part > 0 || beyond(0, -1.)) && (part + 1 < parts || beyond((count - 1) * step, 1.))
                });
                if !proved {
                    return None;
                }
                windows.push(self.patches[index].parameters([u, v]));
            }
        }
        Some(windows)
    }
    /// A stretch of one axis as parts of the patches it lies in: it may cross one knot, or the seam of a closed surface.
    fn parts(&self, patch: usize, axis: usize, [low, high]: Flat) -> Option<Vec<(usize, Flat)>> {
        let place = [patch / self.counts[1], patch % self.counts[1]];
        let length = |index: usize| {
            let mut at = place;
            at[axis] = index;
            let [start, end] = self.patches[at[0] * self.counts[1] + at[1]].uv[axis];
            end - start
        };
        let (index, count) = (place[axis], self.counts[axis]);
        if low < 0. {
            let before = if index > 0 { index - 1 } else { self.closed[axis].then_some(count - 1)? };
            let start = 1. + low * length(index) / length(before);
            (start > 0. && 0. < high && high < 1.).then(|| vec![(before, [start, 1.]), (index, [0., high])])
        } else if high > 1. {
            let after = if index + 1 < count { index + 1 } else { self.closed[axis].then_some(0)? };
            let end = (high - 1.) * length(index) / length(after);
            (end < 1. && low < 1.).then(|| vec![(index, [low, 1.]), (after, [0., end])])
        } else {
            Some(vec![(index, [low, high])])
        }
    }
}

impl Patch {
    fn new(s: &Surface, [u, v]: [usize; 2]) -> Result<Self> {
        let uv = [[s.knots_u[u], s.knots_u[u + 1]], [s.knots_v[v], s.knots_v[v + 1]]];
        let mut error = [0f64; 4];
        let mut controls = Vec::with_capacity((s.degree_u + 1) * (s.degree_v + 1));
        for control in jets::original_span_net(s, [u, v], uv)?.iter().flatten() {
            controls.push(control.map(|x| x.lo * 0.5 + x.hi * 0.5));
            for k in 0..4 {
                error[k] = error[k].max(((control[k].hi - control[k].lo) * 0.51).next_up());
            }
        }
        let bounds = [0, 1, 2].map(|k| {
            let points = s.control_points[u - s.degree_u..=u].iter().flat_map(|row| &row[v - s.degree_v..=v]);
            points.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], p| [low.min(p[k]), high.max(p[k])])
        });
        Ok(Self { uv, controls, error, bounds })
    }
    /// The parameters of a part of the patch, rounded outward.
    fn parameters(&self, part: Rectangle) -> Rectangle {
        [0, 1].map(|k| {
            let [low, high] = self.uv[k];
            let slack = 8. * f64::EPSILON * low.abs().max(high.abs());
            let [start, end] = part[k].map(|t| low + (high - low) * t);
            [(start - slack).max(low), (end + slack).min(high)]
        })
    }
}
impl Cell {
    /// The nearer half comes last. Every halving rounds a control as often as its axis has degrees.
    fn halves(self, size: [usize; 2], most: f64) -> [Self; 2] {
        let [across, along] = bends(&self.net, size);
        let axis = usize::from(along > across);
        let [first, second] = halve(&self.net, size, axis);
        let mut width = self.width;
        width[axis] *= 0.5;
        let mut low = self.low;
        low[axis] += width[axis];
        let error = self.error + f64::EPSILON * most * size[0].max(size[1]) as f64;
        [Self { low, width, net: second, error }, Self { low: self.low, width, net: first, error }]
    }
}

fn cross(a: &[f64], b: &[f64]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn invert([u, v]: [Flat; 2]) -> Option<[Flat; 2]> {
    let turn = cross(&u, &v);
    let inverse = [[v[1] / turn, -v[0] / turn], [-u[1] / turn, u[0] / turn]];
    inverse.iter().flatten().all(|x| x.is_finite()).then_some(inverse)
}
/// Whether some line through the place has all the controls on one side.
fn apart(net: &[[f64; 3]], error: f64) -> bool {
    // The wedge of the directions to the controls, from its clockwise end to the other one.
    let (mut from, mut to) = (&net[0], &net[0]);
    for p in &net[1..] {
        match (cross(from, p) < 0., cross(to, p) > 0.) {
            (true, true) => return false,
            (true, false) => from = p,
            (false, true) => to = p,
            (false, false) => {}
        }
    }
    let unit = |p: &[f64; 3]| {
        let size = p[0].hypot(p[1]);
        [p[0] / size, p[1] / size]
    };
    let (a, b) = (unit(from), unit(to));
    let way = if a[0] * b[0] + a[1] * b[1] >= 0. { [a[0] + b[0], a[1] + b[1]] } else { [b[1] - a[1], a[0] - b[0]] };
    let margin = (way[0].abs() + way[1].abs()) * error;
    net.iter().all(|p| way[0] * p[0] + way[1] * p[1] > margin)
}
/// Whether a net fits between two parallel lines so close to one another.
fn narrow(net: &[[f64; 3]], width: f64) -> bool {
    let from = |p: &[f64; 3]| [p[0] - net[0][0], p[1] - net[0][1]];
    let (mut along, mut size) = ([0.; 2], 0.);
    for p in net {
        let way = from(p);
        let length = way[0].hypot(way[1]);
        if length > size {
            (along, size) = (way, length);
        }
    }
    let sides = net.iter().map(|p| cross(&along, &from(p)));
    let [low, high] = sides.fold([0f64; 2], |[low, high], x| [low.min(x), high.max(x)]);
    high - low <= width * size
}
/// The inverse of the mean slopes of a net, if they tell every two places of the cell apart.
fn straight(net: &[[f64; 3]], [rows, columns]: [usize; 2]) -> Option<[Flat; 2]> {
    let mut mean = [[0.; 2]; 2];
    for k in 0..2 {
        for j in 0..columns {
            mean[0][k] += (net[(rows - 1) * columns + j][k] - net[j][k]) / columns as f64;
        }
        for i in 0..rows {
            mean[1][k] += (net[i * columns + columns - 1][k] - net[i * columns][k]) / rows as f64;
        }
    }
    let inverse = invert(mean)?;
    // Slopes in the frame where the mean ones are the unit matrix.
    let mut least = [f64::INFINITY; 2];
    let mut most = [0f64; 2];
    let mut slope = |a: &[f64; 3], b: &[f64; 3], axis: usize| {
        let step = [b[0] - a[0], b[1] - a[1]];
        let degree = ([rows, columns][axis] - 1) as f64;
        for k in 0..2 {
            let value = degree * (inverse[k][0] * step[0] + inverse[k][1] * step[1]);
            if k == axis { least[k] = least[k].min(value) } else { most[k] = most[k].max(value.abs()) }
        }
    };
    for i in 0..rows {
        for j in 0..columns {
            let p = &net[i * columns + j];
            if i + 1 < rows {
                slope(p, &net[(i + 1) * columns + j], 0);
            }
            if j + 1 < columns {
                slope(p, &net[i * columns + j + 1], 1);
            }
        }
    }
    (least[0] > most[0] && least[1] > most[1]).then_some(inverse)
}
/// The place on the sheet and both slopes there.
fn evaluate(net: &[[f64; 3]], [rows, columns]: [usize; 2], [s, t]: Flat) -> (Flat, [Flat; 2]) {
    let mut work: Vec<Flat> = net.iter().map(|p| [p[0], p[1]]).collect();
    let blend = |a: Flat, b: Flat, t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    // Along both axes down to two controls, which hold the slope.
    for i in 0..rows {
        for k in 1..columns - 1 {
            for j in 0..columns - k {
                work[i * columns + j] = blend(work[i * columns + j], work[i * columns + j + 1], t);
            }
        }
    }
    for j in 0..2 {
        for k in 1..rows - 1 {
            for i in 0..rows - k {
                work[i * columns + j] = blend(work[i * columns + j], work[(i + 1) * columns + j], s);
            }
        }
    }
    let [a, b, c, d] = [work[0], work[1], work[columns], work[columns + 1]];
    let (low, high) = (blend(a, b, t), blend(c, d, t));
    let slope = |a: Flat, b: Flat, degree: usize| [(b[0] - a[0]) * degree as f64, (b[1] - a[1]) * degree as f64];
    (blend(low, high, s), [slope(low, high, rows - 1), slope(blend(a, c, s), blend(b, d, s), columns - 1)])
}
/// Where a cell with nearly even slopes passes over the place, if it does.
fn newton(net: &[[f64; 3]], size: [usize; 2], mut inverse: [Flat; 2]) -> Option<Flat> {
    let mut place = [0.5; 2];
    for _ in 0..12 {
        let (value, slopes) = evaluate(net, size, place);
        let step = inverse.map(|row| row[0] * value[0] + row[1] * value[1]);
        for k in 0..2 {
            place[k] = (place[k] - step[k]).clamp(-0.25, 1.25);
        }
        if step.iter().all(|x| x.abs() < 1e-9) {
            break;
        }
        inverse = invert(slopes)?;
    }
    place.iter().all(|x| (-1e-6..=1. + 1e-6).contains(x)).then_some(place)
}
/// How much a halving along each axis straightens a net on the sheet: by its second slopes, or else by its extent.
fn bends(net: &[[f64; 3]], [rows, columns]: [usize; 2]) -> [(f64, f64); 2] {
    let mut bends = [(0f64, 0f64); 2];
    let [across, along] = [(rows - 1) as f64, (columns - 1) as f64];
    for i in 0..rows {
        for j in 0..columns {
            let at = i * columns + j;
            for k in 0..2 {
                let p = net[at][k];
                let axes = [(columns, rows - 1 - i, across), (1, columns - 1 - j, along)];
                for (axis, (step, room, degree)) in axes.into_iter().enumerate() {
                    if room > 0 {
                        bends[axis].1 = bends[axis].1.max((net[at + step][k] - p).abs());
                    }
                    if room > 1 {
                        let second = net[at + 2 * step][k] - 2. * net[at + step][k] + p;
                        bends[axis].0 = bends[axis].0.max(second.abs() * degree * (degree - 1.));
                    }
                }
                if i + 1 < rows && j + 1 < columns {
                    let twist = net[at + columns + 1][k] - net[at + columns][k] - net[at + 1][k] + p;
                    bends = bends.map(|(second, reach)| (second.max(twist.abs() * across * along), reach));
                }
            }
        }
    }
    bends
}
/// The lines of a net along an axis: how many, how far apart, and the controls of each with their step.
fn lines([rows, columns]: [usize; 2], axis: usize) -> (usize, usize, usize, usize) {
    if axis == 0 { (columns, 1, rows, columns) } else { (rows, columns, columns, 1) }
}
/// Both halves of a net along an axis.
fn halve(net: &[[f64; 3]], size: [usize; 2], axis: usize) -> [Net; 2] {
    let (mut low, mut high) = (net.to_vec(), net.to_vec());
    let (lines, next, count, step) = lines(size, axis);
    for line in 0..lines {
        let at = |i: usize| line * next + i * step;
        for k in 1..count {
            for i in 0..count - k {
                for c in 0..3 {
                    high[at(i)][c] = 0.5 * (high[at(i)][c] + high[at(i + 1)][c]);
                }
            }
            low[at(k)] = high[at(0)];
        }
    }
    [low, high]
}
/// Leaves of a net the part between two places of an axis.
fn restrict(net: &mut Net, size: [usize; 2], axis: usize, [from, to]: Flat) {
    let (lines, next, count, step) = lines(size, axis);
    let start = from / to;
    for line in 0..lines {
        let at = |i: usize| line * next + i * step;
        // The part before the end, and of it the part after the start.
        for k in 1..count {
            for i in (k..count).rev() {
                for c in 0..3 {
                    net[at(i)][c] = net[at(i - 1)][c] * (1. - to) + net[at(i)][c] * to;
                }
            }
        }
        for k in 1..count {
            for i in 0..count - k {
                for c in 0..3 {
                    net[at(i)][c] = net[at(i)][c] * (1. - start) + net[at(i + 1)][c] * start;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
