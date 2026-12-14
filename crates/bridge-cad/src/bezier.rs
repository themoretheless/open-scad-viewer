//! Paged extraction retains the input parameters. The local matrices are
//! sent once per axis interval, even for a page containing a whole grid.
use super::spline_keys::{CURVE, SURFACE, only};
use bridge_codec::{Result, Value, encode, field, input, json, require_exact_fields};
use nurbs_core::{
    NurbsCurve, NurbsSurface,
    foundation::bezier_extraction::{BezierChain, BezierGrid, LocalOperator},
};

fn knots([lo, hi]: [f64; 2], degree: usize) -> Vec<f64> {
    let mut v = vec![lo; degree + 1];
    v.resize(2 * (degree + 1), hi);
    v
}

fn operators(ops: &[LocalOperator], indices: impl Iterator<Item = usize>) -> Result<Value> {
    let mut seen = vec![false; ops.len()];
    let mut out = Vec::new();
    for index in indices {
        if std::mem::replace(&mut seen[index], true) {
            continue;
        }
        let op = &ops[index];
        out.push(
            json!({"index":index,"span":op.span,"first":op.first,"matrix":encode(&op.matrix)?}),
        );
    }
    Ok(Value::Array(out))
}

struct Page {
    start: usize,
    stop: usize,
    nu: usize,
    nv: usize,
}

impl Page {
    fn new(v: &Value, u: &[LocalOperator], w: &[LocalOperator]) -> Result<Self> {
        let nu = u.len();
        let nv = w.len().max(1);
        let start = if v.get("offset").is_some() {
            field(v, "offset")?
        } else {
            0usize
        };
        let max = if v.get("maxElements").is_some() {
            field(v, "maxElements")?
        } else {
            32usize
        };
        if start >= nu * nv || !(1..=256).contains(&max) {
            return Err(input(
                "Expected an active element offset and maxElements in [1, 256]",
            ));
        }
        let m = u[0].matrix.len();
        let n = w.first().map_or(1, |o| o.matrix.len());
        // Bound both the operator coefficients and the homogeneous poles.
        // Larger requests may receive fewer elements. The next offset is explicit.
        let limit = 120_000 / (m * m + n * n + 4 * m * n);
        Ok(Self {
            start,
            stop: (nu * nv).min(start + max.min(limit)),
            nu,
            nv,
        })
    }

    fn finish(&self, geometry: Value, u: &[LocalOperator], v: &[LocalOperator]) -> Result<Value> {
        let total = self.nu * self.nv;
        let next = (self.stop < total).then_some(self.stop);
        let us = operators(u, (self.start..self.stop).map(|index| index / self.nv))?;
        let vs = if v.is_empty() {
            Value::Array(Vec::new())
        } else {
            operators(v, (self.start..self.stop).map(|index| index % self.nv))?
        };
        Ok(
            json!({"geometry":geometry,"offset":self.start,"next":next,"total":total,"shape":[self.nu,self.nv],"u":us,"v":vs}),
        )
    }
}

pub(super) fn extract(value: &Value) -> Result<Value> {
    only(value, &["op", "query", "offset", "maxElements"])?;
    let q = &value["query"];
    match q["kind"].as_str() {
        Some("curve") => {
            require_exact_fields(q, &["kind", "curve"], "Bézier curve input")?;
            only(&q["curve"], CURVE)?;
            let curve: NurbsCurve = field(q, "curve")?;
            let chain = BezierChain::new(&curve)?;
            let u = chain.operators();
            let page = Page::new(value, u, &[])?;
            let mut curves = Vec::with_capacity(page.stop - page.start);
            for i in page.start..page.stop {
                let seg = chain.segment(i)?;
                curves.push(NurbsCurve {
                    degree: seg.degree,
                    knots: knots(seg.domain, seg.degree),
                    weights: seg.weights,
                    control_points: seg.control_points,
                    periodic: false,
                });
            }
            page.finish(json!({"kind":"curves","curves":encode(curves)?}), u, &[])
        }
        Some("surface") => {
            require_exact_fields(q, &["kind", "surface"], "Bézier surface input")?;
            only(&q["surface"], SURFACE)?;
            let surface: NurbsSurface = field(q, "surface")?;
            let grid = BezierGrid::new(&surface)?;
            let (u, v) = grid.operators();
            let page = Page::new(value, u, v)?;
            let mut surfaces = Vec::with_capacity(page.stop - page.start);
            for i in page.start..page.stop {
                let patch = grid.patch(i / page.nv, i % page.nv)?;
                let [a, b, c, d] = patch.domain;
                surfaces.push(NurbsSurface {
                    degree_u: patch.degree_u,
                    degree_v: patch.degree_v,
                    knots_u: knots([a, b], patch.degree_u),
                    knots_v: knots([c, d], patch.degree_v),
                    weights: patch.weights,
                    control_points: patch
                        .control_points
                        .into_iter()
                        .map(|row| row.into_iter().map(|p| p.to_vec()).collect())
                        .collect(),
                    periodic_u: false,
                    periodic_v: false,
                });
            }
            page.finish(
                json!({"kind":"surfaces","surfaces":encode(surfaces)?}),
                u,
                v,
            )
        }
        _ => Err(input("Choose a curve or surface for Bézier extraction")),
    }
}
