//! ISO 10303-42 trimmed_curve. trim_1 is always the start. Sense selects
//! traversal of the basis, not a permutation of the endpoint selectors.
use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};

enum Basis {
    Line {
        p: Vec<f64>,
        d: Vec<f64>,
    },
    Conic {
        center: Vec<f64>,
        x: Vec<f64>,
        y: Vec<f64>,
    },
    Spline(Curve),
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0_f64, |r, (x, y)| r.hypot(x - y))
}
fn trig(t: f64) -> (f64, f64) {
    let q = (t / FRAC_PI_2).round();
    if q.abs() <= 16. && t == q * FRAC_PI_2 {
        return [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)][(q as i32).rem_euclid(4) as usize];
    }
    (t.cos(), t.sin())
}
impl Basis {
    fn at(&self, t: f64, factor: f64) -> Result<Vec<f64>> {
        let p: Vec<_> = match self {
            Self::Line { p, d } => p.iter().zip(d).map(|(a, b)| b.mul_add(t, *a)).collect(),
            Self::Conic { center, x, y } => {
                let (cos, sin) = trig(t);
                center
                    .iter()
                    .zip(x)
                    .zip(y)
                    .map(|((c, a), b)| c + factor * (cos * a + sin * b))
                    .collect()
            }
            Self::Spline(c) => c.evaluate(t)?.point,
        };
        if !p.iter().all(|a| a.is_finite()) {
            return Err(refuse("Nonfinite STEP trimming point"));
        }
        Ok(p)
    }

    fn parameter(&self, target: &[f64], interior: bool) -> Result<f64> {
        match self {
            Self::Line { p, d } => {
                let i = (0..d.len())
                    .max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs()))
                    .ok_or_else(|| refuse("Empty LINE direction"))?;
                Ok((target[i] - p[i]) / d[i])
            }
            Self::Conic { center, x, y } => {
                // Use the true angular parameter of the conic. Its rational
                // quadratic representation has a different knot clock.
                let coordinate = |a: &Vec<f64>| {
                    let length = a.iter().fold(0_f64, |v, k| v.hypot(*k));
                    target
                        .iter()
                        .zip(center)
                        .zip(a)
                        .map(|((q, c), v)| ((q - c) / length) * (v / length))
                        .sum::<f64>()
                };
                Ok(coordinate(y).atan2(coordinate(x)))
            }
            Self::Spline(c) => {
                for t in c.domain() {
                    if distance(&self.at(t, 1.)?, target) <= DEFAULT_STEP_TOLERANCE_MM {
                        return Ok(t);
                    }
                }
                if interior {
                    isolate_curve_point(c, target)
                } else {
                    Err(refuse(
                        "TRIMMED_CURVE point selector is not an exact basis endpoint",
                    ))
                }
            }
        }
    }

    fn selector(
        &self,
        entities: &BTreeMap<usize, Entity>,
        v: &Value,
        dim: usize,
        scale: f64,
        interior: bool,
    ) -> Result<f64> {
        let items = list(v, "TRIMMED_CURVE trim selector")?;
        let (mut parameter, mut target) = (None, None);
        if !(1..=2).contains(&items.len()) {
            return Err(refuse("Expected one or two STEP trimming selectors"));
        }
        for item in items {
            let t = match item {
                Value::Ref(id) if target.is_none() => {
                    target = Some(point(entities, *id, dim, scale)?);
                    continue;
                }
                Value::Number(_) | Value::Integer(_) => number(item, "TRIMMED_CURVE parameter")?,
                Value::Call(name, args) if name == "PARAMETER_VALUE" && args.len() == 1 => {
                    number(&args[0], "PARAMETER_VALUE")?
                }
                _ => return Err(refuse("Invalid or duplicate STEP trim selector")),
            };
            if parameter.replace(t).is_some() {
                return Err(refuse("Duplicate STEP parameter selector"));
            }
        }
        let t = match (parameter, &target) {
            (Some(t), _) => t,
            (None, Some(q)) => self.parameter(q, interior)?,
            _ => return Err(refuse("Missing STEP trim selector")),
        };
        if !t.is_finite() {
            return Err(refuse("Nonfinite STEP trim parameter"));
        }
        if let Some(target) = target {
            let gap = distance(&self.at(t, 1.)?, &target);
            if !gap.is_finite() || gap > DEFAULT_STEP_TOLERANCE_MM {
                return Err(refuse(
                    "STEP point selector disagrees with its basis or parameter",
                ));
            }
        }
        Ok(t)
    }

    fn conic_arc(&self, start: f64, end: f64, sense: bool) -> Result<Curve> {
        let raw = if sense { end - start } else { start - end };
        // A bounded remainder avoids a nonterminating wrap when a large
        // parameter's ulp exceeds one revolution.
        if !raw.is_finite() || raw.abs() > TAU + 1e-10 || start.abs() > 1e8 || end.abs() > 1e8 {
            return Err(refuse(
                "TRIMMED_CURVE conic sweep exceeds one revolution or the parameter budget",
            ));
        }
        let sweep = if raw == 0. || raw.abs() >= TAU {
            TAU
        } else if raw < 0. {
            raw + TAU
        } else {
            raw
        };
        let width = if sense { sweep } else { -sweep };
        let pieces = (sweep / FRAC_PI_2).ceil().clamp(1., 4.) as usize;
        let mut cps = vec![self.at(start, 1.)?];
        let mut weights = vec![1.];
        let mut knots = vec![0.; 3];
        for i in 0..pieces {
            let step = width / pieces as f64;
            let mid = start + step * (i as f64 + 0.5);
            let w = (step / 2.).cos();
            let last = i + 1 == pieces;
            let t = if last {
                end
            } else {
                start + step * (i + 1) as f64
            };
            cps.push(self.at(mid, 1. / w)?);
            cps.push(self.at(t, 1.)?);
            weights.extend([w, 1.]);
            knots.extend([(i + 1) as f64; 2]);
        }
        knots.push(pieces as f64);
        let c = Curve {
            degree: 2,
            knots,
            control_points: cps,
            weights,
            periodic: false,
        };
        c.validate()?;
        Ok(c)
    }
}

