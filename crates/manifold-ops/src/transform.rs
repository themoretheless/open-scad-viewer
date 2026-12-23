//! Controlled deformations (item 50) and refinement (item 43).
//!
//! [`transform`] applies an affine matrix and reverses the winding when the
//! linear part reflects, so a closed outward mesh stays outward. Loop
//! refinement wraps `subdivision_core::Cage::loop_subdivide`; midpoint
//! refinement (linear, shape-preserving) is implemented here because
//! subdivision-core offers only smoothing schemes for triangles.

use crate::geom::{cross, dot, point};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum TransformError {
    InvalidInput(String),
    /// Matrix has a non-finite entry, a projective row, or a (near) singular linear part.
    InvalidMatrix(String),
    /// Refinement output failed the manifold re-check.
    NotPreserved,
}

impl std::fmt::Display for TransformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(message) | Self::InvalidMatrix(message) => f.write_str(message),
            Self::NotPreserved => f.write_str("Refinement broke the topology; the mesh was not changed"),
        }
    }
}
impl std::error::Error for TransformError {}

#[derive(Debug, Clone)]
pub struct Transformed {
    pub positions: Vec<f64>,
    pub indices: Vec<usize>,
    /// True when the matrix reflects and the winding was reversed.
    pub orientation_flipped: bool,
    pub determinant: f64,
}

fn buffers(positions: &[f64], indices: &[usize]) -> Result<(), TransformError> {
    if !positions.len().is_multiple_of(3)
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| i >= positions.len() / 3)
    {
        return Err(TransformError::InvalidInput(
            "malformed mesh buffers".into(),
        ));
    }
    if positions.iter().any(|v| !v.is_finite()) {
        return Err(TransformError::InvalidInput("non-finite coordinate".into()));
    }
    Ok(())
}

/// Apply a row-major affine 4x4 matrix (`p' = M * [p, 1]`).
pub fn transform(
    positions: &[f64],
    indices: &[usize],
    m: [[f64; 4]; 4],
) -> Result<Transformed, TransformError> {
    buffers(positions, indices)?;
    if m.iter().flatten().any(|v| !v.is_finite()) {
        return Err(TransformError::InvalidMatrix("non-finite entry".into()));
    }
    if m[3] != [0.0, 0.0, 0.0, 1.0] {
        return Err(TransformError::InvalidMatrix(
            "last row must be [0, 0, 0, 1]".into(),
        ));
    }
    let r = |i: usize| [m[i][0], m[i][1], m[i][2]];
    let det = dot(r(0), cross(r(1), r(2)));
    let scale = (0..3).map(|i| dot(r(i), r(i)).sqrt()).product::<f64>();
    if det.abs().partial_cmp(&(1e-12 * scale)) != Some(std::cmp::Ordering::Greater) {
        return Err(TransformError::InvalidMatrix("singular linear part".into()));
    }
    let out = (0..positions.len() / 3)
        .flat_map(|i| {
            let p = point(positions, i);
            std::array::from_fn::<f64, 3, _>(|k| dot(r(k), p) + m[k][3])
        })
        .collect();
    let flipped = det < 0.0;
    let indices = if flipped {
        indices.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect()
    } else {
        indices.to_vec()
    };
    Ok(Transformed {
        positions: out,
        indices,
        orientation_flipped: flipped,
        determinant: det,
    })
}

/// Split every triangle into four through edge midpoints, `levels` times (shape unchanged).
pub fn refine_midpoint(
    positions: &[f64],
    indices: &[usize],
    levels: usize,
) -> Result<(Vec<f64>, Vec<usize>), TransformError> {
    buffers(positions, indices)?;
    if levels > 6 {
        return Err(TransformError::InvalidInput(
            "at most 6 refinement levels".into(),
        ));
    }
    let (mut p, mut t) = (positions.to_vec(), indices.to_vec());
    for _ in 0..levels {
        let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
        let mut next = Vec::with_capacity(t.len() * 4);
        for f in t.chunks(3) {
            let mut m = [0; 3];
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                m[k] = *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (pa, pb) = (point(&p, a), point(&p, b));
                    p.extend((0..3).map(|c| 0.5 * (pa[c] + pb[c])));
                    p.len() / 3 - 1
                });
            }
            next.extend([
                f[0], m[0], m[2], f[1], m[1], m[0], f[2], m[2], m[1], m[0], m[1], m[2],
            ]);
        }
        t = next;
    }
    Ok((p, t))
}

/// Follow [`refine_midpoint`] or [`refine_loop`] with attributes stored per triangle corner
/// (`3 * stride` values per triangle), such as normals or UV.
///
/// New corners take the mean of the two ends of their edge inside the same triangle, so a seam or a
/// hard edge stays where it was. Normals are averaged like any value: normalise them afterwards.
/// Triangle `t` of the input becomes triangles `t * 4^levels ..` of the output, so an id per triangle
/// is repeated `4^levels` times.
pub fn refine_corner_attributes(corners: &[f64], stride: usize, levels: usize) -> Result<Vec<f64>, TransformError> {
    if stride == 0 || levels > 6 || !corners.len().is_multiple_of(stride.saturating_mul(3)) {
        return Err(TransformError::InvalidInput(
            "corner attributes need 3 records per triangle and at most 6 levels".into(),
        ));
    }
    if corners.iter().any(|v| !v.is_finite()) {
        return Err(TransformError::InvalidInput("non-finite attribute".into()));
    }
    let mut values = corners.to_vec();
    for _ in 0..levels {
        let mut next = Vec::with_capacity(values.len() * 4);
        for triangle in values.chunks(3 * stride) {
            let corner = |k: usize| &triangle[stride * k..stride * (k + 1)];
            let middle = |k: usize| corner(k).iter().zip(corner((k + 1) % 3)).map(|(a, b)| 0.5 * (a + b));
            for k in 0..3 {
                next.extend_from_slice(corner(k));
                next.extend(middle(k));
                next.extend(middle((k + 2) % 3));
            }
            (0..3).for_each(|k| next.extend(middle(k)));
        }
        values = next;
    }
    Ok(values)
}

