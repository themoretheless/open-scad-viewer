//! Which photo colours which triangle: best view first, then large calm regions.
use super::{
    AtlasOptions,
    mesh::{Mesh, NONE, flood},
    view::{Sight, View},
    wide::Wide,
    work::Work,
};
use crate::{Result, math::*};
use std::collections::BTreeMap;

/// Best views remembered per triangle with their score.
const KEPT: usize = 6;
const SMOOTH_PASSES: usize = 10;
const ABSORB_PASSES: usize = 4;
/// Regions below this many triangles try to join a neighbour region.
pub(super) const SMALL_REGION: usize = 12;
/// A view never replaces a better one when its score falls below this share.
const LOWEST_SHARE: f32 = 0.25;
/// The same for a view that is not among the best few.
const EXTRA_SHARE: f32 = 0.5;
/// Least cosine at which a speck may follow its surroundings into their photo.
const SPECK_COSINE: f64 = 0.1;
const NO_VIEW: u16 = u16::MAX;

#[derive(Clone, Copy)]
struct Candidates {
    view: [u16; KEPT],
    score: [f32; KEPT],
    /// One bit for every photo that shows the whole triangle.
    shown: [u64; super::MAX_ATLAS_IMAGES.div_ceil(64)],
}
impl Candidates {
    const EMPTY: Self = Self {
        view: [NO_VIEW; KEPT],
        score: [0.; KEPT],
        shown: [0; super::MAX_ATLAS_IMAGES.div_ceil(64)],
    };
    fn insert(&mut self, view: u16, score: f32) {
        // Strict comparison keeps the earlier photo on ties.
        let Some(slot) = (0..KEPT).find(|&i| score > self.score[i]) else {
            return;
        };
        for i in (slot + 1..KEPT).rev() {
            self.view[i] = self.view[i - 1];
            self.score[i] = self.score[i - 1];
        }
        self.view[slot] = view;
        self.score[slot] = score;
    }
}

pub(super) struct Selection<'a, 'b> {
    mesh: &'a Mesh<'a>,
    views: &'a [Option<View<'b>>],
    candidates: Vec<Candidates>,
    /// Triangles that reach too far out of the photos for a chart in one.
    wide: BTreeMap<u32, Wide>,
}

pub(super) struct Choice {
    /// Photo per triangle, [`NONE`] where no photo gives it a chart.
    pub label: Vec<u32>,
    /// Some photo shows the triangle well enough.
    pub shown: Vec<bool>,
    pub wide: BTreeMap<u32, Wide>,
}

fn area(c: &[[f64; 2]; 3]) -> f64 {
    let [a, b, c] = *c;
    0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()
}

