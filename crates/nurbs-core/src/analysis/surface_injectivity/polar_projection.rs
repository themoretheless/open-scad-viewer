use super::*;
use crate::numerics::progress::poll;

/// A nonlinear projection F=(atan2(y,x), sqrt(x*x+y*y)-z), with x,y,z
/// supplied as affine functions of the original position. A strictly positive
/// x hull establishes one continuous angle branch. One common Jacobian hull
/// and contraction over the entire chart prove global injectivity; successful
/// local cells alone are insufficient. Collapsed boundaries are not quotiented.
pub fn certify_polar_projection(
    s: &Surface,
    coordinates: [[f64; 4]; 3],
    subdivisions: usize,
    max_cells: usize,
) -> Result<Option<f64>> {
    let Some(global)=polar_projection_jacobian(s,coordinates,subdivisions,max_cells)? else {return Ok(None)};
    Ok(contraction(global)?.filter(|q| *q < 1.))
}



/// Continuous union of two original single-Bezier charts, joined at v=max.
/// The second chart is traversed backward. One global interval Jacobian
/// encloses every segment integral across both pieces. Positive principal
/// minors of that enclosure make every such integral nonsingular, including
/// segments crossing the seam. Exact controls and weights establish continuity.
pub fn certify_polar_join(
    a: &Surface,
    b: &Surface,
    coordinates: [[f64; 4]; 3],
    subdivisions: usize,
    max_cells: usize,
) -> Result<Option<PolarPMatrix>> {
    a.validate()?;
    b.validate()?;
    check(
        subdivisions > 0
            && subdivisions <= 64
            && max_cells > 0
            && max_cells <= 100000
            && coordinates.iter().flatten().all(|x| x.is_finite()),
        "Polar join requires finite coordinates and bounded work",
    )?;
    let single = |s: &Surface| {
        !s.periodic_u
            && !s.periodic_v
            && [
                (&s.knots_u, s.degree_u, s.control_points.len()),
                (&s.knots_v, s.degree_v, s.control_points[0].len()),
            ]
            .iter()
            .all(|(k, d, n)| {
                *n == *d + 1
                    && k[..=*d].iter().all(|v| *v == k[*d])
                    && k[*n..].iter().all(|v| *v == k[*n])
            })
    };
    if !single(a) || !single(b) || a.degree_u != b.degree_u {
        return Ok(None);
    }
    for u in 0..a.control_points.len() {
        let av = a.degree_v;
        let bv = b.degree_v;
        if a.control_points[u][av] != b.control_points[u][bv]
            || a.weights[u][av] != b.weights[u][bv]
        {
            return Ok(None);
        }
    }
    let required = polar_cells(a, subdivisions) + polar_cells(b, subdivisions);
    if required > max_cells {
        return Ok(None);
    }
    let mut global = [[I {
        lo: f64::INFINITY,
        hi: f64::NEG_INFINITY,
    }; 2]; 2];
    for (s, reverse) in [(a, false), (b, true)] {
        let Some(jac) = polar_projection_jacobian(s, coordinates, subdivisions, max_cells)? else {
            return Ok(None);
        };
        let widths = [
            I::point(s.knots_u[s.control_points.len()]).sub(I::point(s.knots_u[s.degree_u]))?,
            I::point(s.knots_v[s.control_points[0].len()]).sub(I::point(s.knots_v[s.degree_v]))?,
        ];
        for row in 0..2 {
            for axis in 0..2 {
                let mut value = jac[row][axis].mul(widths[axis])?;
                if reverse && axis == 1 {
                    value = value.mul(I::point(-1.))?;
                }
                global[row][axis] = hull([global[row][axis], value].into_iter());
            }
        }
    }
    let mut oriented = global;
    let mut signs = [1.; 2];
    for row in 0..2 {
        if global[row][row].lo > 0. {
        } else if global[row][row].hi < 0. {
            signs[row] = -1.;
            for axis in 0..2 {
                oriented[row][axis] = I::point(-1.).mul(global[row][axis])?;
            }
        } else {
            return Ok(None);
        }
    }
    let determinant = oriented[0][0]
        .mul(oriented[1][1])?
        .sub(oriented[0][1].mul(oriented[1][0])?)?;
    if oriented[0][0].lo <= 0. || oriented[1][1].lo <= 0. || determinant.lo <= 0. {
        return Ok(None);
    }
    Ok(Some(PolarPMatrix {
        coordinates,
        jacobian: global.map(|r| r.map(|v| [v.lo, v.hi])),
        row_signs: signs,
        diagonal_lower: [oriented[0][0].lo, oriented[1][1].lo],
        determinant_lower: determinant.lo,
    }))
}

