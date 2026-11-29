use super::*;

pub(in crate::intersection::ss_intersection) struct AffineGraphExclusion {
    frames: [[Q; 4]; 2],
    support: Box4,
    native_to_xy: [[Q; 2]; 4],
    nets: [Net; 2],
    weights: Option<[Net; 2]>,
}

impl AffineGraphExclusion {
    pub(in crate::intersection::ss_intersection) fn new(source: &FiberSources) -> Result<Self> {
        // A verified affine view can span several original knot intervals
        // while preserving every native parameter used for box exclusion.
        let surfaces = source.evaluation_surfaces();
        let (frames, height_axis) = [[0, 1], [0, 2], [1, 0], [1, 2], [2, 0], [2, 1]]
            .into_iter()
            .find_map(|axes| {
                let [a, b] = surfaces.map(|surface| {
                    if axes == [0, 1] && constant_weights(surface) {
                        frame(surface)
                    } else {
                        crate::surface_injectivity::exact_affine_xy::frame_on(surface, axes)
                    }
                });
                Some(([a.ok()?, b.ok()?], 3 - axes[0] - axes[1]))
            })
            .ok_or_else(|| crate::input("Original surfaces have no common axis-aligned affine projection"))?;
        let geometries = surfaces.map(|surface| -> Result<_> {
            let height = surface.control_points[0][0][height_axis];
            if constant_weights(surface)
                || surface.control_points.iter().flatten().all(|point| point[height_axis] == height)
            {
                // A constant height cancels its denominator exactly, independently
                // of the weights used to prove the original projection.
                Ok((rational::coordinate_net(surface, height_axis, None)?, None))
            } else {
                let weights = rational::weight_net(surface)?;
                let height = rational::coordinate_net(surface, height_axis, Some(&weights))?;
                Ok((height, Some(weights)))
            }
        });
        let [a, b] = geometries;
        let [(ah, aw), (bh, bw)] = [a?, b?];
        let weights = if aw.is_none() && bw.is_none() {
            None
        } else {
            let ones = |net: &Net| vec![vec![Q::from_integer(1.into()); net[0].len()]; net.len()];
            Some([aw.unwrap_or_else(|| ones(&ah)), bw.unwrap_or_else(|| ones(&bh))])
        };
        let support = natural(source);
        let native_axis = |k: usize| -> Result<[Q; 2]> {
            let frame = &frames[k / 2];
            let axis = k % 2;
            let lo = q(support[k][0])?;
            let scale = &frame[axis + 2] / (q(support[k][1])? - &lo);
            let offset = &frame[axis] - &scale * lo;
            Ok([scale, offset])
        };
        let native_to_xy = [native_axis(0)?, native_axis(1)?, native_axis(2)?, native_axis(3)?];
        Ok(Self {
            frames,
            support,
            native_to_xy,
            nets: [ah, bh],
            weights,
        })
    }

    pub(in crate::intersection::ss_intersection) fn excludes(&self, domain: Box4) -> Result<bool> {
        Ok(self.aligned_gap(domain)?.is_none_or(|(gap, _)| excluded(&gap)))
    }

    pub(in crate::intersection::ss_intersection) fn matching_parameter(
        &self,
        axis: usize,
        value: f64,
    ) -> Result<[f64; 2]> {
        let other = (axis + 2) % 4;
        let [scale, offset] = &self.native_to_xy[other];
        let physical = self.project_axis(axis, [value; 2])?;
        let mapped = (&physical[0] - offset) / scale;
        Ok([cells::outward(&mapped, false)?, cells::outward(&mapped, true)?])
    }

    pub(in crate::intersection::ss_intersection) fn excludes_subdivided(
        &self,
        domain: Box4,
        max_cells: usize,
    ) -> Result<(bool, usize)> {
        if max_cells == 0 {
            return Ok((false, 0));
        }
        let Some((gap, cell)) = self.aligned_gap(domain)? else {
            return Ok((true, 1));
        };
        let active = cell.map(|[lo, hi]| lo < hi);
        let half = Q::new(1.into(), 2.into());
        let mut pending = vec![(gap, 0)];
        let mut used = 0;
        while let Some((net, depth)) = pending.pop() {
            if used == max_cells {
                return Ok((false, used));
            }
            used += 1;
            if excluded(&net) {
                continue;
            }
            if depth == 12 || !active.iter().any(|&axis| axis) {
                return Ok((false, used));
            }
            let preferred = depth % 2;
            let axis = if active[preferred] { preferred } else { 1 - preferred };
            let [left, right] = split_at(&net, axis, &half);
            pending.extend([(right, depth + 1), (left, depth + 1)]);
        }
        Ok((true, used))
    }

