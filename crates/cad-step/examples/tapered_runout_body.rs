use brep_core::region_replacement as r;
use nurbs_core::{
    surface::Surface,
    surface_blend::{Options, Trace},
};
fn supports() -> [Surface; 2] {
    let a = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 4., 0.]],
            vec![vec![4., 0., 0.], vec![4., 4., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let mut b = a.clone();
    for p in b.control_points.iter_mut().flatten() {
        p[2] = p[1];
        p[1] = 4.;
    }
    [a, b]
}
fn request(width: f64) -> ([Trace; 2], Options) {
    (
        [
            Trace {
                at: 1. - width / 4.,
                along: [0.25, 0.75],
            },
            Trace {
                at: width / 4.,
                along: [0.25, 0.75],
            },
        ],
        Options {
            gains: [width / 4.; 2],
            ..Default::default()
        },
    )
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory =
        std::path::PathBuf::from(std::env::args().nth(1).ok_or("Expected output directory")?);
    let mut faces = supports();
    // Both supports meet along (x, 4, 0). Scale the end section about that
    // edge, so the longitudinal variation changes the shape of the fillet.
    for face in &mut faces {
        for point in &mut face.control_points[1] {
            point[1] = 4. + (point[1] - 4.) * 1.25;
            point[2] *= 1.25;
        }
    }
    let (traces, options) = request(2.);
    let strip = r::build_g2_end_runout(
        [&faces[0], &faces[1]],
        traces,
        options,
        [[1, 0, 0], [0, 1, 1]],
        1e-7,
        1e-8,
        r::ContactQualificationLimits::default(),
    )
    .unwrap();
    assert!(strip.transition().complete && strip.transition().within_tolerance);
    assert_eq!(strip.transition().support_seams.len(), 2);
    assert_eq!(strip.fields().len(), 1);
    assert!(strip.fields()[0].absolute_curvature_upper.unwrap() <= 10.);
    let walls = [[[4., 4.], [0., 4.]], [[0., 4.], [0., 0.]]].map(|section| Surface {
        control_points: [0., 4.]
            .map(|x| {
                let scale = 1. + x / 16.;
                section
                    .map(|[y, z]| vec![x, 4. + (y - 4.) * scale, z * scale])
                    .to_vec()
            })
            .to_vec(),
        ..faces[0].clone()
    });
    let shell = r::CappedRunoutShell::from_axial_walls(&strip, walls)?;
    let body = shell.axial_body_model(1e-7)?;
    let saved = value_codec::to_string(&body)?;
    let restored: brep_core::Model = value_codec::from_str(&saved)?;
    assert_eq!(restored, body);
    let (step, _, _) = cad_step::export_step_v5(&restored)?;
    std::fs::create_dir_all(&directory)?;
    std::fs::write(directory.join("transition.step"), step)?;
    std::fs::write(directory.join("model.json"), saved)?;
    Ok(())
}
