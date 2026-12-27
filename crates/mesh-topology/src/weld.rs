//! Exact-coordinate welding in first-use order; nearby points stay distinct.
use crate::{MeshView, Result};
const NONE: u32 = u32::MAX;
/// Finds a point among those met before. Coordinates must be equal, signed zeros are.
/// Only numbers of points are kept here, their coordinates stay with the caller.
pub struct PointIndex {
    slots: Vec<u32>,
    shift: u32,
}
impl PointIndex {
    /// Room for this many different points.
    pub fn new(points: usize) -> Self {
        assert!(points < NONE as usize, "Too many points");
        let size = (2 * points).next_power_of_two().max(2);
        Self {
            slots: vec![NONE; size],
            shift: 64 - size.trailing_zeros(),
        }
    }
    /// The number of the earlier point that is equal to `point`, or `next`, which from now
    /// on belongs to it. `at` gives the coordinates of a point by its number.
    pub fn find_or_insert(
        &mut self,
        point: [f64; 3],
        next: usize,
        at: impl Fn(usize) -> [f64; 3],
    ) -> usize {
        // Adding zero gives both zeros the same bits.
        let hash = point.iter().fold(0_u64, |hash, v| {
            (hash.rotate_left(23) ^ (v + 0.).to_bits()).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        });
        let mut slot = (hash >> self.shift) as usize;
        loop {
            match self.slots[slot] {
                NONE => {
                    self.slots[slot] = next as u32;
                    return next;
                }
                other if at(other as usize) == point => return other as usize,
                _ => slot = (slot + 1) & (self.slots.len() - 1),
            }
        }
    }
}
#[derive(Debug, Clone)]
pub struct Welded {
    pub positions: Vec<f64>,
    pub indices: Vec<usize>,
}
impl Welded {
    pub fn view(&self) -> MeshView<'_> {
        MeshView::new(&self.positions, &self.indices)
    }
}
/// Validate all input buffers, discard unused vertices and UVs, and share only
/// identical coordinates. Signed zeros share identity; first-use values survive.
pub fn exact(mesh: &MeshView<'_>) -> Result<Welded> {
    mesh.validate()?;
    let points = mesh.positions.as_chunks::<3>().0;
    let mut positions: Vec<f64> = Vec::new();
    let mut known = PointIndex::new(points.len().min(mesh.indices.len()));
    let mut ids = vec![usize::MAX; points.len()];
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for &index in mesh.indices {
        if ids[index] == usize::MAX {
            let next = positions.len() / 3;
            ids[index] = known.find_or_insert(points[index], next, |i| {
                std::array::from_fn(|axis| positions[3 * i + axis])
            });
            if ids[index] == next {
                positions.extend_from_slice(&points[index]);
            }
        }
        indices.push(ids[index]);
    }
    let result = Welded { positions, indices };
    result.view().validate()?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_first_use_signed_zero_and_nearby_points_without_mutation() {
        let positions = [99., 99., 99., -0., 0., 0., 0., -0., 0., 1e-15, 0., 0.];
        let indices = [2, 1, 3];
        let result = exact(&MeshView::new(&positions, &indices)).unwrap();
        assert_eq!(result.indices, [0, 0, 1]);
        assert_eq!(result.positions.len(), 6);
        assert_eq!(result.positions[1].to_bits(), (-0_f64).to_bits());
        assert_eq!(positions[0], 99.);
        let mut view = MeshView::new(&positions, &indices);
        view.uv = Some(&[0.]);
        assert!(exact(&view).is_err());
    }
    #[test]
    fn matches_a_map_of_coordinates_for_grids_and_signed_zeros() {
        let mut seed = 0x9e37_79b9_u64;
        let mut random = |below: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        for round in 0..60 {
            let side = 1 + random(12);
            let step = [1., 0.1, 1e-12, 1e6][round % 4];
            let positions: Vec<f64> = (0..3 * (3 + random(700)))
                .map(|_| (random(side) as f64 - 1.) * step * if random(2) == 0 { -1. } else { 1. })
                .collect();
            let count = positions.len() as u64 / 3;
            let indices: Vec<usize> = (0..3 * random(900))
                .map(|_| random(count) as usize)
                .collect();
            let mut map = std::collections::BTreeMap::new();
            let mut expected = Vec::new();
            let ids: Vec<usize> = indices
                .iter()
                .map(|&i| {
                    let point = &positions[3 * i..3 * i + 3];
                    let next = expected.len() / 3;
                    let key: Vec<u64> = point.iter().map(|v| (v + 0.).to_bits()).collect();
                    *map.entry(key).or_insert_with(|| {
                        expected.extend_from_slice(point);
                        next
                    })
                })
                .collect();
            let welded = exact(&MeshView::new(&positions, &indices)).unwrap();
            assert_eq!(welded.indices, ids);
            let bits = |values: &[f64]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&welded.positions), bits(&expected));
        }
    }
}
