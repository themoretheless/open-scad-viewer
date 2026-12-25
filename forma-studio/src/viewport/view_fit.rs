// Fit uses projected model coordinates, independently of viewport resolution.
#[derive(Default)]
pub struct Bounds(Option<([f64; 2], [f64; 2])>);

impl Bounds {
    pub fn include(&mut self, point: [f64; 2]) {
        let (min, max) = self.0.get_or_insert((point, point));
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    pub fn view(&self) -> ([f64; 2], f64) {
        let Some((min, max)) = self.0 else {
            return ([0., 0.], 160.);
        };
        (
            [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5],
            ((max[0] - min[0]).max(max[1] - min[1]) * 1.6).max(0.1),
        )
    }
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use super::Bounds;
    use std::cell::RefCell;
    const CHUNK: usize = 256;
    thread_local! {
        static POINTS:RefCell<[f64;2*CHUNK]>=const {RefCell::new([0.;2*CHUNK])};
        static BOUNDS:RefCell<Bounds>=const {RefCell::new(Bounds(None))};
    }
    #[no_mangle]
    pub extern "C" fn fit_points_buffer() -> *mut f64 {
        POINTS.with_borrow_mut(|v| v.as_mut_ptr())
    }
    #[no_mangle]
    pub extern "C" fn fit_projected_chunk(count: usize, first: bool) {
        POINTS.with_borrow_mut(|v| {
            BOUNDS.with_borrow_mut(|bounds| {
                if first {
                    *bounds = Bounds::default();
                }
                for p in v[..count.min(CHUNK) * 2].as_chunks::<2>().0 {
                    bounds.include(*p);
                }
                let ([x, y], size) = bounds.view();
                v[..3].copy_from_slice(&[x, y, size]);
            })
        })
    }
}

#[cfg(not(solid_palette_kernel))]
pub fn scene(
    model: &crate::model::Model,
    angles: [f64; 2],
    selected_only: bool,
) -> ([f64; 2], f64) {
    let projection = polygon_core::orbit_projection::OrbitProjection::new(angles[0], angles[1]);
    let mut bounds = Bounds::default();
    let mut add = |p| {
        let [x, y, _] = projection.point(p);
        bounds.include([x, y]);
    };
    for (mesh, selected, _) in crate::viewport::visible_meshes(model) {
        if selected_only && !selected {
            continue;
        }
        for &p in mesh.positions.as_chunks::<3>().0 {
            add(p);
        }
    }
    if model.state["editorOpen"] != true && model.state["isolated"] != true {
        for (i, sketch) in model.sketches().iter().enumerate() {
            if selected_only && model.selected_sketch() != Some(i) {
                continue;
            }
            for &[x, y] in &sketch.points {
                add([x, y, sketch.elevation]);
            }
        }
        for (i, (_, obj)) in model.groups.nurbs.iter().enumerate() {
            if selected_only && model.selected_nurbs != Some(i) {
                continue;
            }
            let curve = obj.definition["curve"]["controlPoints"]
                .as_array()
                .into_iter()
                .flatten();
            let surface = obj.definition["surface"]["controlPoints"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|row| row.as_array())
                .flatten();
            for point in curve.chain(surface) {
                if let (Some(x), Some(y), Some(z)) =
                    (point[0].as_f64(), point[1].as_f64(), point[2].as_f64())
                {
                    add([x, y, z]);
                }
            }
        }
        if let Some((_, obj)) = model
            .curve_match
            .preview(&model.groups)
            .filter(|_| model.dialog == "curveMatch")
        {
            if let crate::nurbs::Display::Curve(points) = &obj.display {
                for &p in points {
                    add(p);
                }
            }
        }
    }
    bounds.view()
}
