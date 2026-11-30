//! Intersection of a capped profile rim with the second bounded rational wall.
use super::*;
use num_traits::Signed;

type Quad = [Q; 3];
type Span = [Q; 2];

fn evaluate(p: &Quad, t: &Q) -> Q {
    (&p[2] * t + &p[1]) * t + &p[0]
}
fn product(a: &Quad, b: &Quad) -> [Q; 5] {
    let mut out = std::array::from_fn(|_| Q::zero());
    for i in 0..3 {
        for j in 0..3 {
            out[i + j] += &a[i] * &b[j]
        }
    }
    out
}
fn span(a: Q, b: Q) -> Span {
    if a <= b {
        [a, b]
    } else {
        [b, a]
    }
}
fn affine(s: &Span, k: &Q, h: &Q) -> Span {
    span(&s[0] * k + h, &s[1] * k + h)
}
pub(super) fn outward(s: &Span) -> Result<[f64; 2]> {
    let mut v = [0.; 2];
    for i in 0..2 {
        let x = s[i]
            .to_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| unproved("Port coordinate overflow"))?;
        v[i] = if i == 0 && q(x) > s[i] {
            x.next_down()
        } else if i == 1 && q(x) < s[i] {
            x.next_up()
        } else {
            x
        };
    }
    Ok(v)
}

/// All transverse-wall contacts on each of A's two cap rims. Each returned
/// interval contains one physical point. Ambiguous shore or end-cap contacts
/// require a separate incidence proof.
pub fn independent_profile_cap_ports(
    a: &Model,
    b: &Model,
) -> Result<Option<[Vec<[[f64; 2]; 3]>; 2]>> {
    Ok(independent_profile_cap_contacts(a, b)?.map(|caps| {
        caps.map(|contacts| contacts.into_iter().map(|contact| contact.point).collect())
    }))
}

#[derive(Clone, Debug)]
pub struct IndependentCapContact {
    pub point: [[f64; 2]; 3],
    /// Order of the substituted wall equation along the regular cap rim.
    pub multiplicity: usize,
    /// Index in this cap's contact array at the end of the outgoing CCW arc.
    /// Absent when an end plane of B can cut the arc.
    pub next_rim_contact: Option<usize>,
    /// Destination [cap, contact] when the outgoing CCW wall intersection
    /// reaches another cap contact while remaining inside both finite bodies.
    pub next_wall_contact: Option<[usize; 2]>,
    positive_shore: bool,
    /// Before and after in counterclockwise rim order viewed from +Z.
    pub rim_inside_second: [bool; 2],
    /// Which of the two incident wall/wall half-branches enter A's axial interval.
    /// Entries follow the same angular order as rim_inside_second.
    pub branch_inside_first: [bool; 2],
}

pub(super) fn simple_cap_ports(a: &Model, b: &Model) -> Result<Option<[Vec<[[f64; 2]; 3]>; 2]>> {
    let Some(caps) = independent_profile_cap_contacts(a, b)? else {
        return Ok(None);
    };
    if caps.iter().flatten().any(|c| c.multiplicity != 1) {
        return Ok(None);
    }
    Ok(Some(caps.map(|contacts| {
        contacts.into_iter().map(|c| c.point).collect()
    })))
}

pub fn independent_profile_cap_contacts(
    a: &Model,
    b: &Model,
) -> Result<Option<[Vec<IndependentCapContact>; 2]>> {
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, axis)) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    if axis[0].is_zero() {
        return Ok(None); // Parallel axes do not give two wall graphs in z.
    }
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    let w = q(pa.weight);
    let ra = q(pa.radius);
    let rb = q(pb.radius);
    let den = [q(1.), q(2.) * (&w - q(1.)), q(2.) * (q(1.) - &w)];
    let x = [
        ra.clone(),
        q(2.) * &ra * (&w - q(1.)),
        &ra * (q(1.) - q(2.) * &w),
    ];
    let y = [q(0.), q(2.) * &w * &ra, &ra * (q(1.) - q(2.) * &w)];
    let factor = q(4.) * q(pb.weight) * q(pb.weight);
    let mut ports: [Vec<IndependentCapContact>; 2] = Default::default();
    for (cap, height) in pa.ends.into_iter().enumerate() {
        let z = q(height);
        for sx in [-1., 1.] {
            for shore in [-1., 1.] {
                // Substitute the first rational quadrant into the implicit conic
                // of B. Clearing the positive denominator gives a quartic.
                let n: Quad = std::array::from_fn(|i| {
                    q(shore) * (-&axis[1] * q(sx) * &x[i] + &axis[0] * &z * &den[i])
                });
                let middle = std::array::from_fn(|i| &n[i] + &y[i] - &rb * &den[i]);
                let dx = std::array::from_fn(|i| &rb * &den[i] - &n[i]);
                let dy = std::array::from_fn(|i| &rb * &den[i] - &y[i]);
                let p = product(&middle, &middle);
                let r = product(&dx, &dy);
                let polynomial = (0..5).map(|i| &p[i] - &factor * &r[i]).collect();
                let census = ss::QualifiedSsAlgebraicRootCensus::isolate(
                    polynomial,
                    [q(0.), q(1.)],
                    Default::default(),
                )?;
                for root in census.roots() {
                    let t = root.enclose(48, Default::default())?.bounds;
                    let range = |num: &Quad| {
                        let f = |u: &Q| evaluate(num, u) / evaluate(&den, u);
                        span(f(&t[0]), f(&t[1]))
                    };
                    let xs = affine(&range(&x), &q(sx), &q(0.));
                    let ys = range(&y);
                    let ns = affine(&xs, &(-q(shore) * &axis[1]), &(q(shore) * &axis[0] * &z));
                    let axial = affine(&xs, &axis[0], &(&axis[1] * &z));
                    if ns[1] < q(0.)
                        || ns[0] > rb
                        || ys[0] > rb
                        || &ns[1] + &ys[1] < rb
                        || axial[1] < q(pb.ends[0])
                        || axial[0] > q(pb.ends[1])
                    {
                        continue;
                    }
                    if t[0] <= q(0.)
                        || t[1] >= q(1.)
                        || ns[0] <= q(0.)
                        || ns[1] >= rb
                        || ys[1] >= rb
                        || &ns[0] + &ys[0] <= rb
                        || axial[0] <= q(pb.ends[0])
                        || axial[1] >= q(pb.ends[1])
                    {
                        return Err(unproved("Cap port overlaps a quadrant or end-cap boundary"));
                    }
                    let xp = outward(&xs)?;
                    let yp = outward(&ys)?;
                    let multiplicity = root.multiplicity()?;
                    // On this regular conic shore F<0 is the material side.
                    // Isolator endpoints bracket only this root. For a rational
                    // point isolator the first nonzero Taylor term gives both signs.
                    let mut coefficients = census.polynomial().to_vec();
                    let eval = |p: &[Q], u: &Q| p.iter().rev().fold(Q::zero(), |v, k| v * u + k);
                    let after = if t[0] == t[1] {
                        for _ in 0..multiplicity {
                            coefficients = coefficients
                                .iter()
                                .enumerate()
                                .skip(1)
                                .map(|(i, v)| v * Q::from_integer(i.into()))
                                .collect();
                        }
                        eval(&coefficients, &t[1])
                    } else {
                        eval(&coefficients, &t[1])
                    };
                    if after.is_zero() {
                        return Err(unproved("Unresolved one-sided cap sign"));
                    }
                    let inside_after = after < Q::zero();
                    let inside_before = inside_after ^ (multiplicity % 2 == 1);
                    for span in [[-yp[1], -yp[0]], yp] {
                        let rim_inside_second = if (sx > 0.) == (span[0] > 0.) {
                            [inside_before, inside_after]
                        } else {
                            [inside_after, inside_before]
                        };
                        // F increases in |n| on the accepted quadrant. Moving z
                        // changes n with slope c, so its orientation also determines
                        // which side of the cap contains the continuing SS branch.
                        let branch_inside_first =
                            rim_inside_second.map(|inside| (inside == (shore > 0.)) ^ (cap == 1) ^ axis[0].is_negative());
                        ports[cap].push(IndependentCapContact {
                            point: [xp, span, [height; 2]],
                            multiplicity,
                            next_rim_contact: None,
                            next_wall_contact: None,
                            positive_shore: shore > 0.,
                            rim_inside_second,
                            branch_inside_first,
                        });
                    }
                }
            }
        }
        ports[cap].sort_by(|a, b| {
            a.point[0][0]
                .total_cmp(&b.point[0][0])
                .then(a.point[1][0].total_cmp(&b.point[1][0]))
        });
        let center = &axis[1] * &z;
        let reach = axis[0].abs() * &ra;
        if &center - &reach > q(pb.ends[0]) && center + reach < q(pb.ends[1]) {
            connect_cap_rim(&mut ports[cap])?;
        }
    }
    // If A is narrower in y, the two shores of B are disjoint single-valued
    // graphs in z around A's entire rim. An axial extremum of B on the prism
    // occurs at an end of A, at x = +/-ra. Exclude cuts by either end of B.
    let reach = axis[0].abs() * &ra;
    if ra < rb && pa.ends.iter().all(|&h| {
        let center = &axis[1] * q(h);
        &center - &reach > q(pb.ends[0]) && center + &reach < q(pb.ends[1])
    }) {
        connect_wall_branches(&mut ports)?;
    }
    Ok(Some(ports))
}

