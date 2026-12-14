use super::{Q, Result, ensure, error};
use num_traits::{One, Signed, ToPrimitive};
pub(super) type P = [Q; 3];

pub(super) fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| error("Nonfinite support input"))
}
pub(super) fn point(p: &[f64]) -> Result<P> {
    let [x, y, z] = p else {
        return Err(error("Expected a spatial pole"));
    };
    Ok([q(*x)?, q(*y)?, q(*z)?])
}
pub(super) fn number(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| error("Unsupported contact range"))
}
pub(super) fn down(x: &Q) -> Result<f64> {
    let v = number(x)?;
    Ok(if q(v)? > *x { v.next_down() } else { v })
}
pub(super) fn rounded(p: &P) -> Result<([f64; 3], f64)> {
    let x = [number(&p[0])?, number(&p[1])?, number(&p[2])?];
    let err = sub(p, &point(&x)?).into_iter().map(|x| x.abs()).sum::<Q>();
    let f = number(&err)?;
    Ok((x, if q(f)? < err { f.next_up() } else { f }))
}
pub(super) fn direction(n: &P) -> Result<[f64; 3]> {
    let scale = n
        .iter()
        .map(Signed::abs)
        .max()
        .ok_or_else(|| error("Missing normal"))?;
    let unit = std::array::from_fn(|i| &n[i] / &scale);
    Ok(rounded(&unit)?.0)
}
pub(super) fn sub(a: &P, b: &P) -> P {
    std::array::from_fn(|i| &a[i] - &b[i])
}
pub(super) fn dot(a: &P, b: &P) -> Q {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
pub(super) fn cross(a: &P, b: &P) -> P {
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        &a[j] * &b[k] - &a[k] * &b[j]
    })
}
pub(super) fn blend(a: &P, b: &P, t: &Q) -> P {
    std::array::from_fn(|i| &a[i] + (&b[i] - &a[i]) * t)
}
pub(super) fn unit(t: &Q) -> bool {
    !t.is_negative() && *t <= Q::one()
}
pub(super) fn parameter(p: &P, a: &P, b: &P) -> Result<Q> {
    let d = sub(b, a);
    let length = dot(&d, &d);
    ensure(length.is_positive(), "Zero-length contact segment")?;
    Ok(dot(&sub(p, a), &d) / length)
}
pub(super) fn on_segment(p: &P, a: &P, b: &P) -> Result<bool> {
    let t = parameter(p, a, b)?;
    Ok(unit(&t) && blend(a, b, &t) == *p)
}
