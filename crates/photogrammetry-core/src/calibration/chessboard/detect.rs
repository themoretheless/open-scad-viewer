//! Inner corners of a printed chessboard in a photo.
//!
//! Between four squares the brightness has a saddle. The saddles are placed to a
//! fraction of a pixel by the edges that meet there, then joined into a grid by
//! stepping from corner to corner. A photo counts only with the whole grid.
use super::ChessboardPattern;
use crate::Image;

type P2 = [f64; 2];

/// Corners farther than this part of a step from their expected place are not
/// joined; perspective and distortion change the step by less between squares.
const REACH: f64 = 0.3;

struct Gray {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl Gray {
    /// Smoothed over about a pixel in each direction, `passes` times.
    fn new(image: &Image, passes: usize) -> Self {
        let (width, height) = (image.width, image.height);
        let mut values = image.gray();
        let mut next = values.clone();
        for _ in 0..passes {
            for y in 0..height {
                let row = &values[y * width..(y + 1) * width];
                for x in 0..width {
                    let (a, b) = (row[x.saturating_sub(1)], row[(x + 1).min(width - 1)]);
                    next[y * width + x] = (a + 2. * row[x] + b) / 4.;
                }
            }
            for y in 0..height {
                let (a, b) = (y.saturating_sub(1), (y + 1).min(height - 1));
                for x in 0..width {
                    values[y * width + x] =
                        (next[a * width + x] + 2. * next[y * width + x] + next[b * width + x]) / 4.;
                }
            }
        }
        Self {
            width,
            height,
            values,
        }
    }

    fn at(&self, x: usize, y: usize) -> f64 {
        f64::from(self.values[y * self.width + x])
    }

    fn slope(&self, x: usize, y: usize) -> P2 {
        [
            (self.at(x + 1, y) - self.at(x - 1, y)) / 2.,
            (self.at(x, y + 1) - self.at(x, y - 1)) / 2.,
        ]
    }

    /// Strength of the saddle at a pixel, not positive elsewhere.
    fn saddle(&self, x: usize, y: usize) -> f64 {
        let c = 2. * self.at(x, y);
        let xx = self.at(x + 1, y) + self.at(x - 1, y) - c;
        let yy = self.at(x, y + 1) + self.at(x, y - 1) - c;
        let xy = (self.at(x + 1, y + 1) + self.at(x - 1, y - 1)
            - self.at(x + 1, y - 1)
            - self.at(x - 1, y + 1))
            / 4.;
        xy * xy - xx * yy
    }

    /// Square of the brightness range around a pixel, so that a shaded part of
    /// the board weighs as much as a bright one. Noise alone has no contrast.
    fn contrast(&self, x: usize, y: usize, radius: usize) -> f64 {
        let (low, high) = (y - radius..=y + radius)
            .flat_map(|v| (x - radius..=x + radius).map(move |u| self.at(u, v)))
            .fold((f64::INFINITY, 0_f64), |(a, b), g| (a.min(g), b.max(g)));
        (high - low).max(0.08).powi(2)
    }

