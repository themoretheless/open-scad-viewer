//! Contacts on an exact common supporting plane of two positive rational
//! control hulls. This is a query on the retained boundary records. It
//! neither welds vertices nor promotes the result to self-intersection proof.
mod exact;
mod exposed;
mod locus;
use crate::{Error, Model, Result};
use exact::*;
use num_rational::BigRational as Q;
use num_traits::{One, Signed, Zero};
use nurbs_core::curve::Curve;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Vertex(usize),
    Edge(usize),
    Face(usize),
}
#[derive(Clone, Debug)]
pub struct Contact {
    pub point: [f64; 3],
    /// A point if absent, otherwise the complete contact interval or arc.
    pub curve: Option<Curve>,
    pub source: [Source; 2],
    /// Lowest nonzero Bernstein order in the inward chart direction per
    /// operand. The representative smooth face at a rim has priority over
    /// a transverse cap. A whole planar carrier has no finite order.
    pub orders: [Option<usize>; 2],
    pub multiplicity: usize,
    pub rounding_upper_mm: f64,
}
#[derive(Debug)]
pub struct Report {
    /// Rounded direction for display. Classification uses the exact vector.
    pub normal: [f64; 3],
    /// Conservative projection bound, not a nearest-distance estimate.
    pub gap_lower_mm: f64,
    pub components: Vec<Contact>,
    pub work: usize,
}

#[derive(Clone)]
enum Geometry {
    Point(P),
    Segment(P, P),
    Arc(Curve),
    Rectangle([P; 3]),
}
struct Atom {
    geometry: Geometry,
    source: Source,
    order: Option<usize>,
}
fn error(s: &str) -> Error {
    Error::new("BREP_SUPPORT_UNPROVED", s)
}
fn ensure(value: bool, why: &str) -> Result<()> {
    if value { Ok(()) } else { Err(error(why)) }
}
struct Budget {
    used: usize,
    limit: usize,
}
impl Budget {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.used = self.used.saturating_add(n);
        if self.used > self.limit {
            return Err(Error::new(
                "BREP_RESOURCE_LIMIT",
                "Support contact work limit exceeded",
            ));
        }
        Ok(())
    }
}

fn poles(model: &Model, budget: &mut Budget) -> Result<Vec<P>> {
    let mut net = BTreeSet::new();
    for p in model
        .faces
        .iter()
        .flat_map(|f| f.surface.control_points.iter().flatten())
        .chain(model.edges.iter().flat_map(|e| &e.curve.control_points))
        .map(Vec::as_slice)
        .chain(model.vertices.iter().map(|v| v.point.as_slice()))
    {
        budget.charge(1)?;
        net.insert(point(p)?);
    }
    ensure(!net.is_empty(), "A supporting hull cannot be empty")?;
    Ok(net.into_iter().collect())
}

fn directions(models: [&Model; 2], budget: &mut Budget) -> Result<Vec<P>> {
    let mut out = vec![];
    for i in 0..3 {
        out.push(std::array::from_fn(|k| {
            if k == i { Q::one() } else { Q::zero() }
        }));
    }
    for f in models.iter().flat_map(|m| &m.faces) {
        let p = &f.surface.control_points;
        for i in [0, p.len() - 1] {
            for j in [0, p[0].len() - 1] {
                budget.charge(4)?;
                let a = point(&p[i][j])?;
                let b = point(&p[if i == 0 { 1 } else { i - 1 }][j])?;
                let c = point(&p[i][if j == 0 { 1 } else { j - 1 }])?;
                let n = cross(&sub(&b, &a), &sub(&c, &a));
                if let Some(key) = n.iter().find(|x| !x.is_zero()) {
                    let v = std::array::from_fn(|k| &n[k] / key);
                    if !out.contains(&v) {
                        out.push(v);
                    }
                    if out.len() == 96 {
                        return Ok(out);
                    }
                }
            }
        }
    }
    Ok(out)
}
fn range(net: &[P], n: &P) -> [Q; 2] {
    let mut lo = dot(&net[0], n);
    let mut hi = lo.clone();
    for p in &net[1..] {
        let v = dot(p, n);
        if v < lo {
            lo = v;
        } else if v > hi {
            hi = v;
        }
    }
    [lo, hi]
}

/// A supplied normal constrains the proof to this direction (both signs).
/// Otherwise test Cartesian axes and up to 93 distinct corner normals.
/// Failure to find a supporting plane says nothing about penetration.
pub fn inspect(a: &Model, b: &Model, normal: Option<[f64; 3]>, max_work: usize) -> Result<Report> {
    ensure(
        (1..=1_000_000).contains(&max_work),
        "Use 1..1000000 contact operations",
    )?;
    let mut budget = Budget {
        used: 0,
        limit: max_work,
    };
    for model in [a, b] {
        budget.charge(model.faces.len() + model.edges.len())?;
        model.validate_continuous(max_work.min(100_000))?;
    }
    let first = poles(a, &mut budget)?;
    let second = poles(b, &mut budget)?;
    let axes = if let Some(n) = normal {
        let n = point(&n)?;
        ensure(
            n.iter().any(|x| !x.is_zero()),
            "A supporting direction must be nonzero",
        )?;
        vec![n]
    } else {
        directions([a, b], &mut budget)?
    };
    let mut equality = vec![];
    for mut n in axes {
        budget.charge(first.len() + second.len())?;
        let [low, high] = range(&first, &n);
        let [start, stop] = range(&second, &n);
        let (offset, gap) = if high <= start {
            let gap = start - &high;
            (high, gap)
        } else if stop <= low {
            n = n.map(|x| -x);
            (-&low, low - stop)
        } else {
            continue;
        };
        if gap.is_positive() {
            let length = n.iter().map(Signed::abs).sum::<Q>();
            return Ok(Report {
                normal: direction(&n)?,
                gap_lower_mm: down(&(gap / length))?,
                components: vec![],
                work: budget.used,
            });
        }
        equality.push((n, offset));
    }
    for (n, offset) in equality {
        let mut solve = || -> Result<Vec<Contact>> {
            let x = exposed::atoms(a, &n, &offset, &mut budget)?;
            let y = exposed::atoms(b, &n, &offset, &mut budget)?;
            locus::intersect(x, y, &mut budget)
        };
        match solve() {
            Ok(components) => {
                return Ok(Report {
                    normal: direction(&n)?,
                    gap_lower_mm: 0.,
                    components,
                    work: budget.used,
                });
            }
            Err(e) if e.code == "BREP_RESOURCE_LIMIT" => return Err(e),
            Err(e) if normal.is_some() => return Err(e),
            Err(_) => {}
        }
    }
    Err(error(
        "No complete contact classification on the tested supporting planes",
    ))
}
