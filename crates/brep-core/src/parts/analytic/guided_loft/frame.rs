//! How sections are turned from one to the next, and how a few guides move a
//! whole section without tearing it away from where nothing is known.
use super::ease::step;
use super::{V3, cross, dot, minus, refused_with};
use nurbs_core::Result;

pub(super) type Matrix = [V3; 3];
pub(super) const UNIT: Matrix = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

pub(super) fn apply(m: &Matrix, p: V3) -> V3 {
    m.map(|row| dot(row, p))
}

/// The product with the transposed matrix.
pub(super) fn back(m: &Matrix, p: V3) -> V3 {
    std::array::from_fn(|k| (0..3).map(|i| m[i][k] * p[i]).sum())
}

pub(super) fn product(a: &Matrix, b: &Matrix) -> Matrix {
    a.map(|row| back(b, row))
}

pub(super) fn mean(points: &[V3]) -> V3 {
    std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64)
}

/// Turn about a unit axis.
pub(super) fn about(axis: V3, angle: f64) -> Matrix {
    let (s, c) = angle.sin_cos();
    std::array::from_fn(|i| {
        let once = cross(UNIT[i], axis);
        std::array::from_fn(|k| c * UNIT[i][k] + s * once[k] + (1. - c) * axis[i] * axis[k])
    })
}

/// The way from one section to the next: a turn in its own plane, then the
/// plane is tilted.
#[derive(Clone, Copy)]
pub(super) struct Turn {
    /// Normal of the first section.
    pub(super) normal: V3,
    pub(super) twist: f64,
    pub(super) axis: V3,
    pub(super) tilt: f64,
}

impl Turn {
    pub(super) fn part(&self, share: f64) -> Matrix {
        product(
            &about(self.axis, share * self.tilt),
            &about(self.normal, share * self.twist),
        )
    }

    /// Turn after which one section looks most like the next. Places of both
    /// that belong together are given.
    pub(super) fn between(one: &[V3], other: &[V3], number: usize) -> Result<Self> {
        /// Half a turn could go either way.
        const HALF: f64 = 3.;
        /// A smaller twist is used only when the outlines ask for it.
        const PLAIN: f64 = 0.5;
        let still = |normal: V3| Self {
            normal,
            twist: 0.,
            axis: normal,
            tilt: 0.,
        };
        let (from, to) = (mean(one), mean(other));
        let a: Vec<V3> = one.iter().map(|p| minus(*p, from)).collect();
        let b: Vec<V3> = other.iter().map(|p| minus(*p, to)).collect();
        let normals = [&a, &b].map(|own| {
            let mut sum = [0.; 3];
            for (i, p) in own.iter().enumerate() {
                let next = cross(*p, own[(i + 1) % own.len()]);
                for k in 0..3 {
                    sum[k] += next[k];
                }
            }
            let size = dot(sum, sum).sqrt();
            (size > 0.).then(|| sum.map(|c| c / size))
        });
        let [Some(before), Some(after)] = normals else {
            return Ok(still([0., 0., 1.]));
        };
        let across = cross(before, after);
        let sine = dot(across, across).sqrt();
        let tilt = sine.atan2(dot(before, after));
        let too_far = |what: &str, angle: f64| {
            let degrees = angle.abs().to_degrees();
            refused_with(format!(
                "Section {} is {what} by {degrees:.0} degrees against section {number}; add a section between them",
                number + 1,
            ))
        };
        if tilt > HALF {
            return Err(too_far("tilted", tilt));
        }
        let mut turn = still(before);
        if sine > 1e-12 {
            turn.tilt = tilt;
            turn.axis = across.map(|c| c / sine);
        }
        let tilted: Vec<V3> = a.iter().map(|p| apply(&turn.part(1.), *p)).collect();
        let pairs = || tilted.iter().zip(&b);
        let twist = pairs()
            .map(|(a, b)| dot(after, cross(*a, *b)))
            .sum::<f64>()
            .atan2(pairs().map(|(a, b)| dot(*a, *b)).sum());
        let twisted: Vec<V3> = (tilted.iter())
            .map(|p| apply(&about(after, twist), *p))
            .collect();
        let [plain, full] = [&tilted, &twisted].map(|own| unlike(own, &b));
        let mut left = plain;
        if twist.abs() > PLAIN || full < 0.04 * plain {
            if twist.abs() > HALF {
                return Err(too_far("turned", twist));
            }
            turn.twist = twist;
            left = full;
        }
        // Outlines that cut one straight body at a slant are not turned: seen
        // along the way they are alike as they stand.
        let way = minus(to, from);
        let size = dot(way, way).sqrt();
        if turn.tilt > 1e-9 && size > 0. {
            let way = way.map(|c| c / size);
            let flat = |own: &[V3]| -> Vec<V3> {
                (own.iter())
                    .map(|p| {
                        let deep = dot(*p, way);
                        std::array::from_fn(|k| p[k] - deep * way[k])
                    })
                    .collect()
            };
            if unlike(&flat(&a), &flat(&b)) + 1e-12 < left {
                return Ok(still(before));
            }
        }
        Ok(turn)
    }
}