fn connect_wall_branches(caps: &mut [Vec<IndependentCapContact>; 2]) -> Result<()> {
    for positive in [false, true] {
        let mut events = Vec::new();
        for (cap, contacts) in caps.iter().enumerate() {
            for (index, contact) in contacts.iter().enumerate() {
                if contact.positive_shore == positive {
                    events.push(([cap,index], contact.point, contact.branch_inside_first));
                }
            }
        }
        events.sort_by(|(_,a,_),(_,b,_)| rim_order(a,b));
        for (from,to) in events.iter().zip(events.iter().cycle().skip(1)) {
            if from.0 != to.0 && !separate_on_rim(&from.1,&to.1) {
                return Err(unproved("Overlapping wall branch contact isolators"));
            }
            if from.2[1] != to.2[0] {
                return Err(unproved("Inconsistent axial material along wall branch"));
            }
            if from.2[1] {
                caps[from.0[0]][from.0[1]].next_wall_contact = Some(to.0);
            }
        }
    }
    Ok(())
}

fn rim_order(a: &[[f64;2];3], b: &[[f64;2];3]) -> std::cmp::Ordering {
    let upper = a[1][0] > 0.;
    (b[1][0] > 0.).cmp(&upper).then_with(|| {
        let cmp = a[0][0].total_cmp(&b[0][0]);
        if upper { cmp.reverse() } else { cmp }
    })
}

fn separate_on_rim(a: &[[f64;2];3], b: &[[f64;2];3]) -> bool {
    (a[1][0] > 0.) != (b[1][0] > 0.) || a[0][1] < b[0][0] || b[0][1] < a[0][0]
}

/// On the upper half the strictly convex quadrant profile runs from right to
/// left. On the lower half it runs back to the right across the periodic seam.
fn connect_cap_rim(contacts: &mut [IndependentCapContact]) -> Result<()> {
    let mut order: Vec<_> = (0..contacts.len()).collect();
    order.sort_by(|&i, &j| rim_order(&contacts[i].point, &contacts[j].point));
    for (&i, &j) in order.iter().zip(order.iter().cycle().skip(1)) {
        let a = &contacts[i];
        let b = &contacts[j];
        if i != j && !separate_on_rim(&a.point,&b.point) {
            return Err(unproved("Overlapping cap rim contact isolators"));
        }
        if a.rim_inside_second[1] != b.rim_inside_second[0] {
            return Err(unproved("Inconsistent material along cap rim"));
        }
        contacts[i].next_rim_contact = Some(j);
    }
    Ok(())
}

/// Select complete source shells when A's cap rims certify containment in B.
/// A closed positive-weight quadrant bounds a convex disk. Its full prism
/// is the convex hull of its end rims, and B is itself convex.
pub fn contained_profile_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
    swapped: bool,
    tolerance: f64,
) -> Result<Option<(Model, [f64; 2])>> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid containment volume tolerance"));
    }
    if !matches!(operation, "intersection" | "union" | "difference" | "xor") {
        return Ok(None);
    }
    let Some((pa, pb)) = contained_profiles(a, b)? else {
        return Ok(None);
    };
    if operation == "xor" || (operation == "difference" && swapped) {
        let outer = pb.volume_enclosure(tolerance / 4.)?;
        let inner = pa.volume_enclosure(tolerance / 4.)?;
        let volume = outward(&[&outer[0] - &inner[1], &outer[1] - &inner[0]])?;
        if volume[0] <= 0. || (volume[1] - volume[0]).next_up() > tolerance {
            return Err(unproved("Cavity volume tolerance exceeded"));
        }
        // The containment proof permits isolated contacts between closures.
        // The inner shell retains its own topology with reversed material side.
        let cavity = crate::imprint_pipeline::cavity(b, a, a.tolerance_mm.max(b.tolerance_mm))?;
        return Ok(Some((cavity, volume)));
    }
    if operation == "difference" {
        return Ok(Some((
            Model::empty(a.tolerance_mm.max(b.tolerance_mm))?,
            [0.; 2],
        )));
    }
    let (model, p) = if operation == "union" {
        (b, pb)
    } else {
        (a, pa)
    };
    let bounds = outward(&p.volume_enclosure(tolerance / 2.)?)?;
    if (bounds[1] - bounds[0]).next_up() > tolerance {
        return Err(unproved("Containment volume tolerance exceeded"));
    }
    Ok(Some((model.clone(), bounds)))
}

/// Reclassify a serialized two-shell result against one of its source solids.
/// Regions 1 and 2 are the cavity interior and surrounding material.
pub fn profile_cavity_boolean(
    cavity: &Model, operand: &Model, operation: &str, cavity_first: bool, tolerance: f64,
) -> Result<Option<(Model, [f64; 2])>> {
    let [body] = cavity.bodies.as_slice() else { return Ok(None) };
    let [hole] = body.inner_shells.as_slice() else { return Ok(None) };
    if cavity.shells.len() != 2 || cavity.faces.len() != 6 || operand.faces.len() != 3 {
        return Ok(None);
    }
    cavity.validate()?;
    operand.validate()?;
    let inner = crate::solid_audit::isolated_outward_shell(cavity, *hole, true)?;
    let outer = crate::solid_audit::isolated_outward_shell(cavity, body.outer_shell, false)?;
    let source = if operand.0 == inner.0 { 1u8 } else if operand.0 == outer.0 { 3 } else { return Ok(None) };
    if !crate::solid_audit::audit_solid(cavity)?.ok {
        return Ok(None);
    }
    let (left, right) = if cavity_first { (2,source) } else { (source,2) };
    let selected = match operation {
        "union" => left | right,
        "intersection" => left & right,
        "difference" => left & !right,
        "xor" => left ^ right,
        _ => return Ok(None),
    };
    let (selection, swapped) = match selected {
        0 => ("difference", false),
        1 => ("intersection", false),
        2 => ("difference", true),
        3 => ("union", false),
        _ => unreachable!(),
    };
    let Some((model, bounds)) = contained_profile_boolean(&inner, &outer, selection, swapped, tolerance)? else {
        return Ok(None);
    };
    Ok(Some((if selected == 2 { cavity.clone() } else if selected == source { operand.clone() } else { model }, bounds)))
}

pub(crate) fn certify_profile_containment(inner: &Model, outer: &Model) -> Result<bool> {
    Ok(contained_profiles(inner, outer)?.is_some())
}

fn contained_profiles(a: &Model, b: &Model) -> Result<Option<(Profile, Profile)>> {
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, [c, s])) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    // The canonical quadrant runs counterclockwise about the increasing
    // extrusion axis. Its (u,v) wall normal therefore points out of material.
    for (model, wall) in [(a, pa.wall), (b, pb.wall)] {
        if !model.shells[0].faces.iter().any(|face| face.face == wall && !face.reversed) {
            return Ok(None);
        }
    }
    for h in pa.ends.map(q) {
        let middle = &s * &h;
        let reach = c.abs() * q(pa.radius);
        if &middle - &reach <= q(pb.ends[0]) || &middle + &reach >= q(pb.ends[1]) {
            return Ok(None);
        }
        // A strict interior witness handles a rim with no wall contacts.
        let n = &c * &h - &s * q(pa.radius);
        if pb.quadrant_location(n.abs(), Q::zero()) != 1 {
            return Ok(None);
        }
    }
    let Some(caps) = independent_profile_cap_contacts(a, b)? else {
        return Ok(None);
    };
    if caps
        .iter()
        .flatten()
        .any(|contact| contact.rim_inside_second != [true, true])
    {
        return Ok(None);
    }
    Ok(Some((pa, pb)))
}

