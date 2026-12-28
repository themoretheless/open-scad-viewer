use super::*;
use crate::solid_mesh::shapes::*;

/// A shelf 60 long and 30 high, 6 wide, held at one end and pressed at the other.
fn shelf(share: f64, cells: usize, forces_n: Vec<V>) -> Result<Layout> {
    let surface = extrude(&rectangle(30., 6.), 0, 60.);
    let marks: Vec<u32> = surface
        .groups
        .iter()
        .map(|g| match *g {
            GROUP_BOTTOM => FIXED,
            GROUP_TOP => (2 << forces_n.len()) - 2,
            _ => 0,
        })
        .collect();
    let material = Material::Isotropic {
        young_mpa: 2000.,
        poisson: 0.3,
    };
    layout(&Task {
        surface: &surface,
        marks: &marks,
        forces_n,
        material,
        share,
        cells,
    })
}

#[test]
fn a_shelf_keeps_its_flanges() {
    let r = shelf(0.5, 3000, vec![[10., 0., 0.]]).unwrap();
    // Half the width everywhere would bend twice as far.
    assert!(r.softer < 1.92, "{}", r.softer);
    assert!((r.share - 0.5).abs() < 0.03, "{}", r.share);
    let middle = |p: V| r.excess(p) > 0.;
    let low = r.origin;
    // Near the wall the outer fibres stay and the neutral line goes.
    let at = |x: f64, z: f64| [low[0] + x, low[1] + 3., low[2] + z];
    assert!(
        middle(at(1.5, 15.)) && middle(at(28.5, 15.)),
        "a flange is gone"
    );
    assert!(!middle(at(15., 12.)), "the web is still full");
}

#[test]
fn what_goes_is_a_closed_surface() {
    let r = shelf(0.4, 1500, vec![[10., 0., 0.], [0., 5., 0.]]).unwrap();
    let gone = r.removed();
    let groups = vec![0; gone.triangles.len()];
    Surface {
        groups,
        ..gone.clone()
    }
    .validate()
    .unwrap();
    assert!(gone.volume() > 0.);
}

#[test]
fn impossible_layouts_are_refused() {
    let code = |r: Result<Layout>| r.unwrap_err().code;
    assert_eq!(
        code(shelf(0.06, 3000, vec![[10., 0., 0.]])),
        "SOLID_LAYOUT_TOO_LITTLE"
    );
    assert_eq!(
        code(shelf(0.5, 3000, vec![[0.; 3]])),
        "SOLID_LAYOUT_INVALID_INPUT"
    );
    assert_eq!(
        code(shelf(1.5, 3000, vec![[1.; 3]])),
        "SOLID_LAYOUT_INVALID_INPUT"
    );
}
