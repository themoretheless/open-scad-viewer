//! Shared-circle assembly of a wall with one or two open annular rims.
//! The side of each ring is determined by the material in the meridian.
//! A blind end has two separate planar caps, not coincident overlapping disks.
use super::*;
pub(crate) mod bore;

#[derive(Clone, Copy)]
pub(crate) struct AxialProfile {
    pub r: [f64; 2],
    pub z: [f64; 2],
    pub bore: Option<f64>,
}

struct Rim {
    r: f64,
    vertices: [usize; 4],
}
impl Rim {
    fn build(b: &mut Builder, r: f64, z: f64) -> Self {
        Self {
            r,
            vertices: b.ring(r, z),
        }
    }
    fn cover(&self, b: &mut Builder, z: f64, hole: Option<&Self>, down: bool) {
        if self.r > 0. {
            b.cap(
                self.vertices,
                self.r,
                z,
                hole.map(|q| (q.vertices, q.r)),
                down,
            );
        }
    }
}

struct Wall {
    sides: [Rim; 2],
    inner: Option<[Rim; 2]>,
}
fn band(b: &mut Builder, r: [f64; 2], z: [f64; 2], reverse: bool) -> [Rim; 2] {
    let ends = std::array::from_fn(|i| Rim::build(b, r[i], z[i]));
    b.band(
        ends[0].vertices,
        ends[1].vertices,
        [r[0], z[0]],
        [r[1], z[1]],
        reverse,
    );
    ends
}
fn wall(b: &mut Builder, s: AxialProfile, rev: bool) -> Wall {
    Wall {
        sides: band(b, s.r, s.z, rev),
        inner: s.bore.map(|r| band(b, [r; 2], s.z, !rev)),
    }
}

pub(crate) fn axial_skin(
    outside: AxialProfile,
    cavity: AxialProfile,
    open: [bool; 2],
) -> Result<Model> {
    if open == [false, false] || outside.bore.is_some() != cavity.bore.is_some() {
        return Err(Error::new(
            "BREP_ANALYTIC_SHELL_TRANSITION_REFUSED",
            "Inconsistent annular rim ownership",
        ));
    }
    if let (Some(a), Some(b)) = (outside.bore, cavity.bore)
        && open == [true, true]
    {
        // Two disjoint concentric walls. They are independent bodies rather
        // than two components incorrectly assigned to one shell.
        let h = outside.z[1] - outside.z[0];
        let first = tube(outside.r[0], cavity.r[0], h)?;
        let second = tube(b, a, h)?;
        return crate::boolean_support::concatenate_bodies(&first, &second);
    }
    let mut b = Builder::new();
    let outer = wall(&mut b, outside, false);
    let pocket = wall(&mut b, cavity, true);
    for i in 0..2 {
        let down = i == 0;
        let x = outer.inner.as_ref().map(|pair| &pair[i]);
        let y = pocket.inner.as_ref().map(|pair| &pair[i]);
        if open[i] {
            let z = outside.z[i];
            if cavity.z[i] != z || cavity.r[i] <= 0. || cavity.r[i] >= outside.r[i] {
                return Err(Error::new(
                    "BREP_ANALYTIC_SHELL_TRANSITION_REFUSED",
                    "Lost an annular rim",
                ));
            }
            outer.sides[i].cover(&mut b, z, Some(&pocket.sides[i]), down);
            if let Some(inner) = y {
                inner.cover(&mut b, z, x, down);
            }
        } else {
            outer.sides[i].cover(&mut b, outside.z[i], x, down);
            pocket.sides[i].cover(&mut b, cavity.z[i], y, !down);
        }
    }
    b.finish()
}