/// Square of what is left between two centred outlines after scaling one.
fn unlike(a: &[V3], b: &[V3]) -> f64 {
    let sum = |a: &[V3], b: &[V3]| a.iter().zip(b).map(|(a, b)| dot(*a, *b)).sum::<f64>();
    let (aa, ab, bb) = (sum(a, a), sum(a, b), sum(b, b));
    if aa <= 0. || bb <= 0. {
        return f64::INFINITY;
    }
    (1. - ab.max(0.).powi(2) / (aa * bb)).max(0.)
}

/// How far the guides are believed for the whole section: not at all when they
/// lie close to each other, fully when they are spread around it. Given is the
/// square of their spread as a part of that of the outline.
fn believed(spread: f64) -> f64 {
    step((spread - 0.1) / 0.25)
}

/// A function of a symmetric matrix.
fn function(mut m: Matrix, f: impl Fn(f64) -> f64) -> Matrix {
    let mut axes = UNIT;
    for _ in 0..30 {
        for (i, k) in [(0, 1), (0, 2), (1, 2)] {
            if m[i][k].abs() <= 1e-300 {
                continue;
            }
            let ratio = (m[k][k] - m[i][i]) / (2. * m[i][k]);
            let t = 1_f64.copysign(ratio) / (ratio.abs() + ratio.hypot(1.));
            let c = 1. / t.hypot(1.);
            let s = t * c;
            for row in m.iter_mut().chain(&mut axes) {
                (row[i], row[k]) = (c * row[i] - s * row[k], s * row[i] + c * row[k]);
            }
            let (a, b) = (m[i], m[k]);
            m[i] = std::array::from_fn(|j| c * a[j] - s * b[j]);
            m[k] = std::array::from_fn(|j| s * a[j] + c * b[j]);
        }
    }
    let values: V3 = std::array::from_fn(|i| f(m[i][i]));
    std::array::from_fn(|i| {
        std::array::from_fn(|k| (0..3).map(|j| axes[i][j] * values[j] * axes[k][j]).sum())
    })
}

/// Mean of the products of coordinates.
fn moments(a: &[V3], b: &[V3]) -> Matrix {
    std::array::from_fn(|i| {
        std::array::from_fn(|k| {
            a.iter().zip(b).map(|(a, b)| a[i] * b[k]).sum::<f64>() / a.len() as f64
        })
    })
}

/// Map that moves a section with its guides. `outline` holds places all around
/// the section; all are given from the mean of the guides `a`, which go to `b`.
pub(super) fn moved(a: &[V3], b: &[V3], outline: &[V3]) -> Matrix {
    if a.len() < 2 {
        return UNIT;
    }
    let middle = mean(outline);
    let around: Vec<V3> = outline.iter().map(|p| minus(*p, middle)).collect();
    let mut spread = moments(&around, &around);
    let size = spread[0][0] + spread[1][1] + spread[2][2];
    for (i, row) in spread.iter_mut().enumerate() {
        row[i] += 1e-3 * size;
    }
    // Coordinates in which the outline is as wide in every direction.
    let even = function(spread, |x| 1. / x.sqrt());
    let own: Vec<V3> = a.iter().map(|p| apply(&even, *p)).collect();
    if a.len() == 2 {
        let share = believed(dot(own[0], own[0]));
        let to = std::array::from_fn(|k| {
            let (a, b) = (a[1][k] - a[0][k], b[1][k] - b[0][k]);
            a + share * (b - a)
        });
        return turned(minus(a[1], a[0]), to);
    }
    let shifts: Vec<V3> = a.iter().zip(b).map(|(a, b)| minus(*b, *a)).collect();
    let part = function(moments(&own, &own), |x| {
        if x <= 0. { 0. } else { believed(x) / x }
    });
    let change = product(&product(&moments(&shifts, &own), &part), &even);
    std::array::from_fn(|i| std::array::from_fn(|k| UNIT[i][k] + change[i][k]))
}

