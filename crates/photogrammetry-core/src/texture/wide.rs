//! Triangles that reach far outside every photo that shows them closely, such
//! as a floor or table top of two triangles. Perspective explodes towards the
//! camera plane, so they cannot use photo positions as chart. They are laid
//! flat along an axis with the resolution of the best photo instead.
use super::{
    AtlasOptions,
    chart::{WIDE, axis_of},
    mesh::{Mesh, flood},
    select::blend,
    view::{Sight, View},
    work::Work,
};
use crate::{Result, math::*};
use std::collections::BTreeMap;

/// Visibility tests along each side of the part inside a photo.
const GRID: usize = 8;
/// Largest side of such a chart, as a share of the atlas.
const LARGEST_SIDE: f64 = 0.75;
/// Largest area of all such charts together, as a share of the atlas. The
/// other charts must not starve for a floor.
const LARGEST_AREA: f64 = 0.6;

#[derive(Clone, Copy)]
pub(super) struct Wide {
    /// Pixels per scene unit in the photo that shows a part best.
    pub photo: f64,
    /// Chart units per scene unit given to the triangle.
    pub density: f64,
    pub view: u32,
}

impl View<'_> {
    /// Best resolution at which the photo shows a part of the triangle, in
    /// pixels per scene unit; None when it shows nothing of it.
    pub fn wide_density(
        &self,
        depth: &[f32],
        mesh: &Mesh,
        t: usize,
        options: &AtlasOptions,
        work: &mut Work,
    ) -> Result<Option<f64>> {
        let p = mesh.corners(t).map(|q| self.camera.camera_point(q));
        let turned = self.turn(mesh.normal(t));
        // The distance of the camera from the plane has the same sign for all
        // its points: turned away here is turned away everywhere.
        if dot(turned, p[0]) >= 0. {
            return Ok(None);
        }
        let planes = self.frustum();
        let inside = |plane: &(V3, f64), q: V3| dot(plane.0, q) - plane.1;
        if planes
            .iter()
            .any(|plane| p.iter().all(|&q| inside(plane, q) <= 0.))
        {
            return Ok(None);
        }
        let mut polygon = p.to_vec();
        for plane in &planes {
            let old = std::mem::take(&mut polygon);
            for (i, &a) in old.iter().enumerate() {
                let b = old[(i + 1) % old.len()];
                let (da, db) = (inside(plane, a), inside(plane, b));
                if da >= 0. {
                    polygon.push(a);
                }
                if (da >= 0.) != (db >= 0.) {
                    polygon.push(add(a, scale(sub(b, a), da / (da - db))));
                }
            }
        }
        let length = norm(turned);
        let mut best: Option<f64> = None;
        for k in 2..polygon.len() {
            let part = [polygon[0], polygon[k - 1], polygon[k]];
            work.spend((GRID * GRID * 8) as u64)?;
            for i in 0..GRID {
                for j in 0..GRID - i {
                    let u = (i as f64 + 1. / 3.) / GRID as f64;
                    let v = (j as f64 + 1. / 3.) / GRID as f64;
                    let q = blend(part, [1. - u - v, u, v]);
                    let facing = -dot(turned, q) / (length * norm(q));
                    if facing >= options.min_view_cosine
                        && self.pixel(q).is_some()
                        && self.sight(depth, q, turned) != Sight::Hidden
                    {
                        let density = self.camera.focal / q[2] * facing.sqrt();
                        best = Some(best.map_or(density, |b| b.max(density)));
                    }
                }
            }
        }
        Ok(best)
    }
}

/// Give each connected flat region one resolution, and hold the charts within
/// the atlas. Labels of wide triangles must already be set.
pub(super) fn plan(
    wide: &mut BTreeMap<u32, Wide>,
    mesh: &Mesh,
    label: &[u32],
    options: &AtlasOptions,
) {
    let limit = LARGEST_SIDE * options.max_side as f64 - 2. * options.padding as f64;
    let mut seen = vec![false; label.len()];
    let mut total = 0.;
    let all: Vec<u32> = wide.keys().copied().collect();
    for &start in &all {
        let start = start as usize;
        if seen[start] || label[start] < WIDE {
            continue;
        }
        let region = flood(start, &mesh.neighbours, &mut seen, |t| {
            label[t] == label[start]
        });
        let (axis, [i, j]) = axis_of(label[start]);
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut density = 0f64;
        for &t in &region {
            for p in mesh.corners(t as usize) {
                for (k, v) in [p[i], p[j]].into_iter().enumerate() {
                    low[k] = low[k].min(v);
                    high[k] = high[k].max(v);
                }
            }
            // Seen along the axis a slanted triangle is shorter than it is.
            let n = mesh.normal(t as usize);
            if let Some(w) = wide.get(&t) {
                density = density.max(w.photo * norm(n) / n[axis].abs());
            }
        }
        let size = [high[0] - low[0], high[1] - low[1]];
        density = density.min(limit / size[0].max(size[1]));
        total += size[0] * size[1] * density * density;
        for t in region {
            if let Some(w) = wide.get_mut(&t) {
                w.density = density;
            }
        }
    }
    let room = LARGEST_AREA * (options.max_side as f64).powi(2);
    if total > room {
        let shrink = (room / total).sqrt();
        for w in wide.values_mut() {
            w.density *= shrink;
        }
    }
}