/// Decide whether the two positive-quadrant profiles have the same ordinate
/// at fixed (unsigned) transverse coordinates. Their implicit conics are
/// monic quadratics in y, so subtraction leaves a linear equation.
pub(super) fn same_ordinate(ra: &Q, wa: &Q, x: &Q, rb: &Q, wb: &Q, n: &Q) -> bool {
    if x <= &Q::zero() || x >= ra || n <= &Q::zero() || n >= rb {
        return false;
    }
    let coefficients = |radius: &Q, weight: &Q, coord: &Q| {
        let gap = radius - coord;
        let weighted = q(4.) * weight * weight * &gap;
        [&weighted - q(2.) * &gap, &gap * &gap - weighted * radius]
    };
    let [a, b] = coefficients(ra, wa, x);
    let [c, d] = coefficients(rb, wb, n);
    let slope = &a - &c;
    if slope.is_zero() {
        // Identical equations share the larger root, the outer quadrant.
        return b == d;
    }
    let y = (d - &b) / slope;
    y > Q::zero()
        && &y < ra
        && &y < rb
        && &y + x > *ra
        && &y + n > *rb
        && (&y + &a) * &y + b == Q::zero()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_shared_ordinate_rejects_adjacent_cut_planes() {
        // Quadratic Bezier quadrant with unit weights:
        // A at t=1/2 and B at t=7/8 both have y=15.75.
        let shares = |n: f64| same_ordinate(&q(21.), &q(1.), &q(15.75), &q(16.), &q(1.), &q(n));
        assert!(shares(3.75));
        assert!(!shares(3.75_f64.next_up()));
        assert!(!shares(3.75_f64.next_down()));
    }
}

/// Wall/wall endpoints on a vertical box face, before sewing its trim loop.
/// Returns None if a port straddles a box edge or a finite end cap.
pub fn profile_box_side_ports(
    a: &Model,
    b: &Model,
    axis: usize,
    station: f64,
    cross_range: [f64; 2],
    z_range: [f64; 2],
) -> Result<Option<Vec<[[f64; 2]; 3]>>> {
    if axis > 1
        || !station.is_finite()
        || [cross_range, z_range]
            .iter()
            .any(|v| !v[0].is_finite() || !v[1].is_finite() || v[0] >= v[1])
    {
        return Err(unproved("Invalid box face"));
    }
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, [c, s])) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    if c.is_zero() {
        return Ok(None);
    }
    if station.abs() > pa.radius {
        return Ok(Some(vec![]));
    }
    let fixed = [q(station), q(station)];
    let transverse_width =
        extent_with_precision::<48>(&q(pa.radius), &q(pa.weight), &q(station.abs()));
    let y_abs = if axis == 0 {
        transverse_width.clone()
    } else {
        [q(station.abs()), q(station.abs())]
    };
    let radius = q(pb.radius);
    if y_abs[0] > radius {
        return Ok(Some(vec![]));
    }
    if y_abs[1] > radius {
        return Ok(None);
    }
    let normal_at = |y: &Q| extent_with_precision::<48>(&radius, &q(pb.weight), y);
    // Width decreases on the positive quadrant. Reverse the endpoints
    // when propagating the first surface's enclosure to the second.
    let n_width = [
        normal_at(&y_abs[1])[0].clone(),
        normal_at(&y_abs[0])[1].clone(),
    ];
    let mut ports = Vec::new();
    for sign in [-1., 1.] {
        let cross = affine(&transverse_width, &q(sign), &Q::zero());
        let (x, y) = if axis == 0 {
            (&fixed, &cross)
        } else {
            (&cross, &fixed)
        };
        for n_sign in [-1., 1.] {
            let n = affine(&n_width, &q(n_sign), &Q::zero());
            let sx = affine(x, &s, &Q::zero());
            let z = affine(&[&sx[0] + &n[0], &sx[1] + &n[1]], &(q(1.) / &c), &Q::zero());
            let axial = affine(&n, &s, &Q::zero());
            let axial = affine(
                &[&x[0] + &axial[0], &x[1] + &axial[1]],
                &(q(1.) / &c),
                &Q::zero(),
            );
            let limits = [
                (&cross, cross_range),
                (&z, z_range),
                (&z, pa.ends),
                (&axial, pb.ends),
            ];
            if limits.iter().any(|(v, r)| v[1] < q(r[0]) || v[0] > q(r[1])) {
                continue;
            }
            if limits.iter().any(|(v, r)| v[0] < q(r[0]) || v[1] > q(r[1])) {
                return Ok(None);
            }
            let point = [outward(x)?, outward(y)?, outward(&z)?];
            if !ports.contains(&point) {
                ports.push(point);
            }
        }
    }
    Ok(Some(ports))
}

/// Monotone-Y pieces of the physical wall intersection within a finite box.
/// Each piece is encoded by the two endpoint enclosures on the original walls.
pub fn profile_box_wall_segments(
    a: &Model,
    b: &Model,
    lo: [f64; 3],
    hi: [f64; 3],
) -> Result<Option<Vec<[[[f64; 2]; 3]; 2]>>> {
    if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] >= hi[i]) {
        return Err(unproved("Invalid clipping box"));
    }
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, [c, s])) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    let z = [lo[2].max(pa.ends[0]), hi[2].min(pa.ends[1])];
    if z[0] >= z[1] {
        return Ok(Some(vec![]));
    }
    let x = [lo[0], hi[0]];
    let y = [lo[1], hi[1]];
    // Fixed signs of X and of B's normal coordinate select one wall graph.
    // Exclude its folds and B's end caps before counting all boundary events.
    if (x[0] <= 0. && x[1] >= 0.)
        || y[0].abs().max(y[1].abs()) >= pa.radius.min(pb.radius)
        || c.is_zero()
    {
        return Ok(None);
    }
    let mut normal_sign = None;
    for xx in x {
        for zz in z {
            let axial = &c * q(xx) + &s * q(zz);
            if axial <= q(pb.ends[0]) || axial >= q(pb.ends[1]) {
                return Ok(None);
            }
            let n = &c * q(zz) - &s * q(xx);
            if n.is_zero() || normal_sign.is_some_and(|positive| positive != n.is_positive()) {
                return Ok(None);
            }
            normal_sign = Some(n.is_positive());
        }
    }
    let mut events = Vec::new();
    for (axis, range, cross) in [(0, x, y), (1, y, x)] {
        for station in range {
            let Some(points) = profile_box_side_ports(a, b, axis, station, cross, z)? else {
                return Ok(None);
            };
            events.extend(points);
        }
    }
    let Some(layer) = super::independent::axial_stations(a, pa.ends, z) else {
        return Ok(None);
    };
    let Some(caps) = independent_profile_cap_contacts(&layer, b)? else {
        return Ok(None);
    };
    for event in caps.into_iter().flatten() {
        let p = event.point;
        if (0..2).any(|i| p[i][1] < lo[i] || p[i][0] > hi[i]) {
            continue;
        }
        if (0..2).any(|i| p[i][0] < lo[i] || p[i][1] > hi[i]) {
            return Ok(None);
        }
        events.push(p);
    }
    events.sort_by(|p, r| p[1][0].total_cmp(&r[1][0]));
    events.dedup();
    let mut segments = Vec::new();
    for pair in events.windows(2) {
        let mid = pair[0][1][1].midpoint(pair[1][1][0]);
        if !(pair[0][1][1] < mid && mid < pair[1][1][0]) {
            return Ok(None);
        }
        let Some(section) = profile_box_side_ports(a, b, 1, mid, x, z)? else {
            return Ok(None);
        };
        if section.len() == 1 {
            segments.push([pair[0], pair[1]]);
        }
        if section.len() > 1 {
            return Ok(None);
        }
    }
    Ok(Some(segments))
}