/// The least turn, and the scale, that bring one vector to another.
fn turned(a: V3, b: V3) -> Matrix {
    let (la, lb) = (dot(a, a).sqrt(), dot(b, b).sqrt());
    if la <= 0. || lb <= 0. {
        return UNIT;
    }
    let (x, y) = (a.map(|c| c / la), b.map(|c| c / lb));
    let axis = cross(x, y);
    let cosine = dot(x, y).max(-1. + 1e-9);
    std::array::from_fn(|i| {
        // Row i of the turn: the turn back of the unit vector.
        let once = cross(UNIT[i], axis);
        std::array::from_fn(|k| {
            lb / la * (cosine * UNIT[i][k] + once[k] + axis[i] * axis[k] / (1. + cosine))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::distance;
    use super::*;

    fn ring(radius: f64, from: f64) -> Vec<V3> {
        (0..32)
            .map(|i| (from + f64::from(i) * std::f64::consts::PI / 16.).sin_cos())
            .map(|(s, c)| [radius * c, radius * s, 0.])
            .collect()
    }

    #[test]
    fn sections_are_moved_onto_their_guides() {
        let a = [3., 1., 0.];
        let b = [1., 4., 2.];
        let m = turned(a, b);
        assert!(distance(apply(&m, a), b) < 1e-12);
        let c = apply(&m, cross(a, b));
        assert!(dot(c, b).abs() < 1e-12 && dot(c, cross(a, b)) > 0.);
        let from = [[2., 0., 0.], [0., 2., 0.], [-2., 0., 0.], [0., -2., 0.]];
        let to = from.map(|p| [2. * p[0], p[1] + 0.5 * p[0], 0.1 * p[1]]);
        let m = moved(&from, &to, &ring(2., 0.));
        for (p, q) in from.iter().zip(to) {
            assert!(distance(apply(&m, *p), q) < 1e-9);
        }
        assert!(distance(apply(&m, [0., 0., 1.]), [0., 0., 1.]) < 1e-9);
        // Guides close together do not say how wide the section is.
        let near = [[0.1, 0.2, 0.], [-0.2, 0., 0.], [0.1, -0.2, 0.]];
        let wide = near.map(|p| p.map(|c| 3. * c));
        let m = moved(&near, &wide, &ring(2., 0.));
        assert!(distance(apply(&m, [2., 0., 0.]), [2., 0., 0.]) < 1e-9);
    }

    #[test]
    fn turns_between_sections() {
        let ends = |turn: &Turn, one: &[V3], other: &[V3]| {
            let (from, to) = (mean(one), mean(other));
            let m = turn.part(1.);
            (one.iter().zip(other))
                .map(|(p, q)| distance(apply(&m, minus(*p, from)), minus(*q, to)))
                .fold(0., f64::max)
        };
        // Tilted by a right angle and twisted.
        let one = ring(5., 0.);
        let other: Vec<V3> = (ring(5., 1.).iter())
            .map(|p| [30. - p[2], p[1], 30. - p[0]])
            .collect();
        let turn = Turn::between(&one, &other, 1).unwrap();
        assert!(ends(&turn, &one, &other) < 1e-9);
        // The slanted end of a straight cylinder.
        let other: Vec<V3> = one.iter().map(|p| [p[0], p[1], 20. + p[0]]).collect();
        let turn = Turn::between(&one, &other, 1).unwrap();
        assert!(turn.tilt == 0. && turn.twist == 0.);
        let half = Turn::between(&one, &ring(5., std::f64::consts::PI), 1);
        let message = half.err().unwrap().message;
        assert!(message.contains("turned by 180 degrees"), "{message}");
    }
}
