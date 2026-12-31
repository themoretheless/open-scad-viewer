//! The way of the middle of a loft between tilted sections, and how the
//! sections turn along it. The body leaves every section across its plane, so
//! between them it keeps its width.
use super::frame::{Matrix, Turn, UNIT, about, apply, product};
use super::{V3, cross, dot, minus};

const GAUSS: [[f64; 2]; 8] = [
    [0.095_012_509_837_637_44, 0.189_450_610_455_068_5],
    [0.281_603_550_779_258_9, 0.182_603_415_044_923_6],
    [0.458_016_777_657_227_4, 0.169_156_519_395_002_54],
    [0.617_876_244_402_643_7, 0.149_595_988_816_576_73],
    [0.755_404_408_355_003, 0.124_628_971_255_533_87],
    [0.865_631_202_387_831_7, 0.095_158_511_682_492_78],
    [0.944_575_023_073_232_6, 0.062_253_523_938_647_89],
    [0.989_400_934_991_649_9, 0.027_152_459_411_754_095],
];

fn sum(terms: &[(f64, V3)]) -> V3 {
    std::array::from_fn(|k| terms.iter().map(|(w, p)| w * p[k]).sum())
}
fn size(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// Zero at 0 and 1, with the given derivatives there.
fn bump(t: f64, [a, b]: [V3; 2]) -> V3 {
    let s = 1. - t;
    sum(&[(t * s * s, a), (-t * t * s, b)])
}

/// The derivatives at both ends of the pieces that make a value continuous
/// whose derivatives are `ends` before; `at` says what it shall be at a node
/// between two. At the outer ends the correction is not bent.
fn joined(ends: &[[V3; 2]], h: &[f64], at: impl Fn(V3, V3, [f64; 2]) -> V3) -> Vec<[V3; 2]> {
    let mut out = vec![[[0.; 3]; 2]; ends.len()];
    for i in 1..ends.len() {
        let (a, b) = (
            ends[i - 1][1].map(|c| c / h[i - 1]),
            ends[i][0].map(|c| c / h[i]),
        );
        let own = at(a, b, [h[i - 1], h[i]]);
        out[i - 1][1] = minus(own, a).map(|c| c * h[i - 1]);
        out[i][0] = minus(own, b).map(|c| c * h[i]);
    }
    if let [first, .., last] = &mut out[..] {
        first[0] = first[1].map(|c| -0.5 * c);
        last[1] = last[0].map(|c| -0.5 * c);
    }
    out
}

/// From one section to the next.
struct Piece {
    from: V3,
    frame: Matrix,
    turn: Turn,
    /// Added to the turn, as a turn vector.
    lean: [V3; 2],
    /// The sum of the normals on the way is brought to the way by this map,
    /// and what is left is spread evenly.
    map: Matrix,
    rest: V3,
    /// Added to the place.
    bend: [V3; 2],
}

impl Piece {
    fn turned(&self, t: f64) -> Matrix {
        let own = self.turn.part(t);
        let lean = bump(t, self.lean);
        let angle = size(lean);
        if angle < 1e-15 {
            return own;
        }
        product(&about(lean.map(|c| c / angle), angle), &own)
    }

    /// Sum of the normals of the sections up to `t`.
    fn swept(&self, t: f64) -> V3 {
        let mut out = [0.; 3];
        for [x, weight] in GAUSS {
            for x in [0.5 * (1. - x), 0.5 * (1. + x)] {
                let normal = apply(&self.turned(x * t), self.turn.normal);
                out = sum(&[(1., out), (0.5 * weight * t, normal)]);
            }
        }
        out
    }

    /// Lets the piece end at `way` from its start.
    fn reach(&mut self, way: V3) {
        let whole = self.swept(1.);
        let axis = self.turn.axis;
        let flat = |p: V3| sum(&[(1., p), (-dot(p, axis), axis)]);
        let (from, to) = (flat(whole), flat(way));
        if self.turn.tilt < 1e-9 || size(from) < 1e-6 {
            let part = dot(way, whole) / dot(whole, whole).max(f64::MIN_POSITIVE);
            self.map = UNIT.map(|row| row.map(|c| part * c));
        } else {
            let angle = dot(axis, cross(from, to)).atan2(dot(from, to));
            let part = size(to) / size(from);
            self.map = about(axis, angle).map(|row| row.map(|c| part * c));
        }
        self.rest = minus(way, apply(&self.map, whole));
    }

    fn slope(&self, t: f64) -> V3 {
        let normal = apply(&self.turned(t), self.turn.normal);
        sum(&[(1., apply(&self.map, normal)), (1., self.rest)])
    }

    fn at(&self, t: f64) -> (V3, Matrix) {
        let place = sum(&[
            (1., self.from),
            (1., apply(&self.map, self.swept(t))),
            (t, self.rest),
            (1., bump(t, self.bend)),
        ]);
        (place, product(&self.turned(t), &self.frame))
    }
}

pub(super) struct Way {
    nodes: Vec<f64>,
    pieces: Vec<Piece>,
}

impl Way {
    /// None when no section is tilted against another.
    pub(super) fn new(middles: &[V3], frames: &[Matrix], turns: &[Turn]) -> Option<Self> {
        if turns.iter().all(|turn| turn.tilt < 1e-9) {
            return None;
        }
        let pieces = (turns.iter().enumerate())
            .map(|(s, turn)| {
                let mut piece = Piece {
                    from: middles[s],
                    frame: frames[s],
                    turn: *turn,
                    lean: [[0.; 3]; 2],
                    map: UNIT,
                    rest: [0.; 3],
                    bend: [[0.; 3]; 2],
                };
                piece.reach(minus(middles[s + 1], middles[s]));
                piece
            })
            .collect();
        Some(Self {
            nodes: Vec::new(),
            pieces,
        })
    }

    /// How much longer every piece is than the straight line.
    pub(super) fn longer(&self, middles: &[V3]) -> Vec<f64> {
        (self.pieces.iter().zip(middles.windows(2)))
            .map(|(piece, ends)| {
                let straight = size(minus(ends[1], ends[0]));
                let long: f64 = (GAUSS.iter())
                    .flat_map(|[x, w]| [[0.5 * (1. - x), *w], [0.5 * (1. + x), *w]])
                    .map(|[t, w]| 0.5 * w * size(piece.slope(t)))
                    .sum();
                if straight > 1e-9 * long {
                    long / straight
                } else {
                    1.
                }
            })
            .collect()
    }

    /// Lets the pieces go smoothly into each other at the heights `nodes`.
    pub(super) fn join(&mut self, nodes: &[f64], middles: &[V3]) {
        self.nodes = nodes.to_vec();
        let h: Vec<f64> = nodes.windows(2).map(|n| n[1] - n[0]).collect();
        let speeds: Vec<[V3; 2]> = (self.pieces.iter())
            .map(|piece| {
                let turn = &piece.turn;
                let after = apply(&turn.part(1.), turn.normal);
                [turn.normal, after].map(|n| sum(&[(turn.tilt, turn.axis), (turn.twist, n)]))
            })
            .collect();
        // Beside a part that does not turn, the turn begins from rest.
        let leans = joined(&speeds, &h, |a, b, _| {
            let (la, lb) = (size(a), size(b));
            if la + lb <= 0. {
                return [0.; 3];
            }
            sum(&[(lb / (la + lb), a), (la / (la + lb), b)])
        });
        for (s, (piece, lean)) in self.pieces.iter_mut().zip(leans).enumerate() {
            piece.lean = lean;
            piece.reach(minus(middles[s + 1], middles[s]));
        }
        let slopes: Vec<[V3; 2]> = (self.pieces.iter())
            .map(|piece| [piece.slope(0.), piece.slope(1.)])
            .collect();
        let bends = joined(&slopes, &h, |a, b, [before, after]| {
            let whole = before + after;
            sum(&[(after / whole, a), (before / whole, b)])
        });
        for (piece, bend) in self.pieces.iter_mut().zip(bends) {
            piece.bend = bend;
        }
    }

    /// The middle and the frame at a height.
    pub(super) fn at(&self, v: f64) -> (V3, Matrix) {
        let i = self.nodes.partition_point(|n| *n <= v).max(1) - 1;
        let i = i.min(self.pieces.len() - 1);
        let t = (v - self.nodes[i]) / (self.nodes[i + 1] - self.nodes[i]);
        self.pieces[i].at(t)
    }
}

#[cfg(test)]
mod tests {
    use super::super::distance;
    use super::super::frame::mean;
    use super::*;

    fn ring(centre: V3, x: V3, y: V3) -> Vec<V3> {
        (0..32)
            .map(|i| (f64::from(i) * std::f64::consts::PI / 16.).sin_cos())
            .map(|(s, c)| std::array::from_fn(|k| centre[k] + 5. * (c * x[k] + s * y[k])))
            .collect()
    }

    fn way(rings: &[Vec<V3>], nodes: &[f64]) -> Way {
        let middles: Vec<V3> = rings.iter().map(|r| mean(r)).collect();
        let mut frames = vec![UNIT];
        let mut turns = Vec::new();
        for (i, pair) in rings.windows(2).enumerate() {
            let turn = Turn::between(&pair[0], &pair[1], i + 1).unwrap();
            frames.push(product(&turn.part(1.), &frames[i]));
            turns.push(turn);
        }
        let mut way = Way::new(&middles, &frames, &turns).unwrap();
        way.join(nodes, &middles);
        way
    }

    #[test]
    fn sections_of_a_ring_give_the_ring() {
        let at = |angle: f64| -> Vec<V3> {
            let (s, c) = angle.sin_cos();
            ring([30. - 30. * c, 0., 30. * s], [c, 0., -s], [0., 1., 0.])
        };
        let way = way(&[at(0.), at(0.4), at(2.)], &[0., 0.2, 1.]);
        for i in 0..=20 {
            let (p, frame) = way.at(f64::from(i) / 20.);
            assert!((distance(p, [30., 0., 0.]) - 30.).abs() < 1e-9, "{p:?}");
            let normal = apply(&frame, [0., 0., 1.]);
            assert!(dot(normal, minus(p, [30., 0., 0.])).abs() < 1e-8);
        }
    }

    #[test]
    fn straight_parts_beside_a_bend_stay_straight() {
        let (y, x, z) = ([0., 1., 0.], [1., 0., 0.], [0., 0., 1.]);
        let back = [0., 0., -1.];
        // Every part has as much of the height as of the length.
        let bend = 7.5 * std::f64::consts::PI;
        let first = 40. / (70. + bend);
        let second = (40. + bend) / (70. + bend);
        let way = way(
            &[
                ring([0., 0., -40.], x, y),
                ring([0.; 3], x, y),
                ring([15., 0., 15.], back, y),
                ring([45., 0., 15.], back, y),
            ],
            &[0., first, second, 1.],
        );
        for i in 0..=40 {
            let v = f64::from(i) / 40.;
            let (p, frame) = way.at(v);
            if v <= first {
                assert!(p[0].abs() < 1e-9 && p[1].abs() < 1e-9, "{p:?}");
            } else if v >= second {
                assert!((p[2] - 15.).abs() < 1e-9, "{p:?}");
            }
            // Always across the way.
            let ahead = minus(way.at((v + 1e-6).min(1.)).0, way.at((v - 1e-6).max(0.)).0);
            let normal = apply(&frame, z);
            assert!(dot(ahead, normal) > (1. - 1e-4) * size(ahead), "{v}");
        }
    }
}