pub(super) fn read(
    entities: &BTreeMap<usize, Entity>,
    a: &[Value],
    dim: usize,
    scale: f64,
    interior: bool,
) -> Result<Curve> {
    let [_, basis_id, first, second, direction, Value::Enum(master)] = a else {
        return Err(refuse(
            "TRIMMED_CURVE argument count or master representation",
        ));
    };
    if !matches!(master.as_str(), "PARAMETER" | "CARTESIAN" | "UNSPECIFIED") {
        return Err(refuse("Unknown STEP trimming preference"));
    }
    let id = one_ref(basis_id, "TRIMMED_CURVE basis")?;
    let (ty, b) = call(entities, id)?;
    let sense = boolean(direction, "TRIMMED_CURVE sense")?;
    let basis = match ty {
        "LINE" if b.len() == 3 => Basis::Line {
            p: point(entities, one_ref(&b[1], "LINE point")?, dim, scale)?,
            d: vector(entities, one_ref(&b[2], "LINE vector")?, dim, scale)?,
        },
        "CIRCLE" | "ELLIPSE" if b.len() == if ty == "CIRCLE" { 3 } else { 4 } => {
            let (center, x, y) = axis2(entities, one_ref(&b[1], "conic placement")?, dim, scale)?;
            let f = if dim == 3 { scale } else { 1. };
            let major = number(&b[2], "conic radius")? * f;
            let minor = if b.len() == 4 {
                number(&b[3], "ellipse minor radius")? * f
            } else {
                major
            };
            if !major.is_finite() || !minor.is_finite() || major <= 0. || minor <= 0. {
                return Err(refuse("Invalid STEP conic radii"));
            }
            Basis::Conic {
                center,
                x: x.into_iter().map(|x| x * major).collect(),
                y: y.into_iter().map(|y| y * minor).collect(),
            }
        }
        "B_SPLINE_CURVE_WITH_KNOTS" => {
            let c = if b.len() == 11 {
                curve_with_selectors(entities, id, dim, scale, interior)?
            } else {
                curve_v5(entities, id, dim, scale, interior)?
            };
            c.validate()?;
            Basis::Spline(c)
        }
        _ => {
            return Err(refuse(
                "TRIMMED_CURVE requires a line, conic or bounded spline basis",
            ));
        }
    };
    let t0 = basis.selector(entities, first, dim, scale, interior)?;
    let t1 = basis.selector(entities, second, dim, scale, interior)?;
    if matches!(basis, Basis::Conic { .. }) {
        return basis.conic_arc(t0, t1, sense);
    }
    if t0 == t1 || sense != (t0 < t1) {
        return Err(refuse(
            "Inconsistent TRIMMED_CURVE orientation or empty interval",
        ));
    }
    match basis {
        Basis::Line { .. } => Curve::from_polyline(vec![basis.at(t0, 1.)?, basis.at(t1, 1.)?]),
        Basis::Spline(c) => {
            let subset = nurbs_core::editing::exact_knot_insertion::restrict(
                &c,
                [t0.min(t1), t0.max(t1)],
                1_000_000,
            )?;
            let restricted = subset
                .curve
                .ok_or_else(|| refuse("Unrepresentable exact STEP spline trim"))?;
            if sense {
                Ok(restricted)
            } else {
                restricted.reverse()
            }
        }
        _ => Err(refuse("Unsupported STEP trim")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ARCS: &str = "#1=CARTESIAN_POINT('',(0.,0.));
#2=AXIS2_PLACEMENT_2D('',#1,$);
#3=ELLIPSE('',#2,3.,2.);
#4=CARTESIAN_POINT('',(3.,0.));
#5=CARTESIAN_POINT('',(0.,2.));";
    fn conic(selectors: &str) -> Result<Curve> {
        let e = parse(&format!(
            "{ARCS}#6=TRIMMED_CURVE('',#3,{selectors},.PARAMETER.);"
        ))?;
        curve_v5(&e, 6, 2, 1., true)
    }
    #[test]
    fn both_senses_keep_the_first_selector_and_choose_complementary_arcs() {
        for (sense, count, sign) in [("T", 3, 1.), ("F", 7, -1.)] {
            let c = conic(&format!("(#4,PARAMETER_VALUE(0.)),(#5),.{sense}.")).unwrap();
            assert_eq!(c.control_points.len(), count);
            assert_eq!(c.control_points.first().unwrap(), &[3., 0.]);
            assert_eq!(c.control_points.last().unwrap(), &[0., 2.]);
            let p = c.evaluate(0.5).unwrap().point;
            assert!(p[1] * sign > 0.);
            assert!(((p[0] / 3.).powi(2) + (p[1] / 2.).powi(2) - 1.).abs() < 1e-12);
        }
        assert!(conic("(#4,PARAMETER_VALUE(1.)),(#5),.F.").is_err());
        assert!(conic("(#4,#4),(#5),.T.").is_err());
        assert!(conic("(1.E100),(-1.E100),.T.").is_err());
        assert!(conic("(0.),(13.),.T.").is_err());
    }

    #[test]
    fn reversed_spline_interval_is_an_exact_restriction() {
        let graph = "#1=CARTESIAN_POINT('',(0.,0.));
#2=CARTESIAN_POINT('',(2.,2.));
#3=CARTESIAN_POINT('',(4.,0.));
#4=B_SPLINE_CURVE_WITH_KNOTS('',2,(#1,#2,#3),.UNSPECIFIED.,.F.,.F.,(3,3),(0.,1.),.UNSPECIFIED.);
#5=TRIMMED_CURVE('',#4,(PARAMETER_VALUE(0.75)),(PARAMETER_VALUE(0.25)),.F.,.PARAMETER.);";
        let read = |s: &str| curve_v5(&parse(s)?, 5, 2, 1., true);
        let c = read(graph).unwrap();
        let d = c.domain();
        for i in 0..=8 {
            let h = i as f64 / 8.;
            let t = 0.75 - 0.5 * h;
            assert_eq!(
                c.evaluate(d[0] + h * (d[1] - d[0])).unwrap().point,
                [4. * t, 4. * t * (1. - t)]
            );
        }
        assert!(read(&graph.replace("(0.75)", "(1.25)")).is_err());
        assert!(read(&graph.replace("'',#4,", "'',#5,")).is_err());
    }
}