    /// The point where the edges around `start` meet: every slope there is
    /// square to the line from the point.
    fn meeting(&self, start: P2, radius: usize) -> Option<P2> {
        let mut p = start;
        for _ in 0..20 {
            let (cx, cy) = (p[0].round(), p[1].round());
            let r = radius as f64 + 1.;
            if cx < r + 1. || cy < r + 1. || cx + r + 1. >= self.width as f64 {
                return None;
            }
            if cy + r + 1. >= self.height as f64 {
                return None;
            }
            let (cx, cy) = (cx as usize, cy as usize);
            let (mut a, mut b, mut c, mut u, mut v) = (0., 0., 0., 0., 0.);
            for y in cy - radius..=cy + radius {
                for x in cx - radius..=cx + radius {
                    let [gx, gy] = self.slope(x, y);
                    let (dx, dy) = (x as f64 - p[0], y as f64 - p[1]);
                    let w = (-(dx * dx + dy * dy) / (radius * radius) as f64).exp();
                    let along = gx * x as f64 + gy * y as f64;
                    a += w * gx * gx;
                    b += w * gx * gy;
                    c += w * gy * gy;
                    u += w * gx * along;
                    v += w * gy * along;
                }
            }
            let determinant = a * c - b * b;
            if determinant <= 1e-3 * (a + c) * (a + c) {
                return None;
            }
            let next = [(c * u - b * v) / determinant, (a * v - b * u) / determinant];
            if (next[0] - start[0]).hypot(next[1] - start[1]) > radius as f64 {
                return None;
            }
            let step = (next[0] - p[0]).hypot(next[1] - p[1]);
            p = next;
            if step < 1e-4 {
                break;
            }
        }
        Some(p)
    }
}

/// Strongest saddles of the photo, placed between the pixels, with their strength.
fn saddles(gray: &Gray, radius: usize, limit: usize) -> Vec<(f64, P2)> {
    let (width, height) = (gray.width, gray.height);
    let margin = radius + 2;
    if width <= 2 * margin || height <= 2 * margin {
        return Vec::new();
    }
    let mut response = vec![0.; width * height];
    for y in margin..height - margin {
        for x in margin..width - margin {
            response[y * width + x] = gray.saddle(x, y);
        }
    }
    let mut peaks = Vec::new();
    for y in margin..height - margin {
        for x in margin..width - margin {
            let value = response[y * width + x];
            let highest = value > 1e-7
                && (y - radius..=y + radius).all(|v| {
                    (x - radius..=x + radius).all(|u| {
                        let other = response[v * width + u];
                        // Equal neighbours keep the first of them.
                        other < value || (other == value && (v, u) >= (y, x))
                    })
                });
            if highest {
                peaks.push((value / gray.contrast(x, y, radius), [x as f64, y as f64]));
            }
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
    peaks.truncate(limit);
    let mut found: Vec<(f64, P2)> = Vec::with_capacity(peaks.len());
    for (value, peak) in peaks {
        if let Some(p) = gray.meeting(peak, radius)
            && found
                .iter()
                .all(|(_, q)| (p[0] - q[0]).hypot(p[1] - q[1]) > radius as f64 / 2.)
        {
            found.push((value, p));
        }
    }
    found
}

struct Grid<'a> {
    corners: &'a [P2],
    used: Vec<bool>,
    cells: std::collections::BTreeMap<(i32, i32), usize>,
}

impl Grid<'_> {
    fn place(&self, cell: (i32, i32)) -> Option<P2> {
        self.cells.get(&cell).map(|&i| self.corners[i])
    }

    /// Where the corner of an empty cell should lie, and the step towards it.
    fn expected(&self, (i, j): (i32, i32)) -> Option<(P2, f64)> {
        let mut best: Option<(P2, f64)> = None;
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let Some(near) = self.place((i + di, j + dj)) else {
                continue;
            };
            // Straight on along the line, or along the neighbouring line.
            let step = self
                .place((i + 2 * di, j + 2 * dj))
                .map(|far| [near[0] - far[0], near[1] - far[1]])
                .or_else(|| {
                    [(dj, di), (-dj, -di)].into_iter().find_map(|(si, sj)| {
                        let side = self.place((i + si, j + sj))?;
                        let corner = self.place((i + si + di, j + sj + dj))?;
                        Some([side[0] - corner[0], side[1] - corner[1]])
                    })
                });
            let Some(step) = step else { continue };
            let length = step[0].hypot(step[1]);
            let guess = ([near[0] + step[0], near[1] + step[1]], length);
            if best.as_ref().is_none_or(|b| length < b.1) {
                best = Some(guess);
            }
        }
        best
    }