/// Sample a CCW boundary arc of the intersection on a cap of A. The incident
/// contacts index both strictly convex section curves in the same cyclic order:
/// on their upper halves x decreases and on their lower halves x increases.
pub fn profile_cap_trim_point(
    a: &Model, b: &Model, cap: usize, start: usize, parameter: f64,
) -> Result<[[f64; 2]; 3]> {
    if cap > 1 || !(0.0..=1.0).contains(&parameter) {
        return Err(unproved("Invalid cap trim parameter"));
    }
    let caps = independent_profile_cap_contacts(a,b)?
        .ok_or_else(|| unproved("Unsupported cap trim profiles"))?;
    let contacts = &caps[cap];
    let from = contacts.get(start).ok_or_else(|| unproved("Invalid cap contact index"))?;
    let to = &contacts[from.next_rim_contact.ok_or_else(|| unproved("Unresolved finite cap rim"))?];
    // At least one crossing ensures the section disks have overlapping interiors.
    if !contacts.iter().any(|c| c.multiplicity % 2 == 1) {
        return Err(unproved("Cap trim requires crossing sections"));
    }
    if parameter == 0. { return Ok(from.point); }
    if parameter == 1. { return Ok(to.point); }
    let height = q(from.point[2][0]);
    let (center, scale, profile) = if from.rim_inside_second[1] {
        (Q::zero(), q(1.), profile(a,true)?.ok_or_else(|| unproved("Invalid first profile"))?)
    } else {
        let (frame,[c,s]) = placement::Frame::horizontal_rotation(b)
            .ok_or_else(|| unproved("Invalid second profile frame"))?;
        if s.is_zero() { return Err(unproved("Unbounded planar section")); }
        let pb = profile(&frame.local(b)?,false)?.ok_or_else(|| unproved("Invalid second profile"))?;
        (&c*&height/&s, s.abs(), pb)
    };
    let r = q(profile.radius);
    let w = q(profile.weight);
    let first_upper = from.point[1][0] > 0.;
    let last_upper = to.point[1][0] > 0.;
    let mut first = from.point[0].map(q);
    let mut last = to.point[0].map(q);
    let mut t = q(parameter);
    let mut upper = first_upper;
    if first_upper != last_upper {
        let tip = &center + if first_upper { -&r } else { r.clone() } / &scale;
        if t <= q(0.5) {
            last = [tip.clone(),tip];
            t *= q(2.);
        } else {
            first = [tip.clone(),tip];
            t = t * q(2.) - q(1.);
            upper = last_upper;
        }
    }
    let x: Span = std::array::from_fn(|i| &first[i]*(q(1.)-&t)+&last[i]*&t);
    let local = x.each_ref().map(|v| (v-&center)*&scale);
    let near = if local[0] <= Q::zero() && local[1] >= Q::zero() { Q::zero() }
        else { local[0].abs().min(local[1].abs()) };
    let far = local[0].abs().max(local[1].abs());
    let y = [extent(&r,&w,&far)[0].clone(), extent(&r,&w,&near)[1].clone()];
    Ok([outward(&x)?,outward(&if upper { y } else { [-&y[1],-&y[0]] })?,from.point[2]])
}

/// Closed intersection when the lower disk survives and the upper rim crosses
/// B. Convexity makes each vertical material fiber a single interval extending
/// from the lower disk. Each removed upper rim arc therefore has one wall arc.
pub fn intersect_profile_end_cut(a: &Model,b: &Model) -> Result<Option<ProfileBoundary>> {
    let Some([bottom,top]) = independent_profile_cap_contacts(a,b)? else {return Ok(None)};
    if top.is_empty()
        || bottom.iter().any(|c| c.next_rim_contact.is_none() || c.rim_inside_second != [true,true])
        || top.iter().any(|c| c.next_rim_contact.is_none() || c.multiplicity != 1)
        || !top.iter().any(|c| !c.rim_inside_second[1])
    { return Ok(None); }
    for c in &top {
        let expected = (!c.rim_inside_second[1]).then(|| [1,c.next_rim_contact.unwrap()]);
        if c.next_wall_contact != expected {return Ok(None);}
    }
    let rim = |c:&IndependentCapContact| (c.point,c.next_rim_contact.unwrap(),!c.rim_inside_second[1]);
    let lower_rim:Vec<_>=if bottom.is_empty() {
        let Some(pa)=profile(a,true)? else{return Ok(None)};
        let Some((frame,[c,s]))=placement::Frame::horizontal_rotation(b) else{return Ok(None)};
        let Some(pb)=profile(&frame.local(b)?,false)? else{return Ok(None)};
        let z=pa.ends[0];
        // No wall roots on a connected rim: one interior witness suffices if
        // neither axial plane of B intersects the disk.
        let center=&s*q(z);
        let reach=c.abs()*q(pa.radius);
        if &center-&reach<=q(pb.ends[0]) || center+reach>=q(pb.ends[1])
            || pb.quadrant_location((c*q(z)-s*q(pa.radius)).abs(),Q::zero())!=1 {
            return Ok(None);
        }
        vec![([[pa.radius;2],[0.;2],[z;2]],1,false),([[-pa.radius;2],[0.;2],[z;2]],0,false)]
    } else {bottom.iter().map(rim).collect()};
    let upper_rim:Vec<_>=top.iter().map(rim).collect();
    let mut shell = ProfileBoundary {
        vertices: lower_rim.iter().chain(&upper_rim).map(|(point,_,_)| Vertex{point:*point}).collect(),
        edges: vec![],loops:vec![],faces:vec![],shells:vec![Shell{closed:true,faces:vec![]}],
        bodies:vec![Body{outer_shell:0,inner_shells:vec![]}], tolerance_mm:a.tolerance_mm.max(b.tolerance_mm),
    };
    let wall = |model:&Model| model.faces.iter().position(|f| f.surface.periodic_u);
    let Some(aw)=wall(a) else{return Ok(None)};
    let Some(bw)=wall(b) else{return Ok(None)};
    for (model,id) in [(a,aw),(b,bw)] {
        if !model.shells[0].faces.iter().any(|u|u.face==id && !u.reversed) {return Ok(None);}
    }
    let cap_at = |height:f64| a.faces.iter().position(|f|
        f.surface.control_points.iter().flatten().all(|p|p[2]==height));
    let Some(lower)=cap_at(lower_rim[0].0[2][0]) else{return Ok(None)};
    let Some(upper)=cap_at(top[0].point[2][0]) else{return Ok(None)};
    let mut wires = [Vec::new(),Vec::new(),Vec::new()];
    let mut patches = Vec::new();
    for (level,contacts) in [&lower_rim,&upper_rim].into_iter().enumerate() {
        let base = if level==0 {0} else {lower_rim.len()};
        let mut i=0;
        for _ in 0..contacts.len() {
            let (_,j,clipped)=contacts[i];
            let vertices=[base+i,base+j];
            let edge=shell.edges.len();
            shell.edges.push(Edge{vertices,degenerate:false,curve:if clipped {"cap:second-wall"} else {"cap:first-wall"}});
            wires[level].push((edge,false));
            if level==1 {
                let side = if clipped {
                    let ss=shell.edges.len();
                    shell.edges.push(Edge{vertices,degenerate:false,curve:"wall:first-second"});
                    patches.push(vec![(edge,true),(ss,false)]);
                    ss
                } else {edge};
                wires[2].push((side,false));
            }
            i=j;
        }
    }
    let reverse=|w:&[(usize,bool)]| w.iter().rev().map(|&(e,r)|(e,!r)).collect::<Vec<_>>();
    let mut add_face=|model:&Model,id:usize,rings:Vec<Vec<(usize,bool)>>| -> Result<()> {
        let reversed=model.shells[0].faces.iter().find(|u|u.face==id)
            .ok_or_else(||unproved("Missing source face use"))?.reversed;
        let outer=shell.loops.len();
        for ring in rings {
            let directed=if reversed {reverse(&ring)} else {ring};
            shell.loops.push(Loop{coedges:directed.into_iter().map(|(e,r)|Coedge::new(e,r,e)).collect()});
        }
        let face=shell.faces.len();
        shell.faces.push(Face{surface:model.faces[id].surface.clone(),outer,holes:(outer+1..shell.loops.len()).collect()});
        shell.shells[0].faces.push(FaceUse{face,reversed});
        Ok(())
    };
    add_face(a,lower,vec![reverse(&wires[0])])?;
    add_face(a,upper,vec![wires[1].clone()])?;
    add_face(a,aw,vec![wires[0].clone(),reverse(&wires[2])])?;
    for patch in patches {add_face(b,bw,vec![patch])?;}
    shell.validate_topology_with_vertices(|_|Ok(()))?;
    Ok(Some(shell))
}

pub fn profile_end_cut_intersection(
    a: &Model,
    b: &Model,
    tolerance: f64,
) -> Result<Option<(ProfileBoundary, [f64; 2])>> {
    profile_end_cut_region(a, b, tolerance, 1)
}

pub fn profile_end_cut_difference(
    a: &Model,
    b: &Model,
    tolerance: f64,
) -> Result<Option<(ProfileBoundary, [f64; 2])>> {
    profile_end_cut_region(a, b, tolerance, 2)
}

