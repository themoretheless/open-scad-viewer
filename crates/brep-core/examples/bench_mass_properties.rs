use brep_core::{GearSpec, analysis::mass_properties, cuboid, gear};
use rbench::{DropPolicy, Suite};
use std::hint::black_box;

fn main() -> rbench::Result<()> {
    let mut suite = Suite::new("brep-core/mass-properties");
    let gear_model = gear(&GearSpec {
        teeth: 32,
        herringbone: true,
        helix_angle_deg: 20.,
        bore: 3.,
        ..GearSpec::default()
    })
    .expect("valid gear fixture");
    let box_model = cuboid([0.; 3], [10.; 3]).expect("valid box fixture");
    for (name, model, expected) in [
        ("gear-32-teeth", gear_model, None),
        ("box-10mm", box_model, Some(1000.)),
    ] {
        for _ in 0..3 {
            black_box(mass_properties(&model, 1e-7, 2_000_000).unwrap());
        }
        let input = model.clone();
        suite
            .bench_with_input(
                Box::leak(name.into()),
                move || input.clone(),
                move |model| {
                    let measured = mass_properties(model, 1e-7, 2_000_000).unwrap();
                    if let Some(expected) = expected {
                        assert!((measured.signed_volume_mm3 - expected).abs() < 1e-6);
                    }
                    measured.evaluations
                },
                DropPolicy::InsideTiming,
            )
            .parameter("faces", model.faces.len() as f64);
    }
    suite.main()
}
