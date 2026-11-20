//! Planar STEP coordinates for a source-owned exact strip termination.
use super::*;
type Point = [f64; 3];

#[derive(Clone)]
pub struct StopPlane {
    origin: Point,
    normal: Point,
    x: Point,
    y: Point,
}

fn dot(a: Point, b: Point) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}
fn unit(p: Point) -> Result<Point> {
    let n = p[0].hypot(p[1]).hypot(p[2]);
    if n == 0. || !n.is_finite() {
        return Err(refuse("Singular planar stop frame"));
    }
    Ok(p.map(|x| x / n))
}

impl StopPlane {
    /// Construct an oriented frame, parallel to the supplied first ray at angle zero.
    pub fn from_endpoints(origin: Point, first: Point, last: Point, angle: f64) -> Result<Self> {
        if !angle.is_finite() {
            return Err(refuse("Non-finite planar frame angle"));
        }
        let ray = |p: Point| std::array::from_fn(|i| p[i] - origin[i]);
        let left = unit(ray(first))?;
        let normal = unit(cross(left, unit(ray(last))?))?;
        let right = unit(cross(normal, left))?;
        let (s, c) = angle.sin_cos();
        let x = unit(std::array::from_fn(|i| c * left[i] + s * right[i]))?;
        let y = unit(cross(normal, x))?;
        Ok(Self {
            origin,
            normal,
            x,
            y,
        })
    }

    /// Projection in physical millimetres. The original directed curve clock,
    /// knot partition and weights remain valid under this affine map.
    pub fn project(&self, curve: &Curve, tolerance: f64) -> Result<Curve> {
        curve.validate()?;
        if !tolerance.is_finite() || tolerance <= 0. || curve.control_points[0].len() != 3 {
            return Err(refuse(
                "Expected a spatial trim and positive finite tolerance",
            ));
        }
        let mut uv = curve.clone();
        for p in &mut uv.control_points {
            let delta = std::array::from_fn(|i| p[i] - self.origin[i]);
            if dot(delta, self.normal).abs() > tolerance {
                return Err(refuse("Trim outside planar stop tolerance"));
            }
            *p = vec![dot(delta, self.x), dot(delta, self.y)];
        }
        uv.validate()?;
        Ok(uv)
    }
    pub(super) fn emit(&self, w: &mut Writer) -> usize {
        let o = w.point(&self.origin);
        let n = w.emit(format!("DIRECTION('',({}))", floats(&self.normal)));
        let x = w.emit(format!("DIRECTION('',({}))", floats(&self.x)));
        let a = w.emit(format!("AXIS2_PLACEMENT_3D('',#{o},#{n},#{x})"));
        w.emit(format!("PLANE('',#{a})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_trim_retains_clock_and_rejects_out_of_plane_controls() {
        let plane =
            StopPlane::from_endpoints([2., 3., 4.], [3., 3., 4.], [2., 4., 4.], 0.).unwrap();
        let mut curve = Curve::from_polyline(vec![vec![3., 3., 4.], vec![2., 4., 4.]]).unwrap();
        curve.knots = vec![2., 2., 5., 5.];
        let uv = plane.project(&curve, 1e-7).unwrap();
        assert_eq!(uv.control_points, vec![vec![1., 0.], vec![0., 1.]]);
        assert_eq!(uv.knots, curve.knots);
        curve.control_points[0][2] += 1e-4;
        assert!(plane.project(&curve, 1e-7).is_err());
        assert!(StopPlane::from_endpoints([0.; 3], [1.; 3], [2.; 3], 0.).is_err());
    }
}
