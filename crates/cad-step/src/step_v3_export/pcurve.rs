//! A STEP pcurve follows curve_3d even when the loop traverses that edge
//! backwards. Share only geometrically and parametrically identical splines.
use super::*;
use std::borrow::Cow;
use std::collections::HashMap;

pub(crate) const NEGATED_PARAMETER: &str = "OSCAD_PARAMETER_NEGATED/1";

/// When reflecting about the domain midpoint would collapse two knots or
/// alter an authored knot on re-import, use t -> -t. This clock is exact
/// for every finite binary64 knot. Other readers see a regular STEP spline.
pub(crate) fn negate_parameter(c: &Curve) -> Result<Curve> {
    let mut pc = c.clone();
    pc.knots = c.knots.iter().rev().map(|x| -*x).collect();
    pc.weights.reverse();
    pc.control_points.reverse();
    pc.validate()?;
    Ok(pc)
}

fn oriented(c: &Coedge, ap242: bool) -> Result<(Cow<'_, Curve>, &'static str)> {
    if !ap242 || !c.reversed {
        return Ok((Cow::Borrowed(&c.pcurve), ""));
    }
    let pc = &c.pcurve;
    let [a, b] = pc.domain();
    let reflect = |x: f64| {
        if x == a {
            b
        } else if x == b {
            a
        } else {
            a + b - x
        }
    };
    if pc.knots.iter().any(|&k| reflect(reflect(k)) != k) {
        return Ok((Cow::Owned(negate_parameter(pc)?), NEGATED_PARAMETER));
    }
    let pc = c.pcurve.reverse()?;
    Ok((Cow::Owned(pc), ""))
}

#[derive(Default)]
pub(super) struct Curves<'a>(HashMap<u64, Vec<(usize, Cow<'a, Curve>)>>);
impl<'a> Curves<'a> {
    pub(super) fn emit(
        &mut self,
        w: &mut Writer,
        c: &'a Coedge,
        context: Option<usize>,
        share: bool,
        world_sense: bool,
    ) -> Result<usize> {
        let (curve, label) = oriented(c, world_sense)?;
        let emit = |w: &mut Writer, c: &Curve| {
            if context.is_some() {
                emit_curve_v5(w, c)
            } else {
                emit_curve(w, c)
            }
        };
        let id = if share {
            let bucket = self.0.entry(curve_fingerprint(&curve)).or_default();
            if let Some((id, _)) = bucket
                .iter()
                .find(|(_, old)| curve_structurally_equal(old, &curve))
            {
                *id
            } else {
                let id = emit(w, &curve);
                bucket.push((id, curve));
                id
            }
        } else {
            emit(w, &curve)
        };
        Ok(match context {
            Some(context) => w.emit(format!(
                "DEFINITIONAL_REPRESENTATION('{label}',(#{id}),#{context})"
            )),
            None => id,
        })
    }
}
