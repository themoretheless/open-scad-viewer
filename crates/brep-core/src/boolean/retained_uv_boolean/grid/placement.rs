//! Orient a retained patch in its grid cell. The affine parameter map
//! must be exactly representable on *every* stored knot and trim control.
use super::*;
use layout::{Frame, Tile};

pub(super) fn exact(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|v| Q::from_float(*v).as_ref() == Some(x))
        .ok_or_else(|| refused("Grid parameter or homogeneous scale would require rounding"))
}
pub(super) fn rational(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| refused("Nonfinite input to the chart map"))
}

struct Cell {
    frame: Frame,
    domains: [[f64; 2]; 2],
    location: [usize; 2],
}
impl Cell {
    fn coord(&self, axis: usize, value: f64) -> Result<f64> {
        let [lo, hi] = self.domains[axis ^ usize::from(self.frame.swap)];
        if value < lo || value > hi || lo >= hi {
            return Err(refused("Trim or knot lies outside the clamped grid tile"));
        }
        let low = rational(lo)?;
        let high = rational(hi)?;
        let delta = if self.frame.flip[axis] {
            &high - rational(value)?
        } else {
            rational(value)? - &low
        };
        exact(&(Q::from_integer(self.location[axis].into()) + delta / (high - low)))
    }
    fn surface(&self, source: &Surface) -> Result<Surface> {
        let mut s = if self.frame.swap {
            nurbs_core::surface_edit::transpose(source)?
        } else {
            source.clone()
        };
        if self.frame.flip[0] {
            s.control_points.reverse();
            s.weights.reverse();
            s.knots_u.reverse();
        }
        if self.frame.flip[1] {
            for row in &mut s.control_points {
                row.reverse()
            }
            for row in &mut s.weights {
                row.reverse()
            }
            s.knots_v.reverse();
        }
        for (axis, knots) in [&mut s.knots_u, &mut s.knots_v].into_iter().enumerate() {
            for k in knots {
                *k = self.coord(axis, *k)?;
            }
        }
        s.validate()?;
        Ok(s)
    }

    fn edge(&self, m: &Model, original: &Coedge) -> Result<Coedge> {
        if original.pcurve.periodic || !cancellation::whole_use(m, original) {
            return Err(refused(
                "A grid merge requires complete nonperiodic trim clocks",
            ));
        }
        let mut edge = original.clone();
        for point in &mut edge.pcurve.control_points {
            let [x, y] = <&[f64; 2]>::try_from(point.as_slice())
                .map_err(|_| refused("Expected UV trim vertex"))?;
            let uv = if self.frame.swap { [*y, *x] } else { [*x, *y] };
            point[0] = self.coord(0, uv[0])?;
            point[1] = self.coord(1, uv[1])?;
        }
        if self.frame.negative() {
            let [a, b] = edge.pcurve.domain();
            let sum = rational(a)? + rational(b)?;
            let reversed = edge.pcurve.reverse()?;
            for (&k, &t) in edge.pcurve.knots.iter().rev().zip(&reversed.knots) {
                if rational(k)? + rational(t)? != sum {
                    return Err(refused("Pcurve reversal is not exact"));
                }
            }
            edge.reversed = !edge.reversed;
            edge.pcurve = reversed;
        }
        Ok(edge)
    }
}

pub(super) struct Patch {
    pub surface: Surface,
    pub sides: Vec<Coedge>,
    pub holes: Vec<Vec<Coedge>>,
}

pub(super) fn place(source: &Model, tile: &Tile, location: [usize; 2]) -> Result<Patch> {
    let face = &source.faces[tile.face];
    let cell = Cell {
        frame: tile.frame,
        location,
        domains: surface_uv_domains(&face.surface),
    };
    let surface = cell.surface(&face.surface)?;
    let mut sides = Vec::with_capacity(4);
    for target in 0..4 {
        let k = (0..4)
            .find(|&i| tile.frame.side(i) == target)
            .ok_or_else(|| refused("Missing side on a tensor patch"))?;
        sides.push(cell.edge(source, &source.loops[face.outer].coedges[tile.sides[k]])?);
    }
    let mut holes = Vec::new();
    for &idx in &face.holes {
        let mut wire = source.loops[idx]
            .coedges
            .iter()
            .map(|c| cell.edge(source, c))
            .collect::<Result<Vec<_>>>()?;
        if cell.frame.negative() {
            wire.reverse()
        }
        holes.push(wire);
    }
    Ok(Patch {
        surface,
        sides,
        holes,
    })
}