pub(super) fn polar_projection_jacobian(
    s:&Surface,coordinates:[[f64;4];3],subdivisions:usize,max_cells:usize,
) -> Result<Option<[[I;2];2]>> {
    s.validate()?;
    check(
        subdivisions > 0 && subdivisions <= 64 && max_cells > 0 && max_cells <= 100_000
            && coordinates.iter().flatten().all(|x| x.is_finite()),
        "Polar projection requires finite coordinates, 1..64 subdivisions and 1..100000 cells",
    )?;
    if s.periodic_u || s.periodic_v || s.degree_u > 8 || s.degree_v > 8 { return Ok(None); }
    // Surface validation rejects disconnected full-multiplicity internal knots.
    let required = polar_cells(s,subdivisions);
    if required > max_cells { return Ok(None); }
    let mut global = [[I { lo: f64::INFINITY, hi: f64::NEG_INFINITY }; 2]; 2];
    let mut cells = 0;
    for u in s.degree_u..s.control_points.len() {
        for v in s.degree_v..s.control_points[0].len() {
            let ranges = [[s.knots_u[u], s.knots_u[u+1]], [s.knots_v[v], s.knots_v[v+1]]];
            if ranges.iter().any(|r| r[0] >= r[1]) { continue; }
            for i in 0..subdivisions { for j in 0..subdivisions {
                if cells == max_cells { return Ok(None); }
                poll("boundary check")?;
                let domain = std::array::from_fn(|k| {
                    let n = [i,j][k]; let [lo,hi] = ranges[k];
                    [if n == 0 { lo } else { lo+(hi-lo)*(n as f64/subdivisions as f64) },
                     if n+1 == subdivisions { hi } else { lo+(hi-lo)*((n+1) as f64/subdivisions as f64) }]
                });
                cells += 1;
                let Some(jac) = polar_section_jacobian(s, [u,v], domain, coordinates)? else { return Ok(None); };
                for row in 0..2 { for axis in 0..2 {
                    global[row][axis] = hull([global[row][axis],jac[row][axis]].into_iter());
                }}
            }}
        }
    }
    Ok(Some(global))
}
pub(super) fn polar_cells(s: &Surface, subdivisions: usize) -> usize {
    let active = |knots: &[f64],degree: usize,count: usize|
        (degree..count).filter(|&k| knots[k] < knots[k+1]).count();
    active(&s.knots_u,s.degree_u,s.control_points.len())
        * active(&s.knots_v,s.degree_v,s.control_points[0].len()) * subdivisions * subdivisions
}
pub fn polar_projection_candidates(s: &Surface) -> Result<Vec<[[f64;4];3]>> {
    s.validate()?;
    // Restrict automatic frame guesses to one clamped quadratic iso-curve.
    // The public verifier also accepts other degrees and explicit frames.
    if s.degree_u != 2 || s.control_points.len() != 3
        || !s.knots_u[..3].iter().all(|k| *k == s.knots_u[2])
        || !s.knots_u[3..].iter().all(|k| *k == s.knots_u[3])
        || !s.knots_v[..=s.degree_v].iter().all(|k| *k == s.knots_v[s.degree_v]) {
        return Ok(Vec::new());
    }
    let first: [f64;3]=s.control_points[0][0].as_slice().try_into().unwrap();
    let last: [f64;3]=s.control_points[2][0].as_slice().try_into().unwrap();
    let weights=[s.weights[0][0],2.*s.weights[1][0],s.weights[2][0]];
    let denominator=weights[0]+weights[1]+weights[2];
    let middle: [f64;3]=std::array::from_fn(|k|(first[k]*weights[0]+s.control_points[1][0][k]*weights[1]+last[k]*weights[2])/denominator);
    let a=std::array::from_fn(|k|middle[k]-first[k]);let b=std::array::from_fn(|k|last[k]-first[k]);
    let n=math_core::cross(a,b);let squared=math_core::dot(n,n);
    if !squared.is_finite() || squared==0. { return Ok(Vec::new()); }
    let an=math_core::dot(a,a);let bn=math_core::dot(b,b);
    let bx=math_core::cross(b,n);let nx=math_core::cross(n,a);
    let center: [f64;3]=std::array::from_fn(|k|first[k]+(an*bx[k]+bn*nx[k])/(2.*squared));
    let radial=std::array::from_fn(|k|middle[k]-center[k]);let radius=math_core::norm(radial);let normal=math_core::norm(n);
    if center.iter().any(|x|!x.is_finite()) || !radius.is_finite() || radius==0. || !normal.is_finite() || normal==0. { return Ok(Vec::new()); }
    let x=radial.map(|v|v/radius);let z=n.map(|v|v/normal);let y=math_core::cross(z,x);
    let affine=|direction: [f64;3]| [direction[0],direction[1],direction[2],-math_core::dot(direction,center)];
    let candidates=[1.,-1.].map(|sign|[affine(x),affine(y),affine(z.map(|v|v*sign))]);
    Ok(candidates.into_iter().filter(|c|c.iter().flatten().all(|v|v.is_finite())).collect())
}
pub(super) fn polar_section_jacobian(s: &Surface, span: [usize;2], domain: [[f64;2];2], coordinates: [[f64;4];3]) -> Result<Option<[[I;2];2]>> {
    let source = crate::curve_surface_composition::surface_net_on(s, span, domain)?;
    let mut net = Vec::new();
    for row in source {
        let mut projected = Vec::new();
        for h in row {
            let mut out = [I::point(0.);4]; out[3] = h[3];
            for k in 0..3 { for d in 0..4 {
                out[k] = out[k].add(h[d].mul(I::point(coordinates[k][d]))?)?;
            }}
            projected.push(out);
        }
        net.push(projected);
    }
    let mut position = [I { lo: f64::INFINITY, hi: f64::NEG_INFINITY };3];
    for h in net.iter().flatten() {
        if h[3].lo <= 0. { return Ok(None); }
        for k in 0..3 { position[k] = hull([position[k],h[k].div(h[3])?].into_iter()); }
    }
    let [x,y,_] = position;
    if x.lo <= 0. { return Ok(None); }
    // Squaring a signed interval is not the independent product I*I.
    let square = |a: I| -> Result<I> {
        let minimum = if a.lo <= 0. && a.hi >= 0. { 0. } else { a.lo.abs().min(a.hi.abs()) };
        let maximum = a.lo.abs().max(a.hi.abs());
        I::new((minimum*minimum).next_down().max(0.),(maximum*maximum).next_up())
    };
    let radial_squared = square(x)?.add(square(y)?)?;
    if radial_squared.lo <= 0. { return Ok(None); }
    let components: [PolarPoly;4] = std::array::from_fn(|k| net.iter().map(|row| row.iter().map(|h| h[k]).collect()).collect());
    let [nx,ny,nz,w] = &components;
    let squared = polar_poly_add(&polar_poly_mul(nx,nx)?, &polar_poly_mul(ny,ny)?, 1.)?;
    let squared_hull = hull(squared.iter().flatten().copied());
    if squared_hull.lo <= 0. { return Ok(None); }
    let sqrt_squared = I::new(squared_hull.lo.sqrt().next_down(), squared_hull.hi.sqrt().next_up())?;
    let weight = hull(w.iter().flatten().copied());
    let weight_squared = weight.mul(weight)?;
    let radial_denominator = weight_squared.mul(sqrt_squared)?.mul(I::point(2.))?;
    let mut result = [[I::point(0.);2];2];
    for axis in 0..2 {
        let dx = polar_poly_derivative(nx,axis,domain)?;
        let dy = polar_poly_derivative(ny,axis,domain)?;
        let dz = polar_poly_derivative(nz,axis,domain)?;
        let dw = polar_poly_derivative(w,axis,domain)?;
        let ds = polar_poly_derivative(&squared,axis,domain)?;
        let angular = polar_poly_add(&polar_poly_mul(nx,&dy)?, &polar_poly_mul(ny,&dx)?, -1.)?;
        let radial = polar_poly_add(&polar_poly_mul(w,&ds)?, &polar_poly_mul(&squared,&dw)?, -2.)?;
        let vertical = polar_poly_add(&polar_poly_mul(&dz,w)?, &polar_poly_mul(nz,&dw)?, -1.)?;
        result[0][axis] = hull(angular.iter().flatten().copied()).div(squared_hull)?;
        result[1][axis] = hull(radial.iter().flatten().copied()).div(radial_denominator)?
            .sub(hull(vertical.iter().flatten().copied()).div(weight_squared)?)?;
    }
    Ok(Some(result))
}
