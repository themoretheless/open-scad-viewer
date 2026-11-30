//! Exact changes of Cartesian frame for a certified transverse arrangement.
use super::*;
use std::array::from_fn;

type Vector = [Q; 3];
fn dot(a: &Vector, b: &Vector) -> Q {
    (0..3).map(|i| &a[i] * &b[i]).sum()
}
fn vector(p: &[f64]) -> Vector {
    from_fn(|i| q(p[i]))
}
fn direction(a: &[f64], b: &[f64]) -> Option<Vector> {
    let d: Vector = from_fn(|i| q(b[i]) - q(a[i]));
    let norm2 = dot(&d, &d);
    if norm2.is_zero() {
        return None;
    }
    let norm = Q::new(norm2.numer().sqrt(), norm2.denom().sqrt());
    if &norm * &norm != norm2 {
        return None;
    }
    Some(d.map(|x| x / &norm))
}
fn exact_f64(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|v| v.is_finite() && q(*v) == *x)
        .ok_or_else(|| unproved("Inexact transverse frame coordinate"))
}

pub(super) struct Frame {
    axes: [Vector; 3],
    inverse: [Vector; 3],
    determinant: Q,
    // Local coordinates of the world-space origin of the profile frame, before translation.
    offset: Vector,
}

impl Frame {
    pub(super) fn horizontal_rotation(m: &Model) -> Option<(Self, [Q; 2])> {
        let wall = m.faces.iter().find(|f| f.surface.periodic_u)?;
        let row = wall.surface.control_points.first()?;
        let x = direction(row.first()?, row.get(1)?)?;
        if !x[1].is_zero() {
            return None;
        }
        let rotation = [x[0].clone(), x[2].clone()];
        let axes = [
            x,
            [q(0.), q(1.), q(0.)],
            [-rotation[1].clone(), q(0.), rotation[0].clone()],
        ];
        Some((
            Self {
                inverse: axes.clone(),
                axes,
                determinant: q(1.),
                offset: from_fn(|_| q(0.)),
            },
            rotation,
        ))
    }
    fn infer(a: &Model, b: &Model) -> Option<Self> {
        let wall = |m: &Model| m.faces.iter().position(|f| f.surface.periodic_u);
        let pa = &a.faces[wall(a)?].surface.control_points;
        let pb = &b.faces[wall(b)?].surface.control_points;
        let p0 = pa.first()?.first()?;
        let p1 = pa.get(1)?.first()?;
        let p2 = pa.get(2)?.first()?;
        let b0 = pb.first()?.first()?;
        let b1 = pb.get(1)?.first()?;
        let b2 = pb.get(2)?.first()?;
        let cross = |a: &Vector, b: &Vector| -> Vector {
            from_fn(|i| &a[(i + 1) % 3] * &b[(i + 2) % 3] - &a[(i + 2) % 3] * &b[(i + 1) % 3])
        };
        let diff = |a: &[f64], b: &[f64]| -> Vector { from_fn(|i| q(b[i]) - q(a[i])) };
        let ratio = |a: &Vector, b: &Vector| -> Option<Q> {
            let i = b.iter().position(|v| !v.is_zero())?;
            let r = &a[i] / &b[i];
            (r > Q::zero() && (0..3).all(|i| a[i] == &r * &b[i])).then_some(r)
        };
        let x = diff(p2, p1);
        let y = diff(p0, p1);
        let z_b = diff(b1, b2);
        ratio(&diff(b0, pb.first()?.get(1)?), &x)?;
        ratio(&diff(p0, pa.first()?.get(1)?), &z_b)?;
        let radius_ratio = ratio(&diff(b0, b1), &y)?;
        let unit = direction(p2, p1)
            .zip(direction(p0, p1))
            .zip(direction(b1, b2));
        let axes = match unit {
            Some(((x, y), z)) if cross(&x, &y) == z => [x, y, z],
            _ => [x, y, z_b.map(|v| v / &radius_ratio)],
        };
        let cofactors: [Vector; 3] = from_fn(|i| cross(&axes[(i + 1) % 3], &axes[(i + 2) % 3]));
        let determinant = dot(&axes[0], &cofactors[0]);
        if determinant <= Q::zero() {
            return None;
        }
        let inverse = cofactors.map(|row| row.map(|x| x / &determinant));
        let offset = [
            dot(&vector(p2), &inverse[0]),
            dot(&vector(p0), &inverse[1]),
            dot(&vector(b2), &inverse[2]),
        ];
        Some(Self {
            axes,
            inverse,
            determinant,
            offset,
        })
    }
    fn local_tolerance(&self, world: f64) -> Result<f64> {
        if !world.is_finite() || world <= 0. {
            return Err(unproved("Invalid world volume tolerance"));
        }
        let t = q(world) / &self.determinant;
        let v = t.to_f64().unwrap_or(f64::MAX).min(f64::MAX);
        let v = if q(v) > t { v.next_down() } else { v };
        if v <= 0. {
            return Err(unproved("Unrepresentable local tolerance"));
        }
        Ok(v)
    }
    fn world_volume(&self, bounds: [f64; 2], t: f64) -> Result<[f64; 2]> {
        let mut result = [0.; 2];
        for (i, x) in bounds.into_iter().enumerate() {
            let exact = q(x) * &self.determinant;
            let v = exact
                .to_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| unproved("World volume overflow"))?;
            result[i] = if i == 0 && q(v) > exact {
                v.next_down()
            } else if i == 1 && q(v) < exact {
                v.next_up()
            } else {
                v
            };
        }
        if q(result[1]) - q(result[0]) > q(t) {
            return Err(unproved("World volume tolerance exceeded"));
        }
        Ok(result)
    }
    fn identity(&self) -> bool {
        self.offset.iter().all(Zero::is_zero)
            && (0..3).all(|i| (0..3).all(|j| self.axes[i][j] == q(if i == j { 1. } else { 0. })))
    }
    pub(super) fn local(&self, m: &Model) -> Result<Model> {
        m.validate()?;
        let mut result = m.clone();
        let topology = &mut *result;
        let points = topology
            .vertices
            .iter_mut()
            .map(|v| v.point.as_mut_slice())
            .chain(
                topology
                    .edges
                    .iter_mut()
                    .flat_map(|e| e.curve.control_points.iter_mut().map(Vec::as_mut_slice)),
            )
            .chain(topology.faces.iter_mut().flat_map(|f| {
                f.surface
                    .control_points
                    .iter_mut()
                    .flatten()
                    .map(Vec::as_mut_slice)
            }));
        for p in points {
            let world = vector(p);
            for (i, axis) in self.inverse.iter().enumerate() {
                p[i] = exact_f64(&(dot(&world, axis) - &self.offset[i]))?;
            }
        }
        crate::transform_plane_charts::reexpress(m, &mut result)?;
        result.validate()?;
        Ok(result)
    }
    fn world(&self, t: &mut ProfileBoundary) -> Result<()> {
        for vertex in &mut t.vertices {
            let local = vertex.point;
            for w in 0..3 {
                for side in 0..2 {
                    let value: Q = (0..3)
                        .map(|l| {
                            let k = &self.axes[l][w];
                            let end = if *k < Q::zero() { 1 - side } else { side };
                            k * (q(local[l][end]) + &self.offset[l])
                        })
                        .sum();
                    let x = value
                        .to_f64()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| unproved("Profile frame overflow"))?;
                    vertex.point[w][side] = if side == 0 && q(x) > value {
                        x.next_down()
                    } else if side == 1 && q(x) < value {
                        x.next_up()
                    } else {
                        x
                    };
                }
            }
        }
        for p in t
            .faces
            .iter_mut()
            .flat_map(|f| f.surface.control_points.iter_mut().flatten())
        {
            let local: Vector = from_fn(|i| q(p[i]) + &self.offset[i]);
            for (w, out) in p.iter_mut().enumerate() {
                *out = exact_f64(&(0..3).map(|l| &local[l] * &self.axes[l][w]).sum())?;
            }
        }
        Ok(())
    }
}

