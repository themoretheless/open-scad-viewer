//! Each side is a trimmed planar patch. Its upper and lower curves can meet
//! at an end without introducing a pole or a zero-length vertical edge.
use super::*;

struct Plane {
    z0: Q,
    dz: Q,
}
impl Plane {
    fn v(&self, z: &Q) -> Result<f64> {
        ((z - &self.z0) / &self.dz)
            .to_f64()
            .filter(|v| (0.0..=1.0).contains(v))
            .ok_or_else(|| error("Unrepresentable graph wall height"))
    }
    fn rim(&self, b: &mut Builder, points: Arc, forward: bool) -> Result<Coedge> {
        let mut uv = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let x = if forward { i } else { 4 - i };
            uv.push(vec![x as f64 * 0.25, self.v(&p[2])?]);
        }
        let mut side = b.edge(points, [uv[0][0], uv[0][1]], [uv[4][0], uv[4][1]])?;
        side.pcurve = curve(uv);
        Ok(side)
    }
    fn vertical(
        &self,
        b: &mut Builder,
        wall: &Wall,
        cuts: &Heights,
        right: bool,
        wire: &mut Vec<Coedge>,
    ) -> Result<()> {
        let i = if right { 4 } else { 0 };
        let [x, y, lo] = &wall.low[i];
        let hi = &wall.high[i][2];
        let levels = cuts
            .get(&[x.clone(), y.clone()])
            .ok_or_else(|| error("Missing vertical graph partition"))?;
        let mut zs = levels.range(lo.clone()..=hi.clone()).collect::<Vec<_>>();
        if !right {
            zs.reverse();
        }
        let u = if right { 1. } else { 0. };
        let pole = |z: &Q| [x.clone(), y.clone(), z.clone()];
        for pair in zs.windows(2) {
            let a = self.v(pair[0])?;
            let c = self.v(pair[1])?;
            require(a != c, "Distinct wall heights collapse in the stored chart")?;
            wire.push(b.edge(vec![pole(pair[0]), pole(pair[1])], [u, a], [u, c])?);
        }
        Ok(())
    }
}

pub(super) fn add(b: &mut Builder, wall: Wall, cuts: &Heights) -> Result<()> {
    let z0 = wall
        .low
        .iter()
        .map(|p| &p[2])
        .min()
        .ok_or_else(|| error("Empty graph wall"))?;
    let z1 = wall
        .high
        .iter()
        .map(|p| &p[2])
        .max()
        .ok_or_else(|| error("Empty graph wall"))?;
    require(z0 < z1, "Empty graph side")?;
    let plane = Plane {
        z0: z0.clone(),
        dz: z1 - z0,
    };
    let mut controls = vec![];
    for i in [0, 4] {
        let [x, y, _] = &wall.low[i];
        let world = |z: &Q| b.point(&[x.clone(), y.clone(), z.clone()]);
        controls.push(vec![world(z0)?.to_vec(), world(z1)?.to_vec()]);
    }
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: controls,
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let mut wire = vec![plane.rim(b, wall.low.clone(), true)?];
    plane.vertical(b, &wall, cuts, true, &mut wire)?;
    wire.push(plane.rim(b, reversed(&wall.high), false)?);
    plane.vertical(b, &wall, cuts, false, &mut wire)?;
    b.push(surface, wire, false);
    Ok(())
}
