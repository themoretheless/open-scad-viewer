//! World placement and exact-coordinate welding for scene exchange meshes.
use crate::{Mesh, Result, check};
use mesh_topology::weld::PointIndex;
pub struct Input {
    /// Three coordinates for every vertex, before the placement.
    pub positions: Vec<f64>,
    pub indices: Vec<usize>,
    pub transform: Vec<f64>,
}
/// Bounds of already placed exchange positions, including unreferenced vertices.
pub fn bounds(groups: &[Vec<f64>]) -> Result<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for positions in groups {
        check(
            positions.len() % 3 == 0,
            "Body bounds require complete coordinate triples.",
        )?;
        for p in positions.as_chunks::<3>().0 {
            check(
                p.iter().all(|v| v.is_finite()),
                "Body bounds require finite coordinates.",
            )?;
            for axis in 0..3 {
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
        }
    }
    check(min.iter().all(|v| v.is_finite()), "Select bodies.")?;
    Ok((min, max))
}
/// Rotate and uniformly scale around the selection bounds center, then translate.
pub fn selection_matrix(
    positions: &[Vec<f64>],
    delta: [f64; 3],
    axis: [f64; 3],
    angle: f64,
    scale: f64,
) -> Result<[[f64; 4]; 4]> {
    let (min, max) = bounds(positions)?;
    let center: [f64; 3] = std::array::from_fn(|i| min[i] * 0.5 + max[i] * 0.5);
    let magnitude = axis.iter().map(|x| x.abs()).fold(0., f64::max);
    if magnitude == 0. {
        return Err(math_core::Error::new("GEOMETRY_INVALID_INPUT", "Zero direction"));
    }
    let n = axis.map(|x| x / magnitude);
    let length = n[0].hypot(n[1]).hypot(n[2]);
    let n = n.map(|x| x / length);
    let (s, c) = angle.to_radians().sin_cos();
    let cross = [[0., -n[2], n[1]], [n[2], 0., -n[0]], [-n[1], n[0], 0.]];
    let mut matrix = [[0.; 4]; 4];
    matrix[3][3] = 1.;
    for i in 0..3 {
        for j in 0..3 {
            matrix[i][j] =
                scale * ((if i == j { c } else { 0. }) + s * cross[i][j] + (1. - c) * n[i] * n[j]);
        }
        matrix[i][3] = center[i] + delta[i] - (0..3).map(|j| matrix[i][j] * center[j]).sum::<f64>();
    }
    Ok(matrix)
}
/// One mesh of all placed inputs, with a common vertex for equal coordinates.
/// A closed surface that touches itself along an edge or at a corner keeps the
/// passes of the contact apart, so that whoever needs a solid gets one. Faces
/// keep their places in the order; those that a contact cuts in two go on at the end.
pub fn flatten(meshes: &[Input]) -> Result<Mesh> {
    let mut count = 0usize;
    for mesh in meshes {
        check(
            mesh.indices.len() % 3 == 0,
            "Scene flattening requires complete triangles.",
        )?;
        count = count
            .checked_add(mesh.indices.len() / 3)
            .filter(|&count| count <= crate::MAX_SCENE_TRIANGLES)
            .ok_or_else(|| {
                let limit = crate::MAX_SCENE_TRIANGLES;
                crate::error(format!("Mesh export exceeds {limit} triangles."))
            })?;
    }
    let mut result = Mesh {
        positions: Vec::new(),
        indices: Vec::new(),
        uv: None,
    };
    let mut known = PointIndex::new(meshes.iter().map(|mesh| mesh.positions.len() / 3).sum());
    for mesh in meshes {
        let m = &mesh.transform;
        check(
            m.len() == 16 && m.iter().all(|v| v.is_finite()) && m[12..] == [0., 0., 0., 1.],
            "Scene flattening requires a finite affine transform.",
        )?;
        check(
            mesh.positions.len() % 3 == 0
                && mesh.indices.iter().all(|&i| i < mesh.positions.len() / 3),
            "Malformed scene mesh.",
        )?;
        let mut map = Vec::with_capacity(mesh.positions.len() / 3);
        for point in mesh.positions.as_chunks::<3>().0 {
            // Keep the established translation-first binary64 evaluation order.
            let p: [f64; 3] = std::array::from_fn(|r| {
                m[r * 4 + 3]
                    + m[r * 4] * point[0]
                    + m[r * 4 + 1] * point[1]
                    + m[r * 4 + 2] * point[2]
            });
            check(
                p.iter().all(|v| v.is_finite()),
                "Nonfinite flattened scene coordinate.",
            )?;
            let next = result.positions.len() / 3;
            let index = known.find_or_insert(p, next, |i| {
                std::array::from_fn(|axis| result.positions[3 * i + axis])
            });
            if index == next {
                result.positions.extend(p);
            }
            map.push(index);
        }
        let determinant = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
            + m[2] * (m[4] * m[9] - m[5] * m[8]);
        check(
            determinant.is_finite(),
            "Nonfinite scene transform determinant.",
        )?;
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [map[t[0]], map[t[1]], map[t[2]]];
            result.indices.extend(if determinant < 0. {
                [a, c, b]
            } else {
                [a, b, c]
            });
        }
    }
    Ok(crate::solid::boolean::apart(result.clone()).unwrap_or(result))
}
/// Resize a selection about its shared minimum corner.
pub fn resize_matrix(groups: &[Vec<f64>], desired: [f64; 3]) -> Result<[[f64; 4]; 4]> {
    let (min, max) = bounds(groups)?;
    let mut matrix = [[0.; 4]; 4];
    matrix[3][3] = 1.;
    for axis in 0..3 {
        let span = max[axis] - min[axis];
        check(
            desired[axis].is_finite() && desired[axis] > 0. && span.is_finite() && span >= 1e-8,
            "Dimensions must be positive.",
        )?;
        let scale = desired[axis] / span;
        let offset = min[axis] - min[axis] * scale;
        check(
            scale.is_finite() && scale > 0. && offset.is_finite(),
            "Resize transform exceeds finite numeric range.",
        )?;
        matrix[axis][axis] = scale;
        matrix[axis][3] = offset;
    }
    Ok(matrix)
}
pub fn mirror_matrix(origin: [f64; 3], axis: [f64; 3]) -> Result<[[f64; 4]; 4]> {
    check(
        origin.iter().chain(&axis).all(|v| v.is_finite()),
        "Mirror requires finite plane coordinates.",
    )?;
    let scale = axis.iter().map(|v| v.abs()).fold(0., f64::max);
    check(scale > 0., "Mirror requires a nonzero plane normal.")?;
    let n = axis.map(|v| v / scale);
    let length = n[0].hypot(n[1]).hypot(n[2]);
    let n = n.map(|v| v / length);
    let distance = origin.iter().zip(n).map(|(a, b)| a * b).sum::<f64>();
    let mut matrix = [[0.; 4]; 4];
    matrix[3][3] = 1.;
    for i in 0..3 {
        for j in 0..3 {
            matrix[i][j] = if i == j { 1. } else { 0. };
            matrix[i][j] -= 2. * n[i] * n[j];
        }
        matrix[i][3] = 2. * distance * n[i];
    }
    check(
        matrix.iter().flatten().all(|v| v.is_finite()),
        "Mirror transform exceeds finite numeric range.",
    )?;
    Ok(matrix)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirror_plane_is_scale_invariant_and_rejects_zero_axis() {
        let expected = [
            [-1., 0., 0., 6.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ];
        for scale in [f64::from_bits(1), 1., f64::MAX] {
            assert_eq!(
                mirror_matrix([3., 0., 0.], [scale, 0., 0.]).unwrap(),
                expected
            );
        }
        assert!(mirror_matrix([0.; 3], [0.; 3]).is_err());
    }
    #[test]
    fn resize_uses_one_selection_pivot_and_refuses_flat_axes() {
        assert_eq!(
            resize_matrix(&[vec![10., 20., 30., 20., 40., 60.]], [2., 4., 6.]).unwrap(),
            [
                [0.2, 0., 0., 8.],
                [0., 0.2, 0., 16.],
                [0., 0., 0.2, 24.],
                [0., 0., 0., 1.]
            ]
        );
        assert!(resize_matrix(&[vec![0., 0., 0., 1., 1., 0.]], [1.; 3]).is_err());
        assert!(resize_matrix(&[vec![0., 0., 0., 1., 1., 1.]], [0., 1., 1.]).is_err());
    }
    fn mesh() -> Input {
        Input {
            positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
            indices: vec![0, 1, 2],
            transform: vec![
                1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
            ],
        }
    }
    #[test]
    fn exact_welding_and_reflected_winding() {
        let a = mesh();
        let mut b = mesh();
        b.transform[0] = -1.;
        let r = flatten(&[a, b]).unwrap();
        assert_eq!(
            r.positions,
            vec![0., 0., 0., 1., 0., 0., 0., 1., 0., -1., 0., 0.]
        );
        assert_eq!(r.indices, vec![0, 1, 2, 0, 2, 3]);
    }
    #[test]
    fn bodies_that_touch_stay_closed_solids_of_their_own() {
        let cube = crate::solid::primitives::cube([1.; 3], false).unwrap();
        let points = cube.positions.as_chunks::<3>().0;
        let placed = |[x, y, z]: [f64; 3]| Input {
            positions: cube.positions.clone(),
            indices: cube.indices.clone(),
            transform: vec![
                1., 0., 0., x, 0., 1., 0., y, 0., 0., 1., z, 0., 0., 0., 1.,
            ],
        };
        for offset in [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [3., 0., 0.]] {
            let mesh = flatten(&[placed([0.; 3]), placed(offset)]).unwrap();
            let report = mesh.inspect().unwrap();
            assert!(report.closed, "{offset:?}");
            assert_eq!(report.signed_volume_mm3, 2., "{offset:?}");
            assert_eq!(mesh.positions.len() / 3, 16, "{offset:?}");
            // Triangles keep their order, so whatever is known of each of them still holds.
            for (t, place) in mesh.indices.as_chunks::<3>().0.iter().zip(0..) {
                let source = cube.indices[3 * (place % 12)];
                let expected = points[source].map(|v| v);
                let offset = if place < 12 { [0.; 3] } else { offset };
                let point = mesh.point(t[0]).unwrap();
                assert_eq!(point, std::array::from_fn(|k| expected[k] + offset[k]));
            }
        }
    }
    #[test]
    fn malformed_inputs_refuse_without_partial_output() {
        let mut b = mesh();
        b.indices[0] = 99;
        assert!(flatten(&[mesh(), b]).is_err());
        let mut b = mesh();
        b.transform[12] = 1.;
        assert!(flatten(&[b]).is_err());
        let mut b = mesh();
        b.indices.push(0);
        assert!(flatten(&[b]).is_err());
    }
    #[test]
    fn body_bounds_cover_all_groups_and_validate_coordinates() {
        assert_eq!(
            bounds(&[vec![], vec![1., 2., 3., -4., 5., 6.], vec![7., -8., 9.]]).unwrap(),
            ([-4., -8., 3.], [7., 5., 9.])
        );
        assert!(bounds(&[]).is_err());
        assert!(bounds(&[vec![0.; 4]]).is_err());
        assert!(bounds(&[vec![0., 0., 0., f64::INFINITY, 1., 2.]]).is_err());
    }
}
