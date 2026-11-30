//! Enclose the selected volume between the reflection plane and a parallel
//! section. At each y the two solids cut rectangles in the x-z plane.
use super::*;

impl TransverseProfileSolid {
    pub(super) fn slice_volume(
        &self,
        material: ProfileMaterial,
        level: f64,
        tolerance: f64,
    ) -> Result<[f64; 2]> {
        let a = &self.vertical;
        let b = &self.transverse;
        let height = q(a.ends[1]) - q(a.ends[0]);
        let length = q(b.ends[1]) - q(b.ends[0]);
        let common_low = q(a.ends[0]);
        let at = |y: &Q| {
            let x = extent(&q(a.radius), &q(a.weight), y);
            let z = extent(&q(b.radius), &q(b.weight), y);
            // A, B and A intersect B all have monotonically decreasing area.
            std::array::from_fn::<_, 3, _>(|k| {
                std::array::from_fn::<_, 2, _>(|i| {
                    q(2.)
                        * match k {
                            0 => &x[i] * &height,
                            1 => &z[i] * &length,
                            _ => &x[i] * (&z[i] - &common_low).max(Q::zero()),
                        }
                })
            })
        };
        let a_bit = i32::from(material.bits() & 1 != 0);
        let b_bit = i32::from(material.bits() & 2 != 0);
        let factors = [
            a_bit,
            b_bit,
            i32::from(material.bits() & 4 != 0) - a_bit - b_bit,
        ];
        let width = q(level.abs());
        let mut samples = vec![at(&Q::zero()), at(&width)];
        for _ in 0..16 {
            let n = samples.len() - 1;
            let step = &width / Q::from_integer(n.into());
            let mut total = [0.0_f64; 2];
            for pair in samples.windows(2) {
                for side in 0..2 {
                    let mut part = Q::zero();
                    for (k, &factor) in factors.iter().enumerate() {
                        let j = if factor < 0 { 1 - side } else { side };
                        part += q(f64::from(factor)) * &pair[1 - j][k][j];
                    }
                    let v = (&step * part)
                        .to_f64()
                        .ok_or_else(|| unproved("Profile slice volume overflow"))?;
                    total[side] = if side == 0 {
                        (total[0] + v.next_down()).next_down()
                    } else {
                        (total[1] + v.next_up()).next_up()
                    };
                }
            }
            if (total[1] - total[0]).next_up() <= tolerance {
                return Ok(total);
            }
            let mut finer = Vec::with_capacity(n * 2 + 1);
            for (i, sample) in samples.into_iter().enumerate() {
                finer.push(sample);
                if i < n {
                    finer.push(at(&(&step * Q::new((2 * i + 1).into(), 2.into()))));
                }
            }
            samples = finer;
        }
        Err(unproved("Profile slice volume exceeds integration budget"))
    }
}
