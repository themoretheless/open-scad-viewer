//! Paired sheets over a common injective chart. Matching projected original
//! controls, weights and knot clocks rule out any off-diagonal contacts.
//! Keep both height coordinates separate through the tensor predicate.
use super::tensor_section::{line, multiplicity, partition};
use super::*;
use nurbs_core::surface_injectivity::{ExactAffineChart, certify_chart, compare_parameterizations};
use nurbs_numerics::exact_products::sum_sign;
pub(super) mod alignment;
use alignment::Alignment;
type Component = SurfaceSurfaceComponent;
type Output = Report<Component>;
type Uv = [f64; 2];

struct Pair<'a> {
    a: &'a Surface,
    b: &'a Surface,
    aligned: Alignment,
    options: Options,
    height: usize,
}
impl Pair<'_> {
    fn uv(&self, p: Uv) -> Result<Uv> {
        let uv = self.aligned.mapping.first_to_second(self.a, self.b, p);
        uv.iter()
            .all(|x| x.is_finite())
            .then_some(uv)
            .ok_or_else(|| invalid("Unrepresentable second graph coordinate"))
    }
    fn point(&self, uv: Uv) -> Result<Component> {
        let st = self.uv(uv)?;
        let a = self.a.evaluate_validated(uv[0], uv[1])?.point;
        let b = self.b.evaluate_validated(st[0], st[1])?.point;
        Ok(Component::Point {
            first: SurfacePoint {
                uv,
                point: a,
                plane_residual: 0.,
            },
            second: SurfacePoint {
                uv: st,
                point: b,
                plane_residual: 0.,
            },
            residual: distance(a, b),
        })
    }
    fn overlap(&self, [a, b, c, d]: [f64; 4]) -> Result<Component> {
        let first_boundary = vec![[a, c], [b, c], [b, d], [a, d]];
        let mut points = Vec::new();
        let mut second_boundary = Vec::new();
        let mut maximum = 0_f64;
        for &uv in &first_boundary {
            let Component::Point {
                first,
                second,
                residual,
            } = self.point(uv)?
            else {
                return Err(invalid("Invalid graph point"));
            };
            second_boundary.push(second.uv);
            points.push(first.point);
            maximum = maximum.max(residual);
        }
        Ok(Component::Overlap {
            first_boundary,
            second_boundary,
            points,
            max_sample_residual: maximum,
        })
    }
    fn branch(&self, start: Uv, end: Uv, m: Option<u32>) -> Result<Component> {
        let p = self.a.evaluate_validated(start[0], start[1])?.point;
        let q = self.a.evaluate_validated(end[0], end[1])?.point;
        let mut axis = [0.; 3];
        axis[self.height] = 1.;
        let normal = cross(sub(p, q), axis);
        let plane = Plane {
            normal,
            offset: dot(normal, p),
        }
        .normalized()?;
        let first = line(self.a, plane, start, end, m)?;
        let second = line(self.b, plane, self.uv(start)?, self.uv(end)?, m)?;
        let mut maximum = 0_f64;
        for k in 0..=8 {
            let t = f64::from(k) / 8.;
            let (x, y) = (first.evaluate(t)?, second.evaluate(t)?);
            for e in [
                distance(x.point, y.point),
                x.plane_residual,
                y.plane_residual,
            ] {
                if !e.is_finite() {
                    return Err(invalid("Nonfinite graph section residual"));
                }
                maximum = maximum.max(e);
            }
        }
        Ok(Component::Curve {
            first: Box::new(first),
            second: Box::new(second),
            max_sample_residual: maximum,
        })
    }
    fn emit(&self, out: &mut Output, result: impl FnOnce() -> Result<Component>) {
        let domain = || [surface_domain(self.a), surface_domain(self.b)].concat();
        if out.boxes_visited >= self.options.max_boxes {
            out.unresolved(domain(), UnresolvedReason::BudgetExceeded);
            return;
        }
        out.boxes_visited += 1;
        if let Ok(event) = result() {
            let error = match &event {
                Component::Point { residual, .. } => *residual,
                Component::Curve {
                    max_sample_residual,
                    ..
                }
                | Component::Overlap {
                    max_sample_residual,
                    ..
                } => *max_sample_residual,
            };
            if error <= self.options.distance_tolerance {
                out.components.push(event);
                return;
            }
        }
        out.unresolved(domain(), UnresolvedReason::NearCoincidence);
    }
    fn intersect(&self) -> Result<Option<Output>> {
        let h = self.height;
        let mut field = self.a.clone();
        let mut projection = self.a.clone();
        let mut difference = self.a.clone();
        let mut exact_difference = true;
        for (i, row) in field.control_points.iter_mut().enumerate() {
            for (j, p) in row.iter_mut().enumerate() {
                let [r, c] = self.aligned.indices(i, j);
                let (x, y) = (p[h], self.b.control_points[r][c][h]);
                projection.control_points[i][j][h] = 0.;
                *p = vec![x, y, 0.];
                let d = x - y;
                exact_difference &=
                    d.is_finite() && sum_sign(&[(x, 1.), (-y, 1.), (-d, 1.)]).is_eq();
                difference.control_points[i][j][h] = d;
            }
        }
        if ExactAffineChart::new(&projection).is_none() {
            return Ok(None);
        }
        let mut out = Output::default();
        if [false, true].into_iter().any(|positive| {
            field
                .control_points
                .iter()
                .flatten()
                .all(|p| if positive { p[0] > p[1] } else { p[0] < p[1] })
        }) {
            out.boxes_visited = 1;
            out.bernstein_excluded = 1;
            return Ok(Some(out));
        }
        if exact_difference && ExactAffineChart::new(&difference).is_some() {
            let mut normal = [0.; 3];
            normal[h] = 1.;
            let section = surface_plane(&difference, Plane { normal, offset: 0. }, self.options)?;
            if !section.unresolved.is_empty() {
                return Ok(None);
            }
            out.boxes_visited = section.boxes_visited;
            for event in section.components {
                self.emit(&mut out, || match event {
                    SurfacePlaneComponent::Curve {
                        trace: SurfaceTrace::Line { start, end, .. },
                        ..
                    } => self.branch(start, end, Some(1)),
                    SurfacePlaneComponent::Point(p) => self.point(p.uv),
                    SurfacePlaneComponent::Overlap { parameter_box, .. } => {
                        self.overlap(parameter_box)
                    }
                    _ => Err(invalid("Unexpected affine graph trace")),
                });
            }
            return Ok(Some(out));
        }
        let plane = Plane {
            normal: [1., -1., 0.],
            offset: 0.,
        };
        let Some(proof) = partition(&field, plane, self.options)? else {
            return Ok(None);
        };
        out.boxes_visited = proof.cells;
        let [u, v, x, y] = surface_domain(self.a);
        for (k, axis) in proof.axes.iter().enumerate() {
            if axis.bands.iter().any(|b| b.sign == 0) {
                return Ok(None);
            }
            for root in &axis.roots {
                let mut start = [u, x];
                let mut end = [v, y];
                start[k] = root.parameter;
                end[k] = root.parameter;
                self.emit(&mut out, || self.branch(start, end, multiplicity(root)));
            }
        }
        Ok(Some(out))
    }
}

