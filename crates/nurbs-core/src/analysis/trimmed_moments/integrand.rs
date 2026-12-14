//! A Green primitive on one original knot rectangle. For v=v(t) and
//! u=s L(t) in local unit coordinates the signed weight is L(t) v'(t).
//! L is either one (complete strip) or the local boundary u coordinate.
use super::{
    I, Result,
    jet::{Jet, ONE, ZERO, horner},
};

pub(super) type Values = [I; 11];
const UNIT: I = I { lo: 0., hi: 1. };

pub(super) struct Chart {
    pub area: Option<super::jacobian::Area>,
    pub net: Vec<Vec<[I; 4]>>,
    pub weights: I,
    pub reversed: bool,
    pub reduced: [Option<super::poles::Reduced>; 2],
}
pub(super) struct Strip {
    pub chart: usize,
    pub path: Vec<[I; 3]>,
    pub weights: I,
    /// During certified isolation of a nonlinear crossing a small final
    /// strip may be clipped at either boundary. Use range bounds only.
    pub clipped: bool,
}

fn coordinate<const N: usize, const M: usize>(
    net: &[Vec<[I; M]>],
    k: usize,
    u: Jet<N>,
    v: Jet<N>,
) -> Result<[Jet<N>; 3]> {
    let mut val = Jet::constant(ZERO);
    let mut du = val;
    let mut dv = val;
    for row in net.iter().rev() {
        let (term, dt) = horner(row.iter().map(|pole| pole[k]), v)?;
        du = du.mul(u)?.add(val)?;
        dv = dv.mul(u)?.add(dt)?;
        val = val.mul(u)?.add(term)?;
    }
    Ok([val, du, dv])
}

fn clip<const N: usize>(p: Jet<N>, clipped: bool) -> Result<Jet<N>> {
    if !clipped {
        return p.limit(UNIT);
    }
    // A clipped strip never calls the derivative rule.
    let r = p.0[0];
    Ok(Jet::constant(I::new(
        r.lo.clamp(0., 1.),
        r.hi.clamp(0., 1.),
    )?))
}

fn parameters<const N: usize>(strip: &Strip, s: Jet<N>, t: Jet<N>) -> Result<[Jet<N>; 3]> {
    let path = |k: usize| horner(strip.path.iter().map(|p| p[k]), t);
    let (w, dw) = path(2)?;
    let w = w.limit(strip.weights)?;
    let width = clip(path(0)?.0.div(w)?, strip.clipped)?;
    let (y, dy) = path(1)?;
    let v = y.div(w)?;
    let dv = dy.sub(v.mul(dw)?)?.div(w)?;
    let mut factor = width.mul(dv)?;
    if strip.clipped {
        factor = factor.mul(Jet::constant(UNIT))?;
    }
    Ok([s.mul(width)?.limit(UNIT)?, clip(v, strip.clipped)?, factor])
}

fn dot<const N: usize>(x: [Jet<N>; 3], y: [Jet<N>; 3]) -> Result<Jet<N>> {
    x[0].mul(y[0])?.add(x[1].mul(y[1])?)?.add(x[2].mul(y[2])?)
}

fn deflate<const N: usize>(
    reduced: &super::poles::Reduced,
    [t, s]: [Jet<N>; 2],
    [w, ws]: [Jet<N>; 2],
    derivative: &mut [Jet<N>; 3],
    weight: &mut Jet<N>,
) -> Result<()> {
    for (k, d) in derivative.iter_mut().enumerate() {
        let [x, _, xs] = coordinate(&reduced.net, k, t, s)?;
        *d = xs.sub(x.div(w)?.mul(ws)?)?.div(w)?;
    }
    if reduced.factors[0] {
        *weight = weight.mul(t)?;
    }
    if reduced.factors[1] {
        *weight = weight.mul(Jet::constant(ONE).sub(t)?)?;
    }
    Ok(())
}

pub(super) fn evaluate<const N: usize>(
    chart: &Chart,
    strip: &Strip,
    domain: [I; 2],
    axis: Option<usize>,
) -> Result<([Jet<N>; 11], bool)> {
    let s = Jet::variable(domain[0], axis == Some(0));
    let t = Jet::variable(domain[1], axis == Some(1));
    let [u, v, weight] = parameters(strip, s, t)?;
    let [w, wu, wv] = coordinate(&chart.net, 3, u, v)?;
    let w = w.limit(chart.weights)?;
    let mut x = [Jet::constant(ZERO); 3];
    let mut du = x;
    let mut dv = x;
    for k in 0..3 {
        let [value, a, b] = coordinate(&chart.net, k, u, v)?;
        x[k] = value.div(w)?;
        du[k] = a.sub(x[k].mul(wu)?)?.div(w)?;
        dv[k] = b.sub(x[k].mul(wv)?)?.div(w)?;
    }
    let mut weight = weight;
    if let Some(q) = &chart.reduced[0] {
        deflate(q, [u, v], [w, wv], &mut dv, &mut weight)?;
    }
    if let Some(q) = &chart.reduced[1] {
        deflate(q, [v, u], [w, wu], &mut du, &mut weight)?;
    }
    let mut normal = x;
    for (k, n) in normal.iter_mut().enumerate() {
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        *n = du[a].mul(dv[b])?.sub(du[b].mul(dv[a])?)?;
    }
    let mut values = [Jet::constant(ZERO); 11];
    let direct = || dot(normal, normal)?.sqrt();
    let (jac, regular) = if N > 1
        && let Some(area) = &chart.area
        && let Ok((alternate, true)) = area.jacobian(u, v, w)
    {
        // Independently computed enclosures of the same derivatives.
        // On distorted nets the local cross product can be tighter.
        if let Ok((mut d, true)) = direct() {
            for (x, y) in d.0.iter_mut().zip(alternate.0) {
                *x = I::new(x.lo.max(y.lo), x.hi.min(y.hi))?;
            }
            (d, true)
        } else {
            (alternate, true)
        }
    } else {
        direct()?
    };
    values[0] = jac.mul(weight)?;
    let mut flux = dot(x, normal)?.mul(weight)?;
    if chart.reversed {
        flux = flux.mul(Jet::constant(I::point(-1.)))?;
    }
    // For a homogeneous monomial m of degree d, div(x m) = (3+d) m.
    let factor = |n| ONE.div(I::point(n)).map(Jet::constant);
    values[1] = flux.mul(factor(3.)?)?;
    let first = flux.mul(factor(4.)?)?;
    let second = flux.mul(factor(5.)?)?;
    for i in 0..3 {
        values[i + 2] = first.mul(x[i])?;
        values[i + 5] = second.mul(x[i])?.mul(x[i])?;
    }
    for (i, (a, b)) in [(0, 1), (0, 2), (1, 2)].into_iter().enumerate() {
        values[i + 8] = second.mul(x[a])?.mul(x[b])?;
    }
    Ok((values, regular))
}