    fn project_axis(&self, axis: usize, bounds: [f64; 2]) -> Result<[Q; 2]> {
        let [scale, offset] = &self.native_to_xy[axis];
        let a = scale * q(bounds[0])? + offset;
        let b = scale * q(bounds[1])? + offset;
        Ok(if a <= b { [a, b] } else { [b, a] })
    }

    pub(super) fn project_chart(&self, domain: Box4) -> Result<Cell> {
        let intersect = |axis: usize| -> Result<[Q; 2]> {
            let [a, b] = self.project_axis(axis, domain[axis])?;
            let [c, d] = self.project_axis(axis + 2, domain[axis + 2])?;
            Ok([a.max(c), b.min(d)])
        };
        Ok([intersect(0)?, intersect(1)?])
    }

    pub(super) fn original_bounds(&self, cell: &Cell) -> Result<Box4> {
        let mut result = [[0.; 2]; 4];
        for (axis, bounds) in result.iter_mut().enumerate() {
            let [scale, offset] = &self.native_to_xy[axis];
            let [a, b] = &cell[axis % 2];
            let a = (a - offset) / scale;
            let b = (b - offset) / scale;
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            *bounds = [cells::outward(&lo, false)?, cells::outward(&hi, true)?];
        }
        Ok(result)
    }

    // Both height nets are reparameterized to the same physical rectangle.
    // Keep that exact rectangle for mapping coverage cells back to original UV.
    pub(super) fn aligned_gap(&self, domain: Box4) -> Result<Option<(Net, Cell)>> {
        let support = self.support;
        check(
            (0..4).all(|k| {
                let [lo, hi] = domain[k];
                support[k][0] <= lo && lo <= hi && hi <= support[k][1]
            }),
            "Affine graph exclusion window leaves natural support",
        )?;
        let frames = &self.frames;
        let mut nets = self.nets.clone();
        let mut weights = self.weights.clone();
        let mut physical = full_cell();
        for (axis, bounds) in physical.iter_mut().enumerate() {
            let [a, b] = self.project_axis(axis, domain[axis])?;
            let [c, d] = self.project_axis(axis + 2, domain[axis + 2])?;
            let (lo, hi) = (a.max(c), b.min(d));
            if lo > hi {
                return Ok(None);
            }
            for side in 0..2 {
                let frame = &frames[side];
                let t = (&lo - &frame[axis]) / &frame[axis + 2];
                let u = (&hi - &frame[axis]) / &frame[axis + 2];
                restrict_affine_net(&mut nets[side], axis, &t, &u);
                if let Some(weights) = &mut weights {
                    restrict_affine_net(&mut weights[side], axis, &t, &u);
                }
            }
            *bounds = [lo, hi];
        }
        if let Some(weights) = weights {
            // Positive denominators leave the sign and zero set invariant.
            let a = rational::product(&nets[0], &weights[1]);
            let b = rational::product(&nets[1], &weights[0]);
            return Ok(Some((b.iter().zip(&a)
                .map(|(b, a)| b.iter().zip(a).map(|(b, a)| b - a).collect())
                .collect(), physical)));
        }
        let rows = nets[0].len().max(nets[1].len());
        let columns = nets[0][0].len().max(nets[1][0].len());
        for net in &mut nets {
            while net.len() < rows {
                *net = elevate(net, 0);
            }
            while net[0].len() < columns {
                *net = elevate(net, 1);
            }
        }
        let gap = nets[1]
            .iter()
            .zip(&nets[0])
            .map(|(b, a)| b.iter().zip(a).map(|(b, a)| b - a).collect())
            .collect();
        Ok(Some((gap, physical)))
    }
}

fn restrict_affine_net(net: &mut Net, axis: usize, t: &Q, u: &Q) {
    let reversed = t > u;
    let (start, end) = if reversed { (u, t) } else { (t, u) };
    let [prefix, _] = split_at(net, axis, end);
    *net = if end.is_zero() {
        prefix
    } else {
        let [_, suffix] = split_at(&prefix, axis, &(start / end));
        suffix
    };
    if reversed {
        if axis == 0 {
            net.reverse();
        } else {
            net.iter_mut().for_each(|row| row.reverse());
        }
    }
}