pub(super) fn intersect(a: &Surface, b: &Surface, options: Options) -> Result<Option<Output>> {
    let mut charged = 0;
    let (aligned, height) = if let Some(pair) = alignment::find(a, b, options) {
        pair
    } else {
        let report = compare_parameterizations(
            a,
            b,
            options.max_boxes.min(1_000_000),
            (options.max_boxes as u64)
                .saturating_mul(128)
                .min(cad_predicates::MAX_WORK),
        )?;
        let Some(mapping) = report.mapping else {
            return Ok(None);
        };
        charged = report.cells;
        (Alignment::new(a, mapping), None)
    };
    let pair = Pair {
        a,
        b,
        aligned,
        options,
        height: height.unwrap_or(2),
    };
    if height.is_some() {
        return pair.intersect();
    }
    let remaining = options.max_boxes.saturating_sub(charged);
    if remaining == 0 {
        let mut out = Output {
            boxes_visited: charged,
            ..Output::default()
        };
        out.unresolved(
            [surface_domain(a), surface_domain(b)].concat(),
            UnresolvedReason::BudgetExceeded,
        );
        return Ok(Some(out));
    }
    let chart = certify_chart(a, remaining)?;
    if !chart.proven {
        return Ok(None);
    }
    let mut out = Output {
        boxes_visited: charged + chart.spans,
        ..Output::default()
    };
    pair.emit(&mut out, || pair.overlap(surface_domain(a)));
    Ok(Some(out))
}
