//! Intersection of exposed points, trimmed generators, coincident rational
//! edges and complete finite plane patches. A curved interval that needs
//! further clipping is rejected as a whole.
use super::*;
use Geometry::*;

fn coords([o, u, v]: &[P; 3], p: &P) -> Result<[Q; 2]> {
    let r = sub(p, o);
    let n = cross(u, v);
    ensure(
        dot(&r, &n).is_zero(),
        "Exposed point left the support plane",
    )?;
    let d = dot(&n, &n);
    Ok([dot(&cross(&r, v), &n) / &d, dot(&cross(u, &r), &n) / d])
}

fn controls(g: &Geometry) -> Result<Vec<P>> {
    match g {
        Point(x) => Ok(vec![x.clone()]),
        Segment(a, b) => Ok(vec![a.clone(), b.clone()]),
        Arc(c) => c.control_points.iter().map(|p| point(p)).collect(),
        Rectangle(_) => Err(error(
            "Two planar regions need face coincidence classification",
        )),
    }
}

pub(super) fn contained(g: &Geometry, patch: &Geometry) -> Result<bool> {
    let Rectangle(frame) = patch else {
        return Err(error("Expected an affine support"));
    };
    for p in controls(g)? {
        if !coords(frame, &p)?.iter().all(unit) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn interval(a: &P, b: &P, lo: Q, hi: Q) -> Option<Geometry> {
    if lo > hi {
        return None;
    }
    let p = blend(a, b, &lo);
    if lo == hi {
        Some(Point(p))
    } else {
        Some(Segment(p, blend(a, b, &hi)))
    }
}
fn clip(g: &Geometry, frame: &[P; 3]) -> Result<Option<Geometry>> {
    match g {
        Point(p) => Ok(coords(frame, p)?.iter().all(unit).then(|| g.clone())),
        Segment(a, b) => {
            let mut low = Q::zero();
            let mut high = Q::one();
            for (x, y) in coords(frame, a)?.into_iter().zip(coords(frame, b)?) {
                let d = y - &x;
                if d.is_zero() {
                    if !unit(&x) {
                        return Ok(None);
                    }
                } else {
                    let l = -&x / &d;
                    let r = (Q::one() - x) / d;
                    let (l, r) = if l <= r { (l, r) } else { (r, l) };
                    low = low.max(l);
                    high = high.min(r);
                }
            }
            Ok(interval(a, b, low, high))
        }
        Arc(_) => {
            let uv = controls(g)?
                .iter()
                .map(|p| coords(frame, p))
                .collect::<Result<Vec<_>>>()?;
            if uv.iter().flatten().all(unit) {
                return Ok(Some(g.clone()));
            }
            for k in 0..2 {
                if uv.iter().all(|p| p[k].is_negative()) || uv.iter().all(|p| p[k] > Q::one()) {
                    return Ok(None);
                }
            }
            Err(error("Supporting arc needs certified rim clipping"))
        }
        Rectangle(_) => Err(error(
            "Planar area contact requires face coincidence classification",
        )),
    }
}
fn segment_pair(a: &P, b: &P, c: &P, d: &P) -> Result<Option<Geometry>> {
    let u = sub(b, a);
    let v = sub(d, c);
    let normal = cross(&u, &v);
    let n2 = dot(&normal, &normal);
    if n2.is_zero() {
        let s = parameter(c, a, b)?;
        if blend(a, b, &s) != *c {
            return Ok(None);
        }
        let t = parameter(d, a, b)?;
        let (s, t) = if s <= t { (s, t) } else { (t, s) };
        return Ok(interval(a, b, s.max(Q::zero()), t.min(Q::one())));
    }
    let t = dot(&cross(&sub(c, a), &v), &normal) / n2;
    let p = blend(a, b, &t);
    Ok((unit(&t) && on_segment(&p, c, d)?).then_some(Point(p)))
}

fn common(a: &Geometry, b: &Geometry) -> Result<Option<Geometry>> {
    match (a, b) {
        (Rectangle(frame), other) | (other, Rectangle(frame)) => return clip(other, frame),
        (Point(x), Point(y)) => return Ok((x == y).then(|| Point(x.clone()))),
        (Point(p), Segment(x, y)) | (Segment(x, y), Point(p)) => {
            return Ok(on_segment(p, x, y)?.then(|| Point(p.clone())));
        }
        (Segment(x, y), Segment(u, v)) => return segment_pair(x, y, u, v),
        (Arc(x), Arc(y)) if x == y || x == &y.reverse()? => return Ok(Some(a.clone())),
        _ => {}
    }
    let x = controls(a)?;
    let y = controls(b)?;
    for k in 0..3 {
        if x.iter().all(|p| y.iter().all(|q| p[k] < q[k]))
            || x.iter().all(|p| y.iter().all(|q| p[k] > q[k]))
        {
            return Ok(None);
        }
    }
    for (p, poly) in [(&x, &y), (&y, &x)] {
        if p.len() == 1 && (poly.first() == p.first() || poly.last() == p.first()) {
            return Ok(Some(Point(p[0].clone())));
        }
    }
    Err(error(
        "Curved supports need an independent complete curve intersection",
    ))
}
fn publish(g: Geometry, left: &Atom, right: &Atom) -> Result<Contact> {
    let (point, curve, rounding_upper_mm) = match g {
        Point(p) => {
            let (p, e) = rounded(&p)?;
            (p, None, e)
        }
        Segment(a, b) => {
            let ((x, e), (y, f)) = (rounded(&a)?, rounded(&b)?);
            ensure(x != y, "A distinct contact interval collapsed in storage")?;
            (
                x,
                Some(Curve::from_polyline(vec![x.to_vec(), y.to_vec()])?),
                e.max(f),
            )
        }
        Arc(c) => (rounded(&point(&c.control_points[0])?)?.0, Some(c), 0.),
        Rectangle(_) => return Err(error("Expected at most a one-dimensional contact")),
    };
    let orders = [left.order, right.order];
    let multiplicity = orders
        .iter()
        .flatten()
        .min()
        .copied()
        .ok_or_else(|| error("Missing contact order"))?;
    Ok(Contact {
        point,
        curve,
        source: [left.source, right.source],
        orders,
        multiplicity,
        rounding_upper_mm,
    })
}
pub(super) fn intersect(a: Vec<Atom>, b: Vec<Atom>, budget: &mut Budget) -> Result<Vec<Contact>> {
    let mut contacts = vec![];
    let cost = |g: &Geometry| {
        if let Arc(c) = g {
            c.control_points.len()
        } else {
            2
        }
    };
    for x in &a {
        for y in &b {
            budget.charge(cost(&x.geometry) * cost(&y.geometry))?;
            if let Some(piece) = common(&x.geometry, &y.geometry)? {
                contacts.push(publish(piece, x, y)?);
            }
        }
    }
    Ok(contacts)
}
