use super::*;
#[cfg(test)]
use polygon_core::solid::tessellation::{self,Options};

pub use bridge_cad::patches::{NurbsSurfaceAdapter,tessellate_nurbs};

/// Exact piecewise-linear NURBS curves from ordered mesh boundary vertices.
/// This transfers polygon data into the spline library; it does not infer the
/// original smooth surface. Closed loops are clamped curves, not periodic data.
pub fn boundary_curves(mesh: &Mesh) -> Result<Vec<Curve>> {
    mesh.boundary_loops()?
        .iter()
        .map(|l| {
            let points = l
                .iter()
                .map(|i| mesh.point(*i).map(|p| p.to_vec()))
                .collect::<polygon_core::Result<Vec<_>>>()?;
            Curve::from_polyline(points)
        })
        .collect()
}

#[test]
fn repeated_knots_are_exact_mesh_edges_in_both_directions_and_survive_clipping() {
    let source = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-2., -2., 0., 3., 3.],
        knots_v: vec![1., 1., 4., 5., 5.],
        control_points: [-2., 0., 3.]
            .into_iter()
            .map(|x: f64| {
                [1., 4., 5.]
                    .into_iter()
                    .map(|y: f64| vec![x, y, x.abs() + (y - 4.).abs()])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    for trim in [
        None,
        Some(tessellation::Trim {
            outer: vec![[-1., 2.], [2., 1.5], [2.5, 5.], [-0.5, 4.5]],
            holes: vec![],
        }),
    ] {
        let options = Options {
            segments_u: 2,
            segments_v: 1,
            trim,
            max_triangles: None,
        };
        let built = tessellate_nurbs(&source, &options).unwrap();
        let uv = built.mesh.uv.as_ref().unwrap();
        for tri in built.mesh.indices.chunks_exact(3) {
            for (axis, cut) in [(0, 0.), (1, 4.)] {
                let coord = |i: &usize| uv[i * 2 + axis];
                assert!(
                    !tri.iter().any(|i| coord(i) < cut - 1e-12)
                        || !tri.iter().any(|i| coord(i) > cut + 1e-12)
                );
            }
        }
        assert!(uv.chunks_exact(2).any(|p| p == [0., 4.]));
        let small = Options {
            max_triangles: Some(8),
            ..options
        };
        assert!(tessellate_nurbs(&source, &small).is_err());
    }
}
