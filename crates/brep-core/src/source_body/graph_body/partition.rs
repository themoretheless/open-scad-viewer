//! Material cells for separated graphs, rational lines and open conics.
//! Work in a common physical XY rectangle normalized to [0,1]^2. Each
//! height came from replaying a qualified whole-source polynomial identity.
use super::{
    GraphBooleanOperation as Op, QualifiedGraphBody as Body, QualifiedGraphSupport as Support,
    error, require,
};
use crate::{Model, Result};
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};

mod factors;
mod overlay;
pub(crate) use overlay::overlay_columns;
mod shell;
type Poly = [[Q; 3]; 3];
type Point = [Q; 2];
type Polygon = Vec<Point>;
#[derive(PartialEq)]
struct Line([Q; 3]);

fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| error("Non-finite graph coordinate"))
}
fn zero() -> Poly {
    std::array::from_fn(|_| std::array::from_fn(|_| Q::zero()))
}
fn pow(x: &Q, n: usize) -> Q {
    match n {
        0 => Q::one(),
        1 => x.clone(),
        _ => x * x,
    }
}
fn evaluate(poly: &Poly, [x, y]: &Point) -> Q {
    poly.iter()
        .rev()
        .fold(Q::zero(), |r, [a, b, c]| r * x + a + y * (b + y * c))
}
impl Line {
    fn value(&self, [x, y]: &Point) -> Q {
        &self.0[0] * x + &self.0[1] * y + &self.0[2]
    }
    fn split(&self, poly: Polygon) -> Vec<Polygon> {
        let values = poly.iter().map(|p| self.value(p)).collect::<Vec<_>>();
        if !values.iter().any(Signed::is_negative) || !values.iter().any(Signed::is_positive) {
            return vec![poly];
        }
        let mut halves = [vec![], vec![]];
        for i in 0..poly.len() {
            let j = (i + 1) % poly.len();
            if !values[i].is_negative() {
                halves[0].push(poly[i].clone());
            }
            if !values[i].is_positive() {
                halves[1].push(poly[i].clone());
            }
            if (&values[i] * &values[j]).is_negative() {
                let t = &values[i] / (&values[i] - &values[j]);
                let pt: Point =
                    std::array::from_fn(|k| &poly[i][k] + &t * (&poly[j][k] - &poly[i][k]));
                halves[0].push(pt.clone());
                halves[1].push(pt);
            }
        }
        halves.into()
    }
}

struct Graph<'a> {
    support: &'a Support,
    poly: Poly,
    reverse: [bool; 2],
    window: [[Q; 2]; 2],
}
impl<'a> Graph<'a> {
    fn new(support: &'a Support) -> Result<Self> {
        let [_, dx, _, dy] = support.xy_frame();
        let reverse = [dx < 0., dy < 0.];
        let mut poly = zero();
        for (i, row) in support.height_coefficients().iter().enumerate() {
            for (j, &z) in row.iter().enumerate() {
                poly[i][j] = q(z)?;
            }
        }
        // Transform each reversed native clock by x -> 1-x in Q.
        for (k, flip) in reverse.into_iter().enumerate() {
            if !flip {
                continue;
            }
            for i in 0..3 {
                let read = |j: usize| {
                    if k == 0 {
                        poly[j][i].clone()
                    } else {
                        poly[i][j].clone()
                    }
                };
                let [a, b, c] = [0, 1, 2].map(read);
                let replaced = [a + &b + &c, -b - &c - &c, c];
                for (j, x) in replaced.into_iter().enumerate() {
                    if k == 0 {
                        poly[j][i] = x;
                    } else {
                        poly[i][j] = x;
                    }
                }
            }
        }
        Ok(Self {
            support,
            poly,
            reverse,
            window: std::array::from_fn(|_| [Q::zero(), Q::one()]),
        })
    }
    fn negative(&self) -> bool {
        self.reverse[0] != self.reverse[1]
    }
    fn uv(&self, p: &Point) -> Result<[f64; 2]> {
        let mut out = [0.; 2];
        for (i, [a, b]) in self.support.domain().into_iter().enumerate() {
            let [lo, hi] = &self.window[i];
            require(
                lo <= &p[i] && &p[i] <= hi,
                "Graph trim outside its original XY footprint",
            )?;
            let t = if self.reverse[i] {
                hi - &p[i]
            } else {
                &p[i] - lo
            } / (hi - lo);
            out[i] = (q(a)? + (q(b)? - q(a)?) * t)
                .to_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| error("Unrepresentable native graph UV"))?;
        }
        Ok(out)
    }
}

