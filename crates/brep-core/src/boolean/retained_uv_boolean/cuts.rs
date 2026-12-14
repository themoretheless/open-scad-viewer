//! Intersect one unwrapped UV segment with the carrier's knot grid on its
//! original binary64 leaves. Opposite traversals give identical vertices.
use super::*;
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive, Zero};

type Uv = [f64; 2];

fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| refused("Non-finite retained UV coordinate"))
}
fn f(x: Q) -> Result<f64> {
    x.to_f64()
        .filter(|t| t.is_finite())
        .ok_or_else(|| refused("Retained UV coordinate exceeds binary64 range"))
}

pub(super) fn vertices(s: &Surface, a: Uv, b: Uv, max_segments: usize) -> Result<Vec<Uv>> {
    let x = [q(a[0])?, q(a[1])?];
    let d = [q(b[0])? - &x[0], q(b[1])? - &x[1]];
    let mut cuts = BTreeSet::<Q>::new();
    for (axis, knots) in [&s.knots_u, &s.knots_v].into_iter().enumerate() {
        if d[axis].is_zero() {
            continue;
        }
        let periodic = [s.periodic_u, s.periodic_v][axis];
        let [lo, hi] = surface_uv_domains(s)[axis];
        let period = q(hi)? - q(lo)?;
        let mut prev = None;
        for &k in knots {
            if prev == Some(k) || k < lo || k > hi {
                continue;
            }
            prev = Some(k);
            let v = q(k)?;
            let mut knot = if periodic {
                let shift = ((q(a[axis].min(b[axis]))? - &v) / &period).ceil();
                v + shift * &period
            } else {
                v
            };
            let end = q(a[axis].max(b[axis]))?;
            while knot < end {
                let t = (&knot - &x[axis]) / &d[axis];
                if t > Q::zero() && t < Q::one() {
                    cuts.insert(t);
                    if cuts.len() >= max_segments {
                        return Err(Error::new(
                            "BREP_RESOURCE_LIMIT",
                            "Too many retained UV knot crossings",
                        ));
                    }
                }
                if !periodic {
                    break;
                }
                knot += &period;
            }
        }
    }
    let mut out = Vec::with_capacity(cuts.len() + 2);
    out.push(a);
    for t in cuts {
        out.push([f(&x[0] + &d[0] * &t)?, f(&x[1] + &d[1] * t)?]);
    }
    out.push(b);
    if out.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(refused("UV knot crossings collapse at binary64 precision"));
    }
    Ok(out)
}
