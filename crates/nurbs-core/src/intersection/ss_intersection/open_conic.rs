//! Nondegenerate conics cut by a finite chart. A rational point on the
//! rim parameterizes the full projective conic by the pencil through it.
//! Only exact, transverse rim incidence admits an open partition.
use super::{
    GraphCurveBuildLimits, GraphCurveTolerances, GraphCurveVertex, GraphEdgeCurves,
    OriginalGraphSSBranch, QuadraticGraphSSLimits, QualifiedGraphSupport, qualify_graph_support,
};
use crate::{Error, Result, surface::Surface};
use num_rational::BigRational as Q;
use num_traits::Zero;

mod parameter;
mod storage;

type Point = [Q; 2];
type H = [Q; 3];
type Arc = [H; 3];
type Poly = [[Q; 3]; 3];

fn error(message: &str) -> Error {
    Error::new("NURBS_OPEN_CONIC_UNPROVED", message)
}
fn ensure(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(error(message))
    }
}
fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| error("Non-finite conic input"))
}
fn integer(n: usize) -> Q {
    Q::from_integer(n.into())
}
fn bounded(x: &Q) -> bool {
    x.numer().bits() <= 4096 && x.denom().bits() <= 4096
}

struct Budget {
    used: usize,
    limit: usize,
}
impl Budget {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.used += n;
        if self.used > self.limit {
            return Err(Error::new(
                "NURBS_RESOURCE_LIMIT",
                "Open graph conic budget exhausted",
            ));
        }
        Ok(())
    }
}

struct Frame {
    domain: [[Q; 2]; 2],
    origin: Point,
    size: Point,
    reverse: [bool; 2],
    height: Poly,
}
impl Frame {
    fn new(g: &QualifiedGraphSupport) -> Result<Self> {
        let [x, dx, y, dy] = g.xy_frame();
        let reverse = [dx < 0., dy < 0.];
        let start = |a: f64, d: f64| -> Result<Q> {
            let x = q(a)?;
            Ok(if d < 0. { x + q(d)? } else { x })
        };
        let [u, v] = g.domain();
        let mut height: Poly = std::array::from_fn(|_| std::array::from_fn(|_| Q::zero()));
        for (i, row) in g.height_coefficients().iter().enumerate() {
            for (j, &z) in row.iter().enumerate() {
                height[i][j] = q(z)?;
            }
        }
        for (axis, flip) in reverse.into_iter().enumerate() {
            if !flip {
                continue;
            }
            for i in 0..3 {
                let [a, b, c] = [0, 1, 2].map(|j| {
                    if axis == 0 {
                        height[j][i].clone()
                    } else {
                        height[i][j].clone()
                    }
                });
                let values = [a + &b + &c, -b - &c - &c, c];
                for (j, value) in values.into_iter().enumerate() {
                    if axis == 0 {
                        height[j][i] = value;
                    } else {
                        height[i][j] = value;
                    }
                }
            }
        }
        Ok(Self {
            domain: [[q(u[0])?, q(u[1])?], [q(v[0])?, q(v[1])?]],
            origin: [start(x, dx)?, start(y, dy)?],
            size: [q(dx.abs())?, q(dy.abs())?],
            reverse,
            height,
        })
    }
}

/// A positive-weight NURBS representation of all interior arcs and their
/// rim incidence. Every branch is open, every edge has multiplicity one.
/// The vertex key is exact in the increasing physical XY unit rectangle.
#[derive(Debug)]
pub struct OpenGraphConic {
    pub vertices: Vec<GraphCurveVertex>,
    pub edges: Vec<GraphEdgeCurves>,
    pub endpoints: Vec<[usize; 2]>,
    pub branches: Vec<OriginalGraphSSBranch>,
    pub normalized: Vec<[Q; 2]>,
    pub classification_work: usize,
    pub curve_work: usize,
}

/// Recompute from both original surfaces before a topology operation.
/// Tangencies to the rim, irrational rim roots and degenerate conics use
/// other classifiers or return an error. No partially covered result escapes.
pub fn qualify_open_graph_conic(
    first: &Surface,
    second: &Surface,
    tolerance: GraphCurveTolerances,
    classification: QuadraticGraphSSLimits,
    construction: GraphCurveBuildLimits,
) -> Result<OpenGraphConic> {
    ensure(
        tolerance.uv.is_finite()
            && tolerance.uv > 0.
            && tolerance.world.is_finite()
            && tolerance.world > 0.,
        "Expected finite positive conic tolerances",
    )?;
    ensure(
        (1..=4096).contains(&classification.max_operations)
            && (1..=1_000_000).contains(&construction.max_operations),
        "Invalid conic work limits",
    )?;
    let mut work = Budget {
        used: 0,
        limit: classification.max_operations,
    };
    let mut frame = |s: &Surface| {
        let g = qualify_graph_support(
            s,
            QuadraticGraphSSLimits {
                max_operations: work.limit - work.used,
            },
        )?;
        work.charge(g.operations() + 32)?;
        Frame::new(&g)
    };
    let a = frame(first)?;
    let b = frame(second)?;
    ensure(
        a.origin == b.origin && a.size == b.size,
        "Conic charts require a common XY rectangle",
    )?;
    let poly: Poly =
        std::array::from_fn(|i| std::array::from_fn(|j| &a.height[i][j] - &b.height[i][j]));
    ensure(
        poly[1][2].is_zero() && poly[2][1].is_zero() && poly[2][2].is_zero(),
        "Graph residual has degree above two",
    )?;
    let sections = parameter::branches(&poly, &mut work)?;
    let mut build = Budget {
        used: 0,
        limit: construction.max_operations,
    };
    let mut result = OpenGraphConic {
        vertices: vec![],
        edges: vec![],
        endpoints: vec![],
        branches: vec![],
        normalized: vec![],
        classification_work: work.used,
        curve_work: 0,
    };
    for section in sections {
        storage::publish(&mut result, section, [&a, &b], tolerance, &mut build)?;
    }
    result.curve_work = build.used;
    Ok(result)
}

#[cfg(test)]
mod tests;