fn split(poly: &Poly) -> Result<Vec<(Polygon, usize)>> {
    let square = [[0, 0], [1, 0], [1, 1], [0, 1]]
        .map(|p| p.map(|x| Q::from_integer(x.into())))
        .to_vec();
    let mut cells = vec![square];
    for line in factors::lines(poly.clone())? {
        cells = cells.into_iter().flat_map(|p| line.split(p)).collect();
    }
    cells
        .into_iter()
        .map(|vertices| {
            require(
                vertices.len() >= 3,
                "Line arrangement yielded a collapsed cell",
            )?;
            let mid = std::array::from_fn(|i| {
                vertices.iter().map(|p| &p[i]).sum::<Q>() / Q::from_integer(vertices.len().into())
            });
            let value = evaluate(poly, &mid);
            require(!value.is_zero(), "A cell has an unresolved interior sign")?;
            Ok((vertices, usize::from(value.is_negative())))
        })
        .collect()
}

pub(crate) fn assemble(bodies: [&Body<'_>; 2], op: Op) -> Result<Model> {
    let graphs = [
        Graph::new(bodies[0].roof_support())?,
        Graph::new(bodies[1].roof_support())?,
    ];
    let floor = Graph::new(bodies[0].floor_support())?;
    let d = std::array::from_fn(|i| {
        std::array::from_fn(|j| &graphs[0].poly[i][j] - &graphs[1].poly[i][j])
    });
    let footprint = bodies[0].footprint();
    let tol = bodies[0].source().tolerance_mm;
    let cells = match split(&d) {
        Ok(cells) => cells,
        Err(_) => return shell::assemble_conic(&graphs, &floor, &d, footprint, tol, op),
    };
    if let Op::Difference { minuend } = op {
        let mut result = None;
        for (region, high) in cells {
            if high != minuend {
                continue;
            }
            let mut builder = shell::Builder::new(footprint, tol)?;
            builder.add(&region, &graphs[high], &graphs[1 - high], true)?;
            let cell = builder.finish()?;
            result = Some(match result {
                Some(prev) => crate::boolean_support::concatenate_bodies(&prev, &cell)?,
                None => cell,
            });
        }
        return result.map_or_else(|| Model::empty(tol), Ok);
    }
    let chosen = |high: usize| if op == Op::Union { high } else { 1 - high };
    if let Some((_, first)) = cells.first()
        && cells.iter().all(|(_, high)| high == first)
    {
        return Ok(bodies[chosen(*first)].source().clone());
    }
    let mut builder = shell::Builder::new(footprint, tol)?;
    for (region, high) in cells {
        builder.add(&region, &graphs[chosen(high)], &floor, false)?;
    }
    builder.finish()
}

/// Roof order and clearance are already proved by the nested classifier.
/// Retain each source chart and keep the operand index as its face index.
pub(super) fn separated_slab(bodies: [&Body<'_>; 2], upper: usize, tol: f64) -> Result<Model> {
    let graphs = [
        Graph::new(bodies[0].roof_support())?,
        Graph::new(bodies[1].roof_support())?,
    ];
    let mut builder = shell::Builder::new(bodies[0].footprint(), tol)?;
    builder.separated(&graphs, upper)?;
    let model = builder.finish()?;
    model.validate_continuous(100_000)?;
    Ok(model)
}