/// Loop subdivision via `subdivision-core`; the output is re-checked to keep
/// the input's manifold class (closed stays closed).
pub fn refine_loop(
    positions: &[f64],
    indices: &[usize],
    levels: usize,
) -> Result<(Vec<f64>, Vec<usize>), TransformError> {
    buffers(positions, indices)?;
    let before = manifold_core::check(positions, indices);
    if !before.is_manifold_with_boundary() {
        return Err(TransformError::InvalidInput(
            "input must be manifold (boundary allowed)".into(),
        ));
    }
    let cage = subdivision_core::Cage::from_faces(
        (0..positions.len() / 3)
            .map(|i| point(positions, i))
            .collect(),
        indices.chunks(3).map(|t| t.to_vec()).collect(),
    )
    .map_err(|e| TransformError::InvalidInput(e.message))?;
    let out = cage
        .loop_subdivide(levels)
        .map_err(|e| TransformError::InvalidInput(e.message))?;
    let p: Vec<f64> = out.vertices.iter().flatten().copied().collect();
    let t: Vec<usize> = out.faces.iter().flatten().copied().collect();
    let after = manifold_core::check(&p, &t);
    let ok = if before.is_manifold() {
        after.is_manifold()
    } else {
        after.is_manifold_with_boundary()
    };
    if !ok {
        return Err(TransformError::NotPreserved);
    }
    Ok((p, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::fixtures::{cuboid, sphere, volume};

    #[test]
    fn mirror_keeps_outward_orientation() {
        let (p, t) = cuboid([0.0; 3], [1.0, 2.0, 3.0]);
        let mirror = [
            [-1.0, 0.0, 0.0, 5.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let out = transform(&p, &t, mirror).unwrap();
        assert!(out.orientation_flipped);
        assert!((volume(&out.positions, &out.indices) - 12.0).abs() < 1e-12);
        assert!(manifold_core::check(&out.positions, &out.indices).is_manifold());
        let rot = [
            [0.0, -1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        assert!(!transform(&p, &t, rot).unwrap().orientation_flipped);
        let singular = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        assert!(matches!(
            transform(&p, &t, singular),
            Err(TransformError::InvalidMatrix(_))
        ));
        let projective = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0, 1.0],
        ];
        assert!(matches!(
            transform(&p, &t, projective),
            Err(TransformError::InvalidMatrix(_))
        ));
    }

    #[test]
    fn refinements_keep_manifoldness() {
        let (p, t) = cuboid([0.0; 3], [1.0; 3]);
        let (mp, mt) = refine_midpoint(&p, &t, 2).unwrap();
        assert_eq!(mt.len(), t.len() * 16);
        assert!(manifold_core::check(&mp, &mt).is_manifold());
        assert!((volume(&mp, &mt) - 1.0).abs() < 1e-12);
        let (sp, st) = sphere(1.0, 6, 8);
        let (lp, lt) = refine_loop(&sp, &st, 2).unwrap();
        assert_eq!(lt.len(), st.len() * 16);
        assert!(manifold_core::check(&lp, &lt).is_manifold());
        let v = volume(&lp, &lt);
        assert!(v > 0.0 && v < volume(&sp, &st));
    }

    #[test]
    fn corner_attributes_follow_both_refinements() {
        let (p, t) = sphere(5.0, 6, 8);
        let at_corners = |p: &[f64], t: &[usize]| -> Vec<f64> { t.iter().flat_map(|&v| point(p, v)).collect() };
        // Positions carried as attributes must equal the refined positions.
        let (q, u) = refine_midpoint(&p, &t, 2).unwrap();
        let carried = refine_corner_attributes(&at_corners(&p, &t), 3, 2).unwrap();
        assert_eq!(carried.len(), 3 * u.len());
        for (a, b) in carried.iter().zip(at_corners(&q, &u)) {
            assert!((a - b).abs() < 1e-12);
        }
        // Loop refinement moves the vertices but keeps the same triangle and corner order.
        assert_eq!(refine_loop(&p, &t, 1).unwrap().1.len(), 4 * t.len());
        let names: Vec<f64> = t.iter().map(|&v| v as f64).collect();
        let named = refine_corner_attributes(&names, 1, 1).unwrap();
        let (_, l) = refine_loop(&p, &t, 1).unwrap();
        for (corner, &v) in l.iter().enumerate() {
            if v < p.len() / 3 {
                assert_eq!(named[corner], v as f64);
            }
        }
        assert!(refine_corner_attributes(&names[1..], 1, 1).is_err());
        assert!(refine_corner_attributes(&[f64::NAN; 3], 1, 1).is_err());
    }
}
