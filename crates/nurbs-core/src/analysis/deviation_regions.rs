//! How far two surfaces are from each other, part by part and both ways: from points of
//! the first to the nearest places of the second and back. One way alone misses what only
//! one of them has. Measured at points, so it is no bound between them.
use crate::{Result, check, distance::surface_distance::nearest_point, surface::Surface};
use math_core::{dot, norm, sub};

/// One part of a surface against the other surface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Region {
    /// Farthest on the side of the other surface's normal, and on its back.
    pub above: f64,
    pub below: f64,
    /// Points whose nearest place is on the border of the other surface, aside of it.
    pub aside: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OneWay {
    /// Parts along U, each with the parts along V.
    pub regions: Vec<Vec<Region>>,
    pub largest: f64,
    pub rms: f64,
    pub points: usize,
    /// Where the largest one is, and the nearest place of the other surface.
    pub at: [[f64; 3]; 2],
    pub uv: [f64; 2],
}

/// Steps inside of one part along each direction.
const STEPS: usize = 4;
const CELLS: usize = 8_192;

/// The normal at a fold: the middle one of the normals around it.
fn across_fold(s: &Surface, [u, v]: [f64; 2]) -> Result<[f64; 3]> {
    let [[a, b], [c, d]] = domains(s);
    let mut sum = [0.; 3];
    for side in [[-1., -1.], [-1., 1.], [1., -1.], [1., 1.]] {
        let x = (u + side[0] * 1e-6 * (b - a)).clamp(a, b);
        let y = (v + side[1] * 1e-6 * (d - c)).clamp(c, d);
        if let Some(n) = s.evaluate(x, y)?.unit_normal() {
            sum = std::array::from_fn(|k| sum[k] + n[k]);
        }
    }
    let size = norm(sum);
    Ok(if size > 0. {
        sum.map(|x| x / size)
    } else {
        sum
    })
}

fn domains(s: &Surface) -> [[f64; 2]; 2] {
    let axis = |knots: &[f64], degree: usize| [knots[degree], knots[knots.len() - degree - 1]];
    [axis(&s.knots_u, s.degree_u), axis(&s.knots_v, s.degree_v)]
}

fn one_way(from: &Surface, to: &Surface, parts: usize, tolerance: f64) -> Result<OneWay> {
    let [[a, b], [c, d]] = domains(from);
    let mut out = OneWay {
        regions: vec![vec![Region::default(); parts]; parts],
        largest: 0.,
        rms: 0.,
        points: 0,
        at: [[0.; 3]; 2],
        uv: [a, c],
    };
    let count = parts * STEPS;
    // A station on a line between two parts belongs to both.
    let owners = |i: usize| {
        let k = i / STEPS;
        let low = if i.is_multiple_of(STEPS) {
            k.max(1) - 1
        } else {
            k
        };
        low..=k.min(parts - 1)
    };
    let share = |i: usize, a: f64, b: f64| (a + (b - a) * i as f64 / count as f64).min(b);
    for i in 0..=count {
        for j in 0..=count {
            let uv = [share(i, a, b), share(j, c, d)];
            let p = from.evaluate(uv[0], uv[1])?.point;
            let near = nearest_point(to, p, tolerance, CELLS)?;
            let q = to.evaluate(near.parameters[0], near.parameters[1])?;
            let off = sub(p, q.point);
            let far = norm(off);
            check(far.is_finite(), "The surfaces are too large to compare")?;
            let normal = q.unit_normal();
            let smooth = normal.is_some();
            let normal = normal.map_or_else(|| across_fold(to, near.parameters), Ok)?;
            let along = dot(off, normal);
            // The nearest place is found with an error of the distance only: beside it the
            // foot may be off by the root of twice the distance times that error.
            let slip = (far * far - along * along).max(0.).sqrt();
            let aside =
                smooth && slip > 0.4 * far && slip > 2. * (2. * far * tolerance).sqrt() + tolerance;
            for part in owners(i) {
                for other in owners(j) {
                    let region = &mut out.regions[part][other];
                    let side = if along < 0. {
                        &mut region.below
                    } else {
                        &mut region.above
                    };
                    *side = side.max(far);
                    region.aside += usize::from(aside);
                }
            }
            out.rms += far * far;
            out.points += 1;
            if far > out.largest || out.points == 1 {
                out.largest = far;
                out.at = [p, q.point];
                out.uv = uv;
            }
        }
    }
    out.rms = (out.rms / out.points as f64).sqrt();
    Ok(out)
}

/// From the first surface to the second and back.
pub fn both_ways(a: &Surface, b: &Surface, parts: usize, tolerance: f64) -> Result<[OneWay; 2]> {
    a.validate()?;
    b.validate()?;
    check(
        (1..=8).contains(&parts),
        "Compare surfaces in 1 to 8 parts each way",
    )?;
    check(
        tolerance.is_finite() && tolerance > 0.,
        "The tolerance of the comparison must be positive",
    )?;
    Ok([
        one_way(a, b, parts, tolerance)?,
        one_way(b, a, parts, tolerance)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(width: f64, height: impl Fn(f64) -> f64) -> Surface {
        let xs = [0., 0.25, 0.5, 0.75, 1.];
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 0.25, 0.5, 0.75, 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: xs
                .iter()
                .map(|x| {
                    let x = x * width;
                    vec![vec![x, 0., height(x)], vec![x, 10., height(x)]]
                })
                .collect(),
            weights: vec![vec![1.; 2]; 5],
            periodic_u: false,
            periodic_v: false,
        }
    }

    #[test]
    fn a_bump_shows_in_its_part_on_the_right_side() {
        let flat = sheet(20., |_| 0.);
        let bump = sheet(20., |x| if x == 5. { 0.3 } else { 0. });
        let [there, back] = both_ways(&bump, &flat, 4, 1e-6).unwrap();
        assert!((there.largest - 0.3).abs() < 1e-6);
        assert!((there.at[0][0] - 5.).abs() < 1e-9);
        for row in &there.regions[..2] {
            assert!(
                row.iter()
                    .all(|r| (r.above - 0.3).abs() < 1e-6 && r.below < 1e-6)
            );
        }
        for row in &there.regions[2..] {
            assert!(row.iter().all(|r| r.above < 1e-6 && r.below < 1e-6));
        }
        // Seen from the flat one the slope is nearer than its height, and below it.
        assert!(back.largest < 0.3 && back.largest > 0.29);
        assert!(back.regions[0][0].below > 0.29 && back.regions[0][0].above < 1e-6);
        assert_eq!(there.regions[0][0].aside, 0);
    }

    #[test]
    fn a_longer_surface_is_seen_only_one_way() {
        let [short, long] = [sheet(10., |_| 0.), sheet(20., |_| 0.)];
        let [there, back] = both_ways(&short, &long, 2, 1e-6).unwrap();
        assert!(there.largest < 1e-6);
        assert!((back.largest - 10.).abs() < 1e-6);
        assert!(back.regions[1][0].aside > 0 && back.regions[0][0].aside == 0);
        assert!(both_ways(&short, &long, 0, 1e-6).is_err());
        assert!(both_ways(&short, &long, 2, 0.).is_err());
    }
}