impl<'a, 'b> Selection<'a, 'b> {
    pub fn new(mesh: &'a Mesh<'a>, views: &'a [Option<View<'b>>]) -> Self {
        Self {
            mesh,
            views,
            candidates: vec![Candidates::EMPTY; mesh.len()],
            wide: BTreeMap::new(),
        }
    }

    /// Score of a triangle that a photo shows completely: its area there, as if
    /// it had the calm normal. Neighbours then rank the photos alike. None when
    /// it is turned away by more than `min_cosine` or has no chart there.
    fn plain_score(&self, view: &View, t: usize, min_cosine: f64) -> Option<f64> {
        let p = self.mesh.corners(t).map(|q| view.camera.camera_point(q));
        let turned = view.turn(self.mesh.normal(t));
        let middle = scale(add(add(p[0], p[1]), p[2]), 1. / 3.);
        let facing = -dot(turned, middle) / (norm(turned) * norm(middle));
        if facing.is_nan() || facing < min_cosine {
            return None;
        }
        let calm = -dot(view.turn(self.mesh.calm(t)), middle) / norm(middle);
        let calm = calm.max(0.05);
        let flat = chart_points(view, self.mesh.corners(t))?;
        Some(area(&flat) * calm * calm / facing)
    }

    /// Score every triangle in one view.
    pub fn add_view(
        &mut self,
        index: usize,
        depth: &[f32],
        options: &AtlasOptions,
        work: &mut Work,
    ) -> Result<()> {
        let views = self.views;
        let Some(view) = &views[index] else {
            return Ok(());
        };
        for t in 0..self.mesh.len() {
            work.spend(4)?;
            if self.mesh.empty[t] {
                continue;
            }
            let Some([a, b, c]) = chart_points(view, self.mesh.corners(t)) else {
                if let Some(density) = view.wide_density(depth, self.mesh, t, options, work)? {
                    let best = self.wide.entry(t as u32).or_insert(Wide {
                        photo: 0.,
                        density: 0.,
                        view: index as u32,
                    });
                    if density > best.photo {
                        *best = Wide {
                            photo: density,
                            density,
                            view: index as u32,
                        };
                    }
                }
                continue;
            };
            let Some(score) = self.plain_score(view, t, options.min_view_cosine) else {
                continue;
            };
            let p = self.mesh.corners(t).map(|q| view.camera.camera_point(q));
            let turned = view.turn(self.mesh.normal(t));
            let edge = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
            let longest = edge(a, b).max(edge(b, c)).max(edge(c, a));
            let n = ((longest / 4.).ceil() as usize).clamp(1, 16);
            let (mut seen, mut all) = (0, 0);
            for i in 0..n {
                for j in 0..n - i {
                    let u = (i as f64 + 1. / 3.) / n as f64;
                    let v = (j as f64 + 1. / 3.) / n as f64;
                    let q = blend(p, [1. - u - v, u, v]);
                    work.spend(16)?;
                    all += 1;
                    seen += usize::from(
                        view.pixel(q).is_some() && view.sight(depth, q, turned) != Sight::Hidden,
                    );
                }
            }
            if seen > 0 {
                let share = seen as f64 / all as f64;
                let own = &mut self.candidates[t];
                own.insert(index as u16, (score * share * share) as f32);
                if seen == all {
                    own.shown[index / 64] |= 1 << (index % 64);
                }
            }
        }
        Ok(())
    }

    /// Score in this view relative to the best view of the triangle.
    fn share(&self, t: usize, view: u16, options: &AtlasOptions) -> Option<f32> {
        let own = &self.candidates[t];
        if view == NO_VIEW || own.score[0] <= 0. {
            return None;
        }
        if let Some(i) = own.view.iter().position(|&v| v == view) {
            return Some(own.score[i] / own.score[0]);
        }
        let index = view as usize;
        if own.shown[index / 64] >> (index % 64) & 1 == 0 {
            return None;
        }
        let view = self.views[index].as_ref()?;
        let score = self.plain_score(view, t, options.min_view_cosine)?;
        let share = score as f32 / own.score[0];
        (share >= EXTRA_SHARE).then_some(share)
    }

    /// A triangle that no single photo covers keeps a distant photo that does
    /// only when the closer ones add little.
    fn settle_wide(&mut self) {
        let (mesh, views, candidates) = (self.mesh, self.views, &mut self.candidates);
        self.wide.retain(|&t, wide| {
            let t = t as usize;
            let own = candidates[t].view[0];
            let Some(view) = views.get(own as usize).and_then(Option::as_ref) else {
                return true;
            };
            let Some(flat) = chart_points(view, mesh.corners(t)) else {
                return true;
            };
            let density = (area(&flat) / (0.5 * norm(mesh.normal(t)))).sqrt();
            if wide.photo <= 1.5 * density {
                return false;
            }
            candidates[t] = Candidates::EMPTY;
            true
        });
    }

    pub fn choose(mut self, options: &AtlasOptions, work: &mut Work) -> Result<Choice> {
        self.settle_wide();
        let mut label: Vec<u16> = self.candidates.iter().map(|c| c.view[0]).collect();
        self.follow(&mut label);
        if options.smoothing > 0. {
            for _ in 0..SMOOTH_PASSES {
                if !self.smooth(&mut label, options, work)? {
                    break;
                }
                self.follow(&mut label);
            }
            self.absorb(&mut label, options, work)?;
            self.follow(&mut label);
        }
        Ok(Choice {
            label: label
                .into_iter()
                .map(|v| if v == NO_VIEW { NONE } else { v as u32 })
                .collect(),
            shown: (0..self.mesh.len())
                .map(|t| {
                    self.candidates[t].view[0] != NO_VIEW || self.wide.contains_key(&(t as u32))
                })
                .collect(),
            wide: self.wide,
        })
    }

    /// Triangles without area take the photo of a neighbour, so that they
    /// connect the parts they lie between instead of separating them.
    fn follow(&self, label: &mut [u16]) {
        for t in (0..label.len()).filter(|&t| self.mesh.empty[t]) {
            let around = self.mesh.neighbours[t].iter().filter(|&&n| n != NONE);
            label[t] = around.map(|&n| label[n as usize]).min().unwrap_or(NO_VIEW);
        }
    }

    /// One pass over all triangles; false when nothing changed.
    fn smooth(&self, label: &mut [u16], options: &AtlasOptions, work: &mut Work) -> Result<bool> {
        let mut changed = false;
        for t in 0..label.len() {
            work.spend(8)?;
            let own = &self.candidates[t];
            if own.view[0] == NO_VIEW {
                continue;
            }
            let around = self.mesh.neighbours[t].map(|n| {
                if n == NONE {
                    NO_VIEW
                } else {
                    label[n as usize]
                }
            });
            let mut best = (f32::NEG_INFINITY, label[t]);
            // A photo beyond the best few matters only if a neighbour has it.
            for &view in own.view.iter().chain(&around) {
                let same = around.iter().filter(|&&v| v == view).count();
                let Some(share) = self.share(t, view, options).filter(|&s| s >= LOWEST_SHARE)
                else {
                    continue;
                };
                let value = share + options.smoothing as f32 * same as f32;
                if value > best.0 {
                    best = (value, view);
                }
            }
            changed |= best.1 != label[t];
            label[t] = best.1;
        }
        Ok(changed)
    }

    /// Single triangles cannot leave a small region one by one, so whole small
    /// regions move to the neighbour they share most edges with.
    fn absorb(&self, label: &mut [u16], options: &AtlasOptions, work: &mut Work) -> Result<()> {
        let neighbours = &self.mesh.neighbours;
        for _ in 0..ABSORB_PASSES {
            let mut moved = false;
            let mut seen = vec![false; label.len()];
            for start in 0..label.len() {
                if seen[start] {
                    continue;
                }
                let region = flood(start, neighbours, &mut seen, |t| label[t] == label[start]);
                work.spend(region.len() as u64 * 4)?;
                if region.len() >= SMALL_REGION {
                    continue;
                }
                let mut around: Vec<(usize, u16)> = Vec::new();
                for &t in &region {
                    for &n in &neighbours[t as usize] {
                        if n == NONE || label[n as usize] == label[start] {
                            continue;
                        }
                        let view = label[n as usize];
                        match around.iter_mut().find(|a| a.1 == view) {
                            Some(a) => a.0 += 1,
                            None => around.push((1, view)),
                        }
                    }
                }
                around.retain(|a| a.1 != NO_VIEW);
                around.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                let solid = || {
                    let all = region.iter().map(|&t| t as usize);
                    all.filter(|&t| !self.mesh.empty[t])
                };
                let fits = |view: u16| {
                    solid().all(|t| {
                        self.share(t, view, options)
                            .is_some_and(|s| s >= LOWEST_SHARE)
                    })
                };
                let target = around.iter().map(|a| a.1).find(|&view| fits(view));
                let target = target.or_else(|| {
                    let mut views = around.iter().map(|a| a.1);
                    views.find(|&view| self.is_speck(solid(), view, options))
                });
                if let Some(view) = target {
                    for &t in &region {
                        label[t as usize] = view;
                    }
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        Ok(())
    }

    /// True for a region whose own chart would be more padding than content and
    /// that faces the photo enough not to fold over there. It may ride along
    /// even if it is hidden there: its texels then come from another
    /// photo, or from the vertex colours when there is none.
    fn is_speck(
        &self,
        region: impl Iterator<Item = usize>,
        view: u16,
        options: &AtlasOptions,
    ) -> bool {
        let Some(view) = self.views[view as usize].as_ref() else {
            return false;
        };
        let mut total = 0.;
        for t in region {
            if self.wide.contains_key(&(t as u32))
                || self.plain_score(view, t, SPECK_COSINE).is_none()
            {
                return false;
            }
            let corners = self.mesh.corners(t);
            let depth = view.camera.camera_point(corners[0])[2];
            total += 0.5 * norm(self.mesh.normal(t)) * (view.camera.focal / depth).powi(2);
        }
        // A square chart of side s with borders b takes (s + b)^2 texels, twice
        // its own area when s is b / (sqrt(2) - 1).
        let border = 1. + 2. * options.padding as f64;
        total < (border / (std::f64::consts::SQRT_2 - 1.)).powi(2)
    }
}

/// Photo pixels per scene unit, over all triangles with a view; zero without any.
pub(super) fn resolution(mesh: &Mesh, views: &[Option<View>], label: &[u32]) -> f64 {
    let (mut pixels, mut world) = (0., 0.);
    for (t, &v) in label.iter().enumerate() {
        let Some(view) = views.get(v as usize).and_then(Option::as_ref) else {
            continue;
        };
        if let Some(flat) = chart_points(view, mesh.corners(t)) {
            pixels += area(&flat);
            world += 0.5 * norm(mesh.normal(t));
        }
    }
    if world > 0. {
        (pixels / world).sqrt()
    } else {
        0.
    }
}

pub(super) fn blend(p: [V3; 3], w: [f64; 3]) -> V3 {
    std::array::from_fn(|k| p[0][k] * w[0] + p[1][k] * w[1] + p[2][k] * w[2])
}

pub(super) fn chart_points(view: &View, world: [V3; 3]) -> Option<[[f64; 2]; 3]> {
    let [a, b, c] = world.map(|p| view.chart_point(p));
    Some([a?, b?, c?])
}