    fn grow(&mut self, limit: usize) {
        loop {
            let mut empty: Vec<_> = self
                .cells
                .keys()
                .flat_map(|&(i, j)| [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)])
                .filter(|cell| !self.cells.contains_key(cell))
                .collect();
            empty.sort_unstable();
            empty.dedup();
            let mut grown = false;
            for cell in empty {
                let Some((guess, step)) = self.expected(cell) else {
                    continue;
                };
                let nearest = (0..self.corners.len())
                    .filter(|&k| !self.used[k])
                    .map(|k| {
                        let c = self.corners[k];
                        ((c[0] - guess[0]).hypot(c[1] - guess[1]), k)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((distance, k)) = nearest
                    && distance <= REACH * step
                {
                    self.used[k] = true;
                    self.cells.insert(cell, k);
                    grown = true;
                }
            }
            if !grown || self.cells.len() > limit {
                return;
            }
        }
    }

    /// The corners row by row when they fill exactly the pattern.
    fn rows(&self, pattern: &ChessboardPattern) -> Option<Vec<P2>> {
        let (columns, rows) = (pattern.columns, pattern.rows);
        if self.cells.len() != columns * rows {
            return None;
        }
        let low = |f: fn(&(i32, i32)) -> i32| self.cells.keys().map(f).min();
        let (i0, j0) = (low(|c| c.0)?, low(|c| c.1)?);
        let read = |turned: bool| {
            (0..rows as i32)
                .flat_map(|r| (0..columns as i32).map(move |c| (r, c)))
                .map(|(r, c)| {
                    self.place(if turned {
                        (i0 + r, j0 + c)
                    } else {
                        (i0 + c, j0 + r)
                    })
                })
                .collect::<Option<Vec<_>>>()
        };
        read(false).or_else(|| read(true))
    }
}

/// Join the corners into the pattern, starting from any of them.
fn join(corners: &[P2], pattern: &ChessboardPattern) -> Option<Vec<P2>> {
    let count = pattern.columns * pattern.rows;
    if corners.len() < count {
        return None;
    }
    let middle: P2 =
        [0, 1].map(|k| corners.iter().map(|c| c[k]).sum::<f64>() / corners.len() as f64);
    let from = |p: P2| {
        let mut order: Vec<_> = (0..corners.len())
            .map(|k| ((corners[k][0] - p[0]).hypot(corners[k][1] - p[1]), k))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        order
    };
    for (_, seed) in from(middle).into_iter().take(24) {
        let start = corners[seed];
        // Four neighbours along the lines are among the nearest eight.
        let near: Vec<usize> = from(start)
            .into_iter()
            .skip(1)
            .take(8)
            .map(|n| n.1)
            .collect();
        for (n, &a) in near.iter().enumerate() {
            for &b in &near[n + 1..] {
                let [u, v] = [a, b].map(|k| [corners[k][0] - start[0], corners[k][1] - start[1]]);
                let area = (u[0] * v[1] - u[1] * v[0]).abs();
                if area < 0.25 * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
                    continue;
                }
                let mut grid = Grid {
                    corners,
                    used: vec![false; corners.len()],
                    cells: [((0, 0), seed), ((1, 0), a), ((0, 1), b)].into(),
                };
                for k in [seed, a, b] {
                    grid.used[k] = true;
                }
                grid.grow(count);
                if let Some(rows) = grid.rows(pattern) {
                    return Some(rows);
                }
            }
        }
    }
    None
}

/// All inner corners of the pattern row by row, or None when the photo does not
/// show the whole board. Which end comes first does not matter to a calibration.
pub fn detect_chessboard(image: &Image, pattern: &ChessboardPattern) -> Option<Vec<P2>> {
    let count = pattern.columns.checked_mul(pattern.rows)?;
    if image.validate().is_err() || pattern.columns < 3 || pattern.rows < 3 || count > 1024 {
        return None;
    }
    // A sharp small board first, then larger and softer ones.
    [(1, 4), (3, 6), (8, 10)]
        .into_iter()
        .find_map(|(passes, radius)| {
            let gray = Gray::new(image, passes);
            // Clutter around the board adds saddles of its own.
            let corners = saddles(&gray, radius, 4 * count + 100);
            let typical = corners.get(count - 1)?.0;
            // Corners of the board are about equally strong, while the outer corners
            // of its last squares have a quarter of that.
            [0.7, 0.5, 0.35].into_iter().find_map(|part| {
                let strong: Vec<P2> = corners
                    .iter()
                    .filter(|(value, _)| *value >= part * typical)
                    .map(|c| c.1)
                    .collect();
                join(&strong, pattern)
            })
        })
}
