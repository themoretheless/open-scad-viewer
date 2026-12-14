use super::*;

pub(super) struct Corner {
    pub edge: usize,
    pub order: usize,
    pub entering: Vec<f64>,
    pub leaving: Vec<f64>,
    pub mean_area: f64,
    toward: [Point; 2],
    weight: f64,
}

fn elevate(input: &[f64], count: usize, reverse: bool, guard: f64) -> Result<Vec<f64>> {
    if input.is_empty()
        || input.len() > count
        || input.iter().any(|x| !x.is_finite() || *x <= guard)
    {
        return Err(denied(
            "Each size law needs 1..8 positive, resolved coefficients",
        ));
    }
    let mut values = input.to_vec();
    if reverse {
        values.reverse();
    }
    while values.len() < count {
        let n = values.len();
        values.push(values[n - 1]);
        for i in (1..n).rev() {
            let t = i as f64 / n as f64;
            values[i] = values[i - 1] * t + values[i] * (1. - t);
        }
    }
    Ok(values)
}

fn choose(n: usize, i: usize) -> f64 {
    (0..i).fold(1usize, |v, k| v * (n - k) / (k + 1)) as f64
}

// Integral of a product of two degree-n Bernstein polynomials over [0,1].
// Row values are control coefficients, so multiplying matching rows alone
// would give an incorrect answer even for a linearly changing radius.
fn mean_product(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() - 1;
    let mut sum = 0.;
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            sum += x * y * choose(n, i) * choose(n, j) / choose(2 * n, i + j);
        }
    }
    sum / (2 * n + 1) as f64
}

impl Corner {
    pub(super) fn new(
        edit: &PrismFinish,
        count: usize,
        reverse: bool,
        supports: [usize; 2],
        toward: [Point; 2],
        guard: f64,
    ) -> Result<Self> {
        let [a, b] = toward;
        let sine = a[1] * b[0] - a[0] * b[1];
        let cosine = -a[0] * b[0] - a[1] * b[1];
        if !sine.is_finite() || sine <= 1e-5 || cosine.abs() >= 1. {
            return Err(denied(
                "An edge finish needs two resolved, convex incident supports",
            ));
        }
        let (entering, leaving, weight, order, mean_area) = match edit {
            PrismFinish::Round { radii_mm, .. } => {
                let radii = elevate(radii_mm, count, reverse, guard)?;
                let half = sine.atan2(cosine) * 0.5;
                let scale = half.tan();
                let distances: Vec<_> = radii.iter().map(|x| x * scale).collect();
                if distances.iter().any(|x| *x <= guard) {
                    return Err(denied("A circular contact is below the support resolution"));
                }
                let area = mean_product(&radii, &radii) * (scale - half);
                (distances.clone(), distances, half.cos(), 1, area)
            }
            PrismFinish::Setbacks {
                face,
                first_mm,
                other_mm,
                order,
                ..
            } => {
                if !matches!(order, 0 | 2 | 3) {
                    return Err(denied(
                        "Choose a chamfer (0) or a smooth contact of order 2 or 3",
                    ));
                }
                let a = elevate(first_mm, count, reverse, guard)?;
                let b = elevate(other_mm, count, reverse, guard)?;
                let (first, second) = if *face == supports[0] {
                    (a, b)
                } else if *face == supports[1] {
                    (b, a)
                } else {
                    return Err(denied("The named support must be incident on this edge"));
                };
                // Degree d profile in the wedge basis (P,Q):
                // x=(1-t)^d P + t^d Q. Green's area formula gives
                // |P x Q| / choose(2d,d), also for d=1 (a bevel).
                let degree = *order + 1;
                let area = sine * mean_product(&first, &second) / choose(2 * degree, degree);
                (first, second, 1., *order, area)
            }
        };
        Ok(Self {
            edge: edit.edge(),
            order,
            entering,
            leaving,
            toward,
            weight,
            mean_area,
        })
    }

    pub(super) fn section(&self, p: Vec<f64>, row: usize) -> ([Vec<f64>; 2], Option<Curve>) {
        let offsets = [self.entering[row], self.leaving[row]];
        let contacts = std::array::from_fn(|i| {
            vec![
                p[0] + offsets[i] * self.toward[i][0],
                p[1] + offsets[i] * self.toward[i][1],
                p[2],
            ]
        });
        // The transverse derivatives through order d-1 at either end
        // lie in the adjoining plane. The entire contact jet including
        // mixed derivatives is planar, since this holds on every row.
        let degree = self.order + 1;
        let mut control_points = vec![p; degree + 1];
        control_points[0] = contacts[0].clone();
        control_points[degree] = contacts[1].clone();
        let mut weights = vec![1.; degree + 1];
        if self.order == 1 {
            weights[1] = self.weight;
        }
        let knots = [vec![0.; degree + 1], vec![1.; degree + 1]].concat();
        (
            contacts,
            Some(Curve {
                degree,
                control_points,
                weights,
                knots,
                periodic: false,
            }),
        )
    }
}
