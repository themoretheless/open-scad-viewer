//! Isolate the intersection of a rational quadrant and a ray y = kx.
use super::*;
use num_traits::Signed;

fn outward(pair: [Q; 2]) -> Result<[f64; 2]> {
    let [lo, hi] = pair;
    Ok([
        lo.to_f64()
            .ok_or_else(|| unproved("Ray port overflow"))?
            .next_down(),
        hi.to_f64()
            .ok_or_else(|| unproved("Ray port overflow"))?
            .next_up(),
    ])
}

impl TransverseProfileSolid {
    pub(super) fn inclined_port(&self, curve: &str, slope: f64) -> Result<[[f64; 2]; 3]> {
        let a = &self.vertical;
        let b = &self.transverse;
        let k = q(slope);
        let xr = if curve.starts_with("right-end:") || curve.starts_with("left-end:") {
            let x = q(b.ends[usize::from(curve.starts_with("right-end:"))]);
            [x.clone(), x]
        } else {
            // X decreases and Y increases along the positive quadrant.
            let r = q(a.radius);
            let w = q(a.weight);
            let at = |t: &Q| {
                let u = q(1.) - t;
                let m = q(2.) * &w * t * &u;
                let d = &u * &u + &m + t * t;
                [(&u * &u + &m) * &r / &d, (t * t + &m) * &r / &d]
            };
            let (mut l, mut h) = (q(0.), q(1.));
            for _ in 0..48 {
                let t = (&l + &h) / q(2.);
                let [x, y] = at(&t);
                if y < k.abs() * x { l = t } else { h = t }
            }
            let x = [at(&h)[0].clone(), at(&l)[0].clone()];
            if curve.ends_with(":-x") {
                [-x[1].clone(), -x[0].clone()]
            } else {
                x
            }
        };
        let mut yr = [&k * &xr[0], &k * &xr[1]];
        yr.sort();
        let zr = if curve.starts_with("top-rim:") {
            [q(a.ends[1]), q(a.ends[1])]
        } else if curve.starts_with("wall-cap:") {
            [q(a.ends[0]), q(a.ends[0])]
        } else if curve.starts_with("wall-roof:")
            || curve.starts_with("right-end:")
            || curve.starts_with("left-end:")
        {
            let mut y = yr.clone().map(|v| v.abs());
            y.sort();
            let r = q(b.radius);
            let w = q(b.weight);
            let z = [
                extent(&r, &w, &y[1])[0].clone(),
                extent(&r, &w, &y[0])[1].clone(),
            ];
            if curve.ends_with(":lower") {
                [-z[1].clone(), -z[0].clone()]
            } else {
                z
            }
        } else {
            return Err(unproved("Unexpected inclined rim"));
        };
        Ok([outward(xr)?, outward(yr)?, outward(zr)?])
    }
}
