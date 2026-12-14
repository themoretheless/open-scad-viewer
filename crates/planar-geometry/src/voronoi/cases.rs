mod cell_tests {
    use super::super::*;

    #[test]
    fn triangle_inset_offsets_each_original_edge_once() {
        let polygon = vec![[0., 0.], [8., 0.], [4., 4. * 3f64.sqrt()]];
        let inset = inset_polygon(polygon, 0.5);
        assert_eq!(inset.len(), 3);
        for i in 0..3 {
            let a = inset[i];
            let b = inset[(i + 1) % 3];
            assert!(((a[0] - b[0]).hypot(a[1] - b[1]) - (8. - 3f64.sqrt())).abs() < 1e-10);
        }
    }

    #[test]
    fn oversized_inset_returns_empty_without_indexing_removed_vertices() {
        assert!(inset_polygon(vec![[0., 0.], [1., 0.], [0., 1.]], 2.).is_empty());
    }

    #[test]
    fn honeycomb_does_not_apply_web_jitter() {
        let regular =
            generate_lightening_cells([0., 0.], [1., 9.], "honeycomb", 6., 0.2, 42., 0.).unwrap();
        let candidate =
            generate_lightening_cells([0., 0.], [1., 9.], "honeycomb", 6., 0.2, 99., 1.).unwrap();
        assert_eq!(candidate, regular);
    }
}

mod tests {
    use super::super::*;

    fn base_opts(pattern: &str) -> VoronoiLatticeOptions {
        VoronoiLatticeOptions {
            min: [0.0, 0.0],
            max: [100.0, 68.0],
            pattern: pattern.into(),
            cell: 16.0,
            rib: 2.4,
            seed: 1.0,
            jitter: 0.7,
            overhang_angle: None,
            stress_gradient: 0.0,
            gradient_mode: GradientMode::None,
            corner_radius: 0.0,
            slope: 0.0,
            frame: 0.0,
            keep_out: Vec::new(),
            max_sites: 400,
        }
    }

    #[test]
    fn supports_all_patterns_and_voronoi_alias() {
        let v = generate_voronoi_cells(&base_opts("voronoi")).unwrap();
        let w = generate_voronoi_cells(&base_opts("web")).unwrap();
        assert_eq!(v, w);
        assert!(v.len() >= 12);
        for pat in ["honeycomb", "isogrid", "triangles", "grid"] {
            assert!(!generate_voronoi_cells(&base_opts(pat)).unwrap().is_empty());
        }
    }

    #[test]
    fn enforces_overhang_roof_limit_across_all_edges() {
        for angle in [35.0, 45.0] {
            let mut o = base_opts("voronoi");
            o.frame = 3.0;
            o.overhang_angle = Some(angle);
            let cells = generate_voronoi_cells(&o).unwrap();
            assert!(!cells.is_empty());
            for poly in &cells {
                for i in 0..poly.len() {
                    let a = poly[i];
                    let b = poly[(i + 1) % poly.len()];
                    let dx = b[0] - a[0];
                    let dy = b[1] - a[1];
                    let len = dx.hypot(dy);
                    if len < 1e-6 {
                        continue;
                    }
                    // CCW winding: outward normal is [dy/len, -dx/len].
                    let ny = -dx / len;
                    if ny > 1e-5 {
                        let edge_angle = ny.min(1.0).asin().to_degrees();
                        assert!(edge_angle <= angle + 1e-4, "angle {edge_angle} > {angle}");
                    }
                }
            }
        }
    }

    #[test]
    fn applies_stress_gradients_keep_out_slope_and_rounding() {
        let mut vert = base_opts("voronoi");
        vert.stress_gradient = 1.5;
        vert.gradient_mode = GradientMode::Vertical;
        vert.frame = 3.0;
        let vert_cells = generate_voronoi_cells(&vert).unwrap();
        assert!(!vert_cells.is_empty());

        let mut rad = base_opts("voronoi");
        rad.stress_gradient = 1.0;
        rad.gradient_mode = GradientMode::Radial;
        rad.corner_radius = 2.0;
        rad.slope = 0.2;
        rad.keep_out = vec![[15.0, 20.0, 40.0, 68.0]];
        let rad_cells = generate_voronoi_cells(&rad).unwrap();
        assert!(!rad_cells.is_empty());
        for poly in &rad_cells {
            assert!(!polygon_overlaps_aabb(poly, [15.0, 20.0, 40.0, 68.0]));
        }
    }

    #[test]
    fn returns_empty_when_framed_domain_cannot_fit_cells() {
        let mut o = base_opts("voronoi");
        o.max = [8.0, 68.0];
        o.frame = 3.5;
        assert!(generate_voronoi_cells(&o).unwrap().is_empty());
    }
}
