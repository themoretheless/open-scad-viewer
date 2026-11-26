pub fn source(size: f64, hole_lo: f64, hole_hi: f64) -> brep_core::Model {
    use nurbs_core::curve::Curve;
    let wire = |p: [[f64; 2]; 4]| {
        (0..4)
            .map(|i| Curve::from_polyline(vec![p[i].to_vec(), p[(i + 1) % 4].to_vec()]).unwrap())
            .collect()
    };
    let rings = [
        wire([[0., 0.], [size, 0.], [size, size], [0., size]]),
        wire([[1., 1.], [1., 2.], [2., 2.], [2., 1.]]),
        wire([
            [hole_lo, hole_lo],
            [hole_lo, hole_hi],
            [hole_hi, hole_hi],
            [hole_hi, hole_lo],
        ]),
    ];
    brep_core::prism::extrude(&rings, 0., 1.).unwrap()
}

/// Reproduce the unit UV chart used by saved five-millimetre extrusions.
pub fn legacy_source() -> brep_core::Model {
    let mut legacy = source(5., 3., 4.);
    for face in &mut legacy.0.faces {
        if face.holes.is_empty() {
            continue;
        }
        face.surface.knots_u = vec![0., 0., 1., 1.];
        face.surface.knots_v = vec![0., 0., 1., 1.];
        for wire in std::iter::once(&face.outer).chain(&face.holes) {
            for c in &mut legacy.0.loops[*wire].coedges {
                for p in &mut c.pcurve.control_points {
                    for x in p {
                        *x /= 5.;
                    }
                }
            }
        }
    }
    legacy
}