/// Each trimmed patch of B bounds a distinct portion of A above it. Its two
/// boundary curves and the original rim of A bound three two-sided face loops.
fn end_cut_remainder(common: &ProfileBoundary) -> Result<ProfileBoundary> {
    let mut out = ProfileBoundary {
        vertices: vec![],
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm: common.tolerance_mm,
    };
    for patch in &common.shells[0].faces[3..] {
        let wire = &common.loops[common.faces[patch.face].outer];
        let boundary = wire
            .coedges
            .iter()
            .map(|coedge| &common.edges[coedge.edge])
            .find(|edge| edge.curve == "cap:second-wall")
            .ok_or_else(|| unproved("Missing cap arc"))?;
        let v = out.vertices.len();
        for index in boundary.vertices {
            out.vertices.push(common.vertices[index].clone());
        }
        let e = out.edges.len();
        for curve in ["cap:first-wall", "cap:second-wall", "wall:first-second"] {
            out.edges.push(Edge {
                vertices: [v, v + 1],
                curve,
                degenerate: false,
            });
        }
        let mut uses = vec![];
        for (source, first, second, invert) in [
            (1, e, e + 1, false),
            (2, e + 2, e, false),
            (patch.face, e + 1, e + 2, true),
        ] {
            let reversed = common.shells[0].faces[source].reversed ^ invert;
            let (first, second) = if reversed {
                (second, first)
            } else {
                (first, second)
            };
            let face = out.faces.len();
            out.faces.push(Face {
                surface: common.faces[source].surface.clone(),
                outer: out.loops.len(),
                holes: vec![],
            });
            out.loops.push(Loop {
                coedges: vec![
                    Coedge::new(first, false, first),
                    Coedge::new(second, true, second),
                ],
            });
            uses.push(FaceUse { face, reversed });
        }
        out.bodies.push(Body {
            outer_shell: out.shells.len(),
            inner_shells: vec![],
        });
        out.shells.push(Shell {
            closed: true,
            faces: uses,
        });
    }
    out.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(out)
}

pub fn profile_end_cut_region(
    a: &Model,
    b: &Model,
    tolerance: f64,
    material: u8,
) -> Result<Option<(ProfileBoundary, [f64; 2])>> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid end-cut tolerance"));
    }
    let Some(body) = intersect_profile_end_cut(a, b)? else {
        return Ok(None);
    };
    let pa = profile(a, true)?.ok_or_else(|| unproved("Invalid first profile"))?;
    let (frame, [c, s]) =
        placement::Frame::horizontal_rotation(b).ok_or_else(|| unproved("Invalid frame"))?;
    let pb = profile(&frame.local(b)?, false)?.ok_or_else(|| unproved("Invalid second profile"))?;
    let (c, k) = (c.abs(), s.abs());
    let (ra, wa, rb, wb) = (q(pa.radius), q(pa.weight), q(pb.radius), q(pb.weight));
    let h = &c * q(pa.ends[1]);
    // At fixed y, integrate max(0, h - n + k*x)/c over -r..r.
    // Increasing r or decreasing n can only increase this removed area.
    let area = |r: &Q, n: &Q| {
        let mid = &h - n;
        if k.is_zero() {
            return q(2.) * r * mid.max(Q::zero()) / &c;
        }
        let width = &k * r;
        let high = (&mid + &width).max(Q::zero());
        let low = (mid - width).max(Q::zero());
        (&high * &high - &low * &low) / (q(2.) * &c * &k)
    };
    let section = |y: &Q| [extent(&ra, &wa, y), extent(&rb, &wb, y)];
    let mut pending = vec![(Q::zero(), ra.clone(), section(&Q::zero()), section(&ra))];
    let mut loss = [0.0_f64; 2];
    let mut cells = 0;
    while let Some((lo, hi, first, last)) = pending.pop() {
        cells += 1;
        if cells > 100_000 {
            return Err(unproved("End-cut integration budget exceeded"));
        }
        let min = area(&last[0][0], &first[1][1]);
        let max = area(&first[0][1], &last[1][0]);
        if (&max - &min) * &ra * q(if material == 6 { 8. } else { 4. }) <= q(tolerance) {
            let dy = q(2.) * (&hi - &lo);
            let bounds = outward(&[&dy * min, &dy * max])?;
            loss = [
                (loss[0] + bounds[0]).next_down(),
                (loss[1] + bounds[1]).next_up(),
            ];
        } else {
            let mid = (&lo + &hi) / q(2.);
            let sample = section(&mid);
            pending.push((mid.clone(), hi, sample.clone(), last));
            pending.push((lo, mid, first, sample));
        }
    }
    if material == 2 {
        if loss[0] <= 0. || (loss[1] - loss[0]).next_up() > tolerance {
            return Err(unproved("End-cut remainder tolerance exceeded"));
        }
        return Ok(Some((end_cut_remainder(&body)?, loss)));
    }
    let full = pa.volume_enclosure(tolerance / 4.)?;
    if matches!(material, 4 | 6 | 7) {
        let outer = pb.volume_enclosure(tolerance / 8.)?;
        let (lo, hi) = if material == 7 {
            (&outer[0] + q(loss[0]), &outer[1] + q(loss[1]))
        } else {
            let n = if material == 6 { q(2.) } else { q(1.) };
            (
                &outer[0] - &full[1] + &n * q(loss[0]),
                &outer[1] - &full[0] + n * q(loss[1]),
            )
        };
        let bounds = outward(&[lo, hi])?;
        if bounds[0] <= 0. || (bounds[1] - bounds[0]).next_up() > tolerance {
            return Err(unproved("Material volume tolerance exceeded"));
        }
        return Ok(Some((select_end_cut_topology(&body, b, material)?, bounds)));
    }
    if material != 1 {
        return Err(unproved("Unsupported end-cut material selection"));
    }
    let bounds = outward(&[&full[0] - q(loss[1]), &full[1] - q(loss[0])])?;
    if bounds[0] <= 0. || (bounds[1] - bounds[0]).next_up() > tolerance {
        return Err(unproved("End-cut volume tolerance exceeded"));
    }
    Ok(Some((body, bounds)))
}

pub fn profile_end_cut_topology(
    a: &Model,
    b: &Model,
    material: u8,
) -> Result<Option<ProfileBoundary>> {
    intersect_profile_end_cut(a, b)?
        .map(|common| select_end_cut_topology(&common, b, material))
        .transpose()
}

fn select_end_cut_topology(
    common: &ProfileBoundary,
    b: &Model,
    material: u8,
) -> Result<ProfileBoundary> {
    match material {
        1 => Ok(common.clone()),
        2 => end_cut_remainder(common),
        4 => join_cut_to_outer(common, b, true),
        6 => {
            let mut out = join_cut_to_outer(common, b, true)?;
            append_profile_boundary(&mut out, &end_cut_remainder(common)?);
            out.validate_topology_with_vertices(|_| Ok(()))?;
            Ok(out)
        }
        7 => join_cut_to_outer(&end_cut_remainder(common)?, b, false),
        _ => Err(unproved("Unsupported end-cut topology selection")),
    }
}

pub fn end_cut_source_volume(model: &Model, vertical: bool, tolerance: f64) -> Result<[f64; 2]> {
    let local;
    let source = if vertical {
        model
    } else {
        let (frame, _) = placement::Frame::horizontal_rotation(model)
            .ok_or_else(|| unproved("Invalid source frame"))?;
        local = frame.local(model)?;
        &local
    };
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid source volume tolerance"));
    }
    let p = profile(source, vertical)?.ok_or_else(|| unproved("Invalid end-cut source"))?;
    let bounds = outward(&p.volume_enclosure(tolerance / 2.)?)?;
    if bounds[1] - bounds[0] > tolerance {
        return Err(unproved("Source volume tolerance exceeded"));
    }
    Ok(bounds)
}

pub(super) fn append_profile_boundary(dst: &mut ProfileBoundary, src: &ProfileBoundary) {
    let (v, e, l, f, s) = (
        dst.vertices.len(),
        dst.edges.len(),
        dst.loops.len(),
        dst.faces.len(),
        dst.shells.len(),
    );
    dst.vertices.extend(src.vertices.iter().cloned());
    dst.edges.extend(src.edges.iter().cloned().map(|mut a| {
        a.vertices = a.vertices.map(|i| i + v);
        a
    }));
    dst.loops.extend(src.loops.iter().cloned().map(|mut w| {
        for c in &mut w.coedges {
            c.edge += e;
            c.pcurve += e;
        }
        w
    }));
    dst.faces.extend(src.faces.iter().cloned().map(|mut a| {
        a.outer += l;
        for h in &mut a.holes {
            *h += l;
        }
        a
    }));
    dst.shells.extend(src.shells.iter().cloned().map(|mut a| {
        for u in &mut a.faces {
            u.face += f;
        }
        a
    }));
    dst.bodies.extend(src.bodies.iter().cloned().map(|mut a| {
        a.outer_shell += s;
        for h in &mut a.inner_shells {
            *h += s;
        }
        a
    }));
}

