//! Emit the two operands used by the multi-face native and WASM Boolean qualification.
#[path = "../tests/support/mixed_boolean.rs"]
mod fixture;

fn main() {
    let source = fixture::bent_degree_one_box();
    let target = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    println!("{}", value_codec::json!({"source":source,"target":target}));
}