pub struct PlacedTransverseProfile {
    local: TransverseProfileSolid,
    frame: Option<Frame>,
    world_topology: Option<ProfileBoundary>,
    volume: [f64; 2],
}

impl PlacedTransverseProfile {
    pub fn intersect(a: &Model, b: &Model, tol: f64) -> Result<Option<Self>> {
        a.validate()?;
        b.validate()?;
        let Some(frame) = Frame::infer(a, b) else {
            return Ok(None);
        };
        let frame = (!frame.identity()).then_some(frame);
        let local = if let Some(f) = &frame {
            intersect_capped_transverse_profiles(
                &f.local(a)?,
                &f.local(b)?,
                f.local_tolerance(tol)?,
            )?
        } else {
            intersect_capped_transverse_profiles(a, b, tol)?
        };
        let Some(local) = local else { return Ok(None) };
        let world_topology = if let Some(f) = &frame {
            let mut t = local.topology().clone();
            f.world(&mut t)?;
            Some(t)
        } else {
            None
        };
        let volume = match &frame {
            Some(f) => f.world_volume(local.volume_bounds(), tol)?,
            None => local.volume_bounds(),
        };
        Ok(Some(Self {
            volume,
            local,
            frame,
            world_topology,
        }))
    }
    pub fn topology(&self) -> &ProfileBoundary {
        self.world_topology
            .as_ref()
            .unwrap_or_else(|| self.local.topology())
    }
    pub fn volume_bounds(&self) -> [f64; 2] {
        self.volume
    }
    fn place(&self, mut body: ProfileMaterialBody, t: f64) -> Result<ProfileMaterialBody> {
        if let Some(f) = &self.frame {
            body.volume_bounds = f.world_volume(body.volume_bounds, t)?;
            f.world(&mut body.topology)?
        }
        Ok(body)
    }
    fn local_tolerance(&self, t: f64) -> Result<f64> {
        self.frame.as_ref().map_or(Ok(t), |f| f.local_tolerance(t))
    }
    pub fn select_material(&self, m: ProfileMaterial, t: f64) -> Result<ProfileMaterialBody> {
        self.place(self.local.select_material(m, self.local_tolerance(t)?)?, t)
    }
    pub fn subtract_symmetry_box(
        &self,
        m: ProfileMaterial,
        b: &Model,
        t: f64,
    ) -> Result<Option<ProfileMaterialBody>> {
        let local;
        let b = if let Some(f) = &self.frame {
            local = f.local(b)?;
            &local
        } else {
            b
        };
        self.local
            .subtract_symmetry_box(m, b, self.local_tolerance(t)?)?
            .map(|v| self.place(v, t))
            .transpose()
    }
    fn with_cutters<const N: usize, T>(
        &self,
        boxes: [&Model; N],
        run: impl FnOnce([&Model; N]) -> Result<T>,
    ) -> Result<T> {
        let Some(f) = &self.frame else {
            return run(boxes);
        };
        let local = boxes
            .iter()
            .map(|b| f.local(b))
            .collect::<Result<Vec<_>>>()?;
        run(std::array::from_fn(|i| &local[i]))
    }
    pub fn tighter_profile_cutters<const N: usize>(
        &self,
        m: ProfileMaterial,
        b: [&Model; N],
        t: f64,
    ) -> Result<Vec<usize>> {
        self.with_cutters(b, |boxes| {
            self.local
                .tighter_profile_cutters(m, boxes, self.local_tolerance(t)?)
        })
    }
    pub fn subtract_crossed_boxes<const N: usize>(
        &self,
        m: ProfileMaterial,
        b: [&Model; N],
        t: f64,
    ) -> Result<Option<ProfileMaterialBody>> {
        self.with_cutters(b, |boxes| {
            self.local
                .subtract_crossed_boxes(m, boxes, self.local_tolerance(t)?)
        })?
        .map(|v| self.place(v, t))
        .transpose()
    }
}