fn source_profile_boundary(
    b: &Model,
    tolerance_mm: f64,
    carrier: &'static str,
) -> Result<ProfileBoundary> {
    Ok(ProfileBoundary {
        vertices: b
            .vertices
            .iter()
            .map(|v| Vertex {
                point: v.point.map(|x| [x, x]),
            })
            .collect(),
        edges: b
            .edges
            .iter()
            .map(|e| Edge {
                curve: carrier,
                vertices: e.vertices,
                degenerate: e.degenerate,
            })
            .collect(),
        loops: b
            .loops
            .iter()
            .map(|w| -> Result<_> {
                Ok(Loop {
                    coedges: w
                        .coedges
                        .iter()
                        .map(|c| -> Result<_> {
                            let coedge = Coedge::new(c.edge, c.reversed, c.edge);
                            Ok(match c.trim() {
                                Some(trim) if c.edge_interval().is_some() => {
                                    coedge.with_edge_interval(trim)?
                                }
                                Some(trim) => coedge.with_trim(trim)?,
                                None => coedge,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?,
                })
            })
            .collect::<Result<Vec<_>>>()?,
        faces: b.faces.clone(),
        shells: b.shells.clone(),
        bodies: b.bodies.clone(),
        tolerance_mm,
    })
}

/// Replace the contact patches on the outer solid's wall with the remaining
/// boundary of the insert. Each patch loop becomes a hole on that same wall.
fn join_cut_to_outer(insert: &ProfileBoundary, b: &Model, invert: bool) -> Result<ProfileBoundary> {
    let wall = b
        .faces
        .iter()
        .position(|f| f.surface.periodic_u)
        .ok_or_else(|| unproved("Missing outer wall"))?;
    // The seam of the canonical wall lies at y=0. Current patch boundaries
    // must lie on a single open half to be used directly as holes in its chart.
    let mut out = source_profile_boundary(b, insert.tolerance_mm, "outer:source-edge")?;
    let wall_reversed = b.shells[0]
        .faces
        .iter()
        .find(|u| u.face == wall)
        .unwrap()
        .reversed;
    let mut addition = insert.clone();
    let mut faces = vec![];
    let mut uses = vec![];
    let mut holes = vec![];
    for u in insert.shells.iter().flat_map(|s| &s.faces) {
        let face = &insert.faces[u.face];
        let orientation = u.reversed ^ invert;
        if face.surface == b.faces[wall].surface {
            let wire = &mut addition.loops[face.outer];
            let mut signs = wire
                .coedges
                .iter()
                .flat_map(|c| insert.edges[c.edge].vertices)
                .map(|v| insert.vertices[v].point[1]);
            let first = signs
                .next()
                .ok_or_else(|| unproved("Empty outer wall patch"))?;
            if first[0] * first[1] <= 0.
                || signs.any(|p| {
                    p[0] * p[1] <= 0. || p[0].is_sign_positive() != first[0].is_sign_positive()
                })
            {
                return Err(unproved("Outer wall patch may cross the periodic seam"));
            }
            if orientation != wall_reversed {
                wire.coedges.reverse();
                for c in &mut wire.coedges {
                    c.reversed = !c.reversed;
                }
            }
            holes.push(out.loops.len() + face.outer);
        } else {
            uses.push(FaceUse {
                face: out.faces.len() + faces.len(),
                reversed: orientation,
            });
            faces.push(face.clone());
        }
    }
    addition.faces = faces;
    addition.shells.clear();
    addition.bodies.clear();
    append_profile_boundary(&mut out, &addition);
    out.faces[wall].holes.extend(holes);
    out.shells[0].faces.extend(uses);
    out.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(out)
}

pub enum EndCutSlab {
    SeparatedBoxSections { cutters: [Model;2], topology:ProfileBoundary, volume:[f64;2] },
    BoxSection { cutter:Model,topology:ProfileBoundary,volume:[f64;2] },
    Pocket { cutter:Model,topology:ProfileBoundary,volume:[f64;2] },
    Split {
        intervals: Vec<[f64; 2]>,
        topology: ProfileBoundary,
        volume: [f64; 2],
        layer_volumes: Vec<[f64; 2]>,
    },
    Solid(Model, [f64; 2]),
    Trimmed {
        vertical: Model,
        topology: ProfileBoundary,
        volume: [f64; 2],
    },
}

/// Clip the common region or the vertical-only region by restricting A's
/// extrusion interval. Exact set intersection distributes over both selections.
pub fn clip_end_cut_slab(
    a: &Model,
    b: &Model,
    material: u8,
    cutter: &Model,
    operation: &str,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid slab volume tolerance"));
    }
    if !matches!(material, 1 | 2) || intersect_profile_end_cut(a, b)?.is_none() {
        return Ok(None);
    }
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    cutter.validate()?;
    let Some([lo, hi]) = covering_axial_stations(cutter, &pa)? else {
        if operation=="difference" && material==1 {return cap_pocket(a,b,&pa,cutter,tolerance);}
        if operation=="intersection" {
            return clip_lateral_intersection(a,b,&pa,material,cutter,tolerance);
        }
        return Ok(None);
    };
    clip_ranges(
        a,
        b,
        &pa,
        material,
        &[pa.ends],
        [lo, hi],
        operation,
        tolerance,
    )
}

/// The clipped cutter is strictly inside the lateral carriers. Its only
/// possible openings are on the planar caps, where each lid loop can be
/// transferred intact to the host face. With no opening it is a cavity.
fn cap_pocket(a:&Model,b:&Model,pa:&Profile,cutter:&Model,tolerance:f64)->Result<Option<EndCutSlab>>{
    let (tool,removed,interfaces)=if cutter.vertices.len()==8 {
        let lo=std::array::from_fn(|i|cutter.vertices.iter().map(|v|v.point[i]).fold(f64::INFINITY,f64::min));
        let hi=std::array::from_fn(|i|cutter.vertices.iter().map(|v|v.point[i]).fold(f64::NEG_INFINITY,f64::max));
        if crate::cuboid(lo,hi)?!=*cutter {return Ok(None);}
        let z=[lo[2].max(pa.ends[0]),hi[2].min(pa.ends[1])];
        if z[0]>=z[1]{return Ok(None);}
        let box_part=crate::cuboid([lo[0],lo[1],z[0]],[hi[0],hi[1],z[1]])?;
        if [lo[0],hi[0]].iter().all(|x|[lo[1],hi[1]].iter().all(|y|pa.quadrant_location(q(x.abs()),q(y.abs()))>0)) {
            if !cutter_inside_transverse(&box_part,b,true)? {return Ok(None);}
            let v=(q(hi[0])-q(lo[0]))*(q(hi[1])-q(lo[1]))*(q(z[1])-q(z[0]));
            let openings=cap_openings(&box_part,pa.ends);
            (box_part,[v.clone(),v],openings)
        } else {
            if z[0]<=pa.ends[0] || z[1]>=pa.ends[1] || (lo[1]<=0. && hi[1]>=0.) {return Ok(None);}
            let Some(layer)=super::independent::axial_stations(a,pa.ends,z) else{return Ok(None)};
            let Some(EndCutSlab::Solid(part,bounds))=quadrant_box_section(&layer,pa,cutter,z,tolerance/4.)? else{return Ok(None)};
            if !cutter_inside_transverse(&part,b,true)? {return Ok(None);}
            // The only curved side of this prism is a restriction of A's
            // original quadrant. The plane cuts and its two lids stay inside.
            let curved:Vec<_>=part.faces.iter().enumerate().filter(|(_,f)|f.surface.degree_u==2 && f.surface.degree_v==1).map(|(i,_)|i).collect();
            let [side]=curved.as_slice() else{return Ok(None)};
            (part,bounds.map(q),vec![(*side,2)])
        }
    } else {
        let Some(profile)=profile(cutter,true)? else{return Ok(None)};
        if !cutter.shells[0].faces.iter().any(|f|f.face==profile.wall && !f.reversed) {return Ok(None);}
        let z=[pa.ends[0].max(profile.ends[0]),pa.ends[1].min(profile.ends[1])];
        if z[0]>=z[1]{return Ok(None);}
        let Some(part)=super::independent::axial_stations(cutter,profile.ends,z) else{return Ok(None)};
        if !part.faces.iter().all(|f|f.surface.control_points.iter().flatten().all(|p|
            pa.quadrant_location(q(p[0].abs()),q(p[1].abs()))>0)) || !cutter_inside_transverse(&part,b,true)? {return Ok(None);}
        let bounds=end_cut_source_volume(&part,true,tolerance/4.)?.map(q);
        let openings=cap_openings(&part,pa.ends);
        (part,bounds,openings)
    };
    let Some((mut out,base))=profile_end_cut_intersection(a,b,tolerance/2.)? else{return Ok(None)};
    let volume=outward(&[q(base[0])-&removed[1],q(base[1])-&removed[0]])?;
    if volume[0]<=0. || volume[1]-volume[0]>tolerance{return Err(unproved("Pocket volume tolerance exceeded"));}
    let mut addition=source_profile_boundary(&tool,tool.tolerance_mm,"pocket:source-edge")?;
    for u in &mut addition.shells[0].faces {u.reversed=!u.reversed;}
    if interfaces.is_empty() {
        let inner=out.shells.len();
        addition.bodies.clear();
        append_profile_boundary(&mut out,&addition);
        out.bodies[0].inner_shells.push(inner);
    } else {
        let mut faces=vec![];
        let mut uses=vec![];
        for u in &addition.shells[0].faces {
            let face=&addition.faces[u.face];
            if let Some((_,host_face))=interfaces.iter().find(|(side,_)|*side==u.face) {
                let host=out.shells[0].faces.iter().find(|usage|usage.face==*host_face)
                    .ok_or_else(||unproved("Pocket opening has no matching host face"))?;
                let ring=&mut addition.loops[face.outer];
                if u.reversed!=host.reversed {
                    ring.coedges.reverse();
                    for c in &mut ring.coedges {c.reversed=!c.reversed;}
                }
                out.faces[host.face].holes.push(out.loops.len()+face.outer);
            }else{
                uses.push(FaceUse{face:out.faces.len()+faces.len(),reversed:u.reversed});
                faces.push(face.clone());
            }
        }
        addition.faces=faces;
        addition.shells.clear();
        addition.bodies.clear();
        append_profile_boundary(&mut out,&addition);
        out.shells[0].faces.extend(uses);
    }
    out.validate_topology_with_vertices(|_|Ok(()))?;
    Ok(Some(EndCutSlab::Pocket{cutter:cutter.clone(),topology:out,volume}))
}

fn cap_openings(tool:&Model,ends:[f64;2])->Vec<(usize,usize)> {
    tool.faces.iter().enumerate().filter_map(|(i,f)|
        ends.iter().position(|h|f.surface.control_points.iter().flatten().all(|p|p[2]==*h)).map(|cap|(i,cap))
    ).collect()
}
/// Bound a solid cutter in Z by the positive-weight surface control hulls.
/// If the corresponding stock layer is inside B, the lateral Boolean can
/// operate directly on the rational stock and the original finite cutter.
fn clip_lateral_intersection(
    a: &Model,
    b: &Model,
    pa: &Profile,
    material: u8,
    cutter: &Model,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    if cutter.bodies.is_empty() || cutter.shells.iter().any(|shell| !shell.closed) {
        return Ok(None);
    }
    let mut z = [f64::INFINITY, f64::NEG_INFINITY];
    for face in &cutter.faces {
        if face.surface.weights.iter().flatten().any(|&w| w <= 0.) {
            return Ok(None);
        }
        for pole in face.surface.control_points.iter().flatten() {
            z[0] = z[0].min(pole[2]);
            z[1] = z[1].max(pole[2]);
        }
    }
    let stations = [z[0].max(pa.ends[0]), z[1].min(pa.ends[1])];
    let empty = || {
        Model::empty(a.tolerance_mm.max(cutter.tolerance_mm))
            .map(|m| Some(EndCutSlab::Solid(m, [0.; 2])))
    };
    if stations[0] >= stations[1] {
        return empty();
    }
    let Some(layer) = super::independent::axial_stations(a, pa.ends, stations) else {
        return Ok(None);
    };
    if !certify_profile_containment(&layer, b)? && !cutter_inside_transverse(cutter, b, false)? {
        if material == 1 {return super::tangent_box::intersect(a,b,cutter,tolerance);}
        return Ok(None);
    }
    if material == 2 {
        return empty();
    }
    if let Some(result) = quadrant_box_section(&layer, pa, cutter, stations, tolerance)? {
        return Ok(Some(result));
    }
    let result = crate::operations::boolean(&layer, cutter, "intersection")?;
    Ok(Some(measured_section(result, tolerance, stations[0])?))
}

pub fn intersect_end_cut_pocket(a: &Model, b: &Model, cutter: &Model, probe: &Model, tolerance: f64) -> Result<Option<EndCutSlab>> {
    let Some(EndCutSlab::Solid(section, bounds)) = clip_end_cut_slab(a, b, 1, probe, "intersection", tolerance)? else {
        return Ok(None);
    };
    if section.bodies.is_empty() {
        return Ok(Some(EndCutSlab::Solid(section, bounds)));
    }
    let remainder = crate::operations::boolean(&section, cutter, "difference")?;
    Ok(Some(measured_section(remainder, tolerance, 0.)?))
}

fn measured_section(result: Model, tolerance: f64, origin: f64) -> Result<EndCutSlab> {
    if result.bodies.is_empty() {
        return Ok(EndCutSlab::Solid(result, [0.; 2]));
    }
    let Some(body) =
        closed_solid::qualify(result.clone(), closed_solid::enclosed_boolean_policy())?
            .into_solid()
    else {
        return Err(unproved("Lateral cut did not qualify as closed material"));
    };
    let volume = body.volume_bounds(closed_solid::VolumeLimits {
        axis: 2,
        origin,
        absolute_error: tolerance,
        cells: 100_000,
        spans: 200_000,
        domain_cells: 200_000,
        algebra: Default::default(),
    })?;
    let bounds = volume
        .positive_volume
        .ok_or_else(|| unproved(volume.reason))?;
    Ok(EndCutSlab::Solid(result, bounds))
}

/// B is a convex extrusion. Positive rational weights put every cutter face
/// in the convex hull of its poles, and a bounded solid in the convex hull of
/// its boundary. This test also works when the full stock layer crosses B.
fn cutter_inside_transverse(cutter: &Model, b: &Model, strict:bool) -> Result<bool> {
    let Some((frame, [c, s])) = placement::Frame::horizontal_rotation(b) else {
        return Ok(false);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(false);
    };
    Ok(cutter.faces.iter().all(|f| {
        f.surface.control_points.iter().flatten().all(|p| {
            let (x, y, z) = (q(p[0]), q(p[1]), q(p[2]));
            let axial = &c * &x + &s * &z;
            let side=pb.quadrant_location((&c * z - &s * x).abs(), y.abs());
            if strict {axial>q(pb.ends[0]) && axial<q(pb.ends[1]) && side>0}
            else {axial>=q(pb.ends[0]) && axial<=q(pb.ends[1]) && side>=0}
        })
    }))
}

/// At the symmetry axes the retained curved edges are whole rational Bézier
/// spans. Preserve their poles and weights, then extrude the exact planar loop.
fn quadrant_box_section(
    layer: &Model,
    pa: &Profile,
    cutter: &Model,
    z: [f64; 2],
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    if cutter.vertices.len() != 8 {
        return Ok(None);
    }
    let lo = std::array::from_fn(|i| {
        cutter
            .vertices
            .iter()
            .map(|v| v.point[i])
            .fold(f64::INFINITY, f64::min)
    });
    let hi = std::array::from_fn(|i| {
        cutter
            .vertices
            .iter()
            .map(|v| v.point[i])
            .fold(f64::NEG_INFINITY, f64::max)
    });
    if crate::cuboid(lo, hi)? != *cutter {
        return Ok(None);
    }
    if [lo[0], hi[0]].iter().all(|x| {
        [lo[1], hi[1]]
            .iter()
            .all(|y| pa.quadrant_location(q(x.abs()), q(y.abs())) >= 0)
    }) {
        let model = crate::cuboid([lo[0], lo[1], z[0]], [hi[0], hi[1], z[1]])?;
        let volume = (q(hi[0]) - q(lo[0])) * (q(hi[1]) - q(lo[1])) * (q(z[1]) - q(z[0]));
        let bounds = outward(&[volume.clone(), volume])?;
        if bounds[1] - bounds[0] > tolerance {
            return Err(unproved("Lateral box volume tolerance exceeded"));
        }
        return Ok(Some(EndCutSlab::Solid(model, bounds)));
    }
    if pa.weight == 1. {
        if let Some(cut) =
            super::lateral_section::polynomial_box(layer, pa.wall, cutter, lo, hi, z, tolerance)?
        {
            return Ok(Some(cut));
        }
    }
    let r = pa.radius;
    let side = |i: usize| match (lo[i] <= -r, lo[i] == 0., hi[i] >= r, hi[i] == 0.) {
        (true, _, true, _) => Some(0),
        (_, true, true, _) => Some(1),
        (true, _, _, true) => Some(-1),
        _ => None,
    };
    let (Some(xs), Some(ys)) = (side(0), side(1)) else {
        return Ok(None);
    };
    let quadrants = [(1, 1), (-1, 1), (-1, -1), (1, -1)];
    let keep = quadrants.map(|(x, y)| (xs == 0 || xs == x) && (ys == 0 || ys == y));
    let count = keep.iter().filter(|&&v| v).count();
    if !matches!(count, 1 | 2) {
        return Ok(None);
    }
    let start = (0..4)
        .find(|&i| keep[i] && !keep[(i + 3) % 4])
        .ok_or_else(|| unproved("Missing quadrant seam"))?;
    let wall = &layer.faces[pa.wall].surface;
    let mut curves = Vec::new();
    for j in 0..count {
        let i = 2 * ((start + j) % 4);
        curves.push(nurbs_core::curve::Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            periodic: false,
            control_points: (i..=i + 2)
                .map(|k| wall.control_points[k][0][..2].to_vec())
                .collect(),
            weights: (i..=i + 2).map(|k| wall.weights[k][0]).collect(),
        });
    }
    let first = curves[0].control_points[0].clone();
    let last = curves[count - 1].control_points[2].clone();
    if count == 1 {
        curves.push(nurbs_core::curve::line(last, vec![0., 0.]));
        curves.push(nurbs_core::curve::line(vec![0., 0.], first));
    } else {
        curves.push(nurbs_core::curve::line(last, first));
    }
    let mut solid = crate::profile::prism::extrude_exact_profile(&[curves], z[0], z[1])?;
    solid.inherit_topology_ids(&[layer, cutter]);
    solid.validate()?;
    let volume =
        end_cut_source_volume(layer, true, tolerance)?.map(|v| q(v) * q(count as f64) / q(4.));
    Ok(Some(EndCutSlab::Solid(solid, outward(&volume)?)))
}

/// Positive-weight quadrant profiles contain their endpoint diamond. The
/// maximum x+y on the stock occurs at the middle of the rational span.
/// At equal radius increasing the corner weight expands the disk: on its
/// outer quadrant (x+y-r)^2 = 4 w² (r-x)(r-y).
fn covering_axial_stations(cutter:&Model,stock:&Profile)->Result<Option<[f64;2]>> {
    if cutter.faces.len()!=3 {
        return super::independent::full_width_stations(cutter,stock.radius);
    }
    let Some(tool)=profile(cutter,true)? else{return Ok(None)};
    if !cutter.shells[0].faces.iter().any(|u|u.face==tool.wall && !u.reversed) {return Ok(None);}
    let w=q(stock.weight);
    let diamond_covers=q(tool.radius)*(q(1.)+&w)>=q(stock.radius)*(q(1.)+q(2.)*&w);
    Ok((diamond_covers || (tool.radius>=stock.radius && tool.weight>=stock.weight)).then_some(tool.ends))
}

pub fn clip_end_cut_intervals(
    a: &Model,
    b: &Model,
    material: u8,
    intervals: &[[f64; 2]],
    cutter: &Model,
    operation: &str,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    if !valid_ranges(intervals, pa.ends)
        || !matches!(material, 1 | 2)
        || intersect_profile_end_cut(a, b)?.is_none()
    {
        return Ok(None);
    }
    let Some(range) = covering_axial_stations(cutter, &pa)? else {
        return Ok(None);
    };
    clip_ranges(a, b, &pa, material, intervals, range, operation, tolerance)
}

fn valid_ranges(ranges: &[[f64; 2]], ends: [f64; 2]) -> bool {
    ranges.len() <= 128
        && ranges
            .iter()
            .all(|&[lo, hi]| lo >= ends[0] && lo < hi && hi <= ends[1])
        && ranges.windows(2).all(|pair| pair[0][1] < pair[1][0])
}

fn clip_ranges(
    a: &Model,
    b: &Model,
    pa: &Profile,
    material: u8,
    previous: &[[f64; 2]],
    cut: [f64; 2],
    operation: &str,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let [lo, hi] = cut;
    let mut ranges = Vec::new();
    let mut push = |start: f64, end: f64| {
        if start < end {
            ranges.push([start, end]);
        }
    };
    for &[start, end] in previous {
        match operation {
            "intersection" => push(start.max(lo), end.min(hi)),
            "difference" => {
                push(start, end.min(lo));
                push(start.max(hi), end);
            }
            _ => return Ok(None),
        }
    }
    assemble_ranges(a, b, pa, material, &ranges, tolerance)
}

pub fn rebuild_end_cut_intervals(
    a: &Model,
    b: &Model,
    material: u8,
    ranges: &[[f64; 2]],
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    if !matches!(material, 1 | 2) || intersect_profile_end_cut(a, b)?.is_none() {
        return Ok(None);
    }
    assemble_ranges(a, b, &pa, material, ranges, tolerance)
}

fn assemble_ranges(
    a: &Model,
    b: &Model,
    pa: &Profile,
    material: u8,
    ranges: &[[f64; 2]],
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    if !tolerance.is_finite() || tolerance <= 0. || !valid_ranges(ranges, pa.ends) {
        return Err(unproved("Invalid end-cut slab ranges or tolerance"));
    }
    let share = tolerance / (ranges.len().max(1) as f64 * 2.);
    let mut parts = Vec::new();
    for &stations in ranges {
        let Some(part) = cut_layer(a, b, pa, material, stations, share)? else {
            return Ok(None);
        };
        if !matches!(&part,EndCutSlab::Solid(m,_) if m.bodies.is_empty()) {
            parts.push((stations, part));
        }
    }
    if parts.is_empty() {
        return Ok(Some(EndCutSlab::Solid(
            Model::empty(a.tolerance_mm.max(b.tolerance_mm))?,
            [0.; 2],
        )));
    }
    if parts.len() == 1 {
        return Ok(parts.pop().map(|(_, part)| part));
    }
    let mut topology = source_profile_boundary(
        &Model::empty(a.tolerance_mm.max(b.tolerance_mm))?,
        a.tolerance_mm.max(b.tolerance_mm),
        "layer:source-edge",
    )?;
    let mut total = [Q::zero(), Q::zero()];
    let mut intervals = Vec::new();
    let mut layer_volumes = Vec::new();
    for (range, part) in parts {
        let (shells, volume) = match part {
            EndCutSlab::Solid(m, v) => (
                source_profile_boundary(&m, m.tolerance_mm, "layer:source-edge")?,
                v,
            ),
            EndCutSlab::Trimmed {
                topology, volume, ..
            } => (topology, volume),
            EndCutSlab::SeparatedBoxSections{..} | EndCutSlab::BoxSection{..} | EndCutSlab::Pocket{..} | EndCutSlab::Split { .. } => {
                unreachable!("a connected axial interval cannot be a split result")
            }
        };
        append_profile_boundary(&mut topology, &shells);
        total[0] += q(volume[0]);
        total[1] += q(volume[1]);
        intervals.push(range);
        layer_volumes.push(volume);
    }
    topology.validate_topology_with_vertices(|_| Ok(()))?;
    let volume = outward(&total)?;
    if (volume[1] - volume[0]).next_up() > tolerance {
        return Err(unproved("Split volume tolerance exceeded"));
    }
    Ok(Some(EndCutSlab::Split {
        intervals,
        topology,
        volume,
        layer_volumes,
    }))
}

fn cut_layer(
    a: &Model,
    b: &Model,
    pa: &Profile,
    material: u8,
    stations: [f64; 2],
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let empty = || {
        Model::empty(a.tolerance_mm.max(b.tolerance_mm))
            .map(|m| Some(EndCutSlab::Solid(m, [0.; 2])))
    };
    if stations[0] >= stations[1] {
        return empty();
    }
    let Some(layer) = super::independent::axial_stations(a, pa.ends, stations) else {
        return Ok(None);
    };
    if certify_profile_containment(&layer, b)? {
        if material == 2 {
            return empty();
        }
        let volume = end_cut_source_volume(&layer, true, tolerance)?;
        return Ok(Some(EndCutSlab::Solid(layer, volume)));
    }
    Ok(
        profile_end_cut_region(&layer, b, tolerance, material)?.map(|(topology, volume)| {
            EndCutSlab::Trimmed {
                vertical: layer,
                topology,
                volume,
            }
        }),
    )
}
