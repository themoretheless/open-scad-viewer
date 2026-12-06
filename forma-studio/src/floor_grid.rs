// Grid spacing in model units with a continuous fade between decades.
pub fn spacing(view_size: f64, step: f64) -> [f64; 2] {
    let level = (view_size / (8. * step)).log10().max(0.);
    [step * 10_f64.powf(level.floor()), 1. - level.fract()]
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn floor_grid_spacing(size: f64, step: f64) -> *const f64 {
    thread_local! {static RESULT: std::cell::Cell<[f64;2]> = const { std::cell::Cell::new([0.;2]) };}
    RESULT.with(|r| {
        r.set(spacing(size, step));
        r.as_ptr().cast()
    })
}

#[cfg(not(solid_palette_kernel))]
pub fn layer(
    width: f64,
    height: f64,
    camera: [f64; 3],
    center: [f64; 2],
    enabled: bool,
) -> forma::form_document::Image {
    use forma::form_document::Image;
    use std::cell::RefCell;
    type Key = ([u64; 2], [u64; 3], [u64; 2], bool);
    thread_local! {
        static CACHE: RefCell<Option<(Key, Image)>> = const { RefCell::new(None) };
    }
    let key: Key = (
        [width.to_bits(), height.to_bits()],
        camera.map(f64::to_bits),
        center.map(f64::to_bits),
        enabled,
    );
    if let Some(hit) = CACHE.with(|c| {
        let borrow = c.borrow();
        borrow
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, img)| img.clone())
    }) {
        return hit;
    }
    let mut image = Image {
        width,
        height,
        shapes: vec![(
            vec![[0., 0.], [width, 0.], [width, height], [0., height]],
            "#1e1d1b".into(),
        )],
    };
    let [yaw, pitch, zoom] = camera;
    if !enabled || pitch.sin().abs() <= 0.05 {
        return image;
    }
    let scale = width.min(height) * zoom / 160.;
    let [fine, opacity] = spacing(width.min(height) / scale, 10.);
    let (sy, cy) = yaw.sin_cos();
    let sp = pitch.sin();
    let t_fade = ((sp.abs() - 0.05) / (0.35 - 0.05)).clamp(0., 1.);
    let angle_fade = t_fade * t_fade * (3. - 2. * t_fade);
    if angle_fade > 0.002 {
        for (spacing, alpha) in [(fine, opacity), (fine * 10., 1.)] {
            let a_u8 = (255. * 0.45 * alpha * angle_fade).round() as u8;
            if a_u8 == 0 {
                continue;
            }
            let color = format!("#46423d{a_u8:02x}");
            for [dx, dy] in [[cy, sy * sp], [sy, -cy * sp]] {
                let length = dx.hypot(dy);
                let (nx, ny) = (-dy / length, dx / length);
                let distance = spacing * scale * sp.abs() / length;
                // Below pixel resolution the coarser decade provides the visible grid.
                if distance < 1. {
                    continue;
                }
                let extent = (nx.abs() * width + ny.abs() * height) * 0.5;
                let phase = (-(center[0] * nx + center[1] * ny) * scale).rem_euclid(distance);
                let limit = (extent / distance).ceil() as i32;
                for i in -limit..=limit {
                    let offset = distance * f64::from(i) + phase;
                    if offset.abs() > extent {
                        continue;
                    }
                    let (x, y) = (width * 0.5 + nx * offset, height * 0.5 + ny * offset);
                    let (tx, ty) = (dx / length, dy / length);
                    let mut lo = f64::NEG_INFINITY;
                    let mut hi = f64::INFINITY;
                    for (p, v, edge) in [(x, tx, width), (y, ty, height)] {
                        if v.abs() > 1e-12 {
                            let (a, b) = (-p / v, (edge - p) / v);
                            lo = lo.max(a.min(b));
                            hi = hi.min(a.max(b));
                        }
                    }
                    if lo < hi {
                        crate::sketch_canvas::stroke(
                            &mut image,
                            [x + tx * lo, y + ty * lo],
                            [x + tx * hi, y + ty * hi],
                            0.5,
                            &color,
                        );
                    }
                }
            }
        }
    }
    let cp = pitch.cos();
    let ox = width * 0.5 - center[0] * scale;
    let oy = height * 0.5 - center[1] * scale;
    let reach = fine * 100.;
    for ([dx, dy], axis_color) in [
        ([cy, sy * sp], "#f22e29c8"),
        ([sy, -cy * sp], "#33d940c8"),
        ([0., -cp], "#428cf5b8"),
    ] {
        if dx.hypot(dy) > 1e-6 {
            crate::sketch_canvas::stroke(
                &mut image,
                [ox - dx * reach * scale, oy - dy * reach * scale],
                [ox + dx * reach * scale, oy + dy * reach * scale],
                1.2,
                axis_color,
            );
        }
    }
    CACHE.with(|c| *c.borrow_mut() = Some((key, image.clone())));
    image
}

#[cfg(not(solid_palette_kernel))]
pub fn shapes_f32(
    width: f64,
    height: f64,
    camera: [f64; 3],
    center: [f64; 2],
    enabled: bool,
) -> Vec<(Vec<[f32; 2]>, [u8; 4])> {
    let (w32, h32) = (width as f32, height as f32);
    let mut shapes = Vec::with_capacity(64);
    shapes.push((
        vec![[0., 0.], [w32, 0.], [w32, h32], [0., h32]],
        [0x1e, 0x1d, 0x1b, 255],
    ));
    let [yaw, pitch, zoom] = camera;
    if !enabled || pitch.sin().abs() <= 0.05 {
        return shapes;
    }
    let scale = width.min(height) * zoom / 160.;
    let [fine, opacity] = spacing(width.min(height) / scale, 10.);
    let (sy, cy) = yaw.sin_cos();
    let sp = pitch.sin();
    let t_fade = ((sp.abs() - 0.05) / (0.35 - 0.05)).clamp(0., 1.);
    let angle_fade = t_fade * t_fade * (3. - 2. * t_fade);
    for (step_world, alpha) in [(fine, opacity), (fine * 10., 1.)] {
        let a_u8 = (255. * 0.45 * alpha * angle_fade).round() as u8;
        if a_u8 == 0 {
            continue;
        }
        let color = [0x46, 0x42, 0x3d, a_u8];
        for [dx, dy] in [[cy, sy * sp], [sy, -cy * sp]] {
            let length = dx.hypot(dy);
            let (nx, ny) = (-dy / length, dx / length);
            let distance = step_world * scale * sp.abs() / length;
            if distance < 1. {
                continue;
            }
            let extent = (nx.abs() * width + ny.abs() * height) * 0.5;
            let phase = (-(center[0] * nx + center[1] * ny) * scale).rem_euclid(distance);
            let limit = (extent / distance).ceil() as i32;
            for i in -limit..=limit {
                let offset = distance * f64::from(i) + phase;
                if offset.abs() > extent {
                    continue;
                }
                let (x, y) = (width * 0.5 + nx * offset, height * 0.5 + ny * offset);
                let (tx, ty) = (dx / length, dy / length);
                let mut lo = f64::NEG_INFINITY;
                let mut hi = f64::INFINITY;
                for (p, v, edge) in [(x, tx, width), (y, ty, height)] {
                    if v.abs() > 1e-12 {
                        let (a, b) = (-p / v, (edge - p) / v);
                        lo = lo.max(a.min(b));
                        hi = hi.min(a.max(b));
                    }
                }
                if lo < hi {
                    crate::sketch_canvas::stroke_f32(
                        &mut shapes,
                        [x + tx * lo, y + ty * lo],
                        [x + tx * hi, y + ty * hi],
                        0.5,
                        color,
                    );
                }
            }
        }
    }
    shapes
}

#[cfg(all(test, not(solid_palette_kernel)))]
mod tests {
    use super::{layer, shapes_f32};

    #[test]
    fn top_down_angle_draws_only_the_background_in_both_paths() {
        for pitch in [0., 0.03, 0.05] {
            let camera = [0.3, pitch, 1.];
            assert_eq!(layer(200., 200., camera, [0., 0.], true).shapes.len(), 1, "pitch {pitch}");
            assert_eq!(shapes_f32(200., 200., camera, [0., 0.], true).len(), 1, "pitch {pitch}");
        }
    }

    #[test]
    fn raised_angle_draws_the_grid_in_both_paths() {
        let camera = [0.3, 0.6, 1.];
        assert!(layer(200., 200., camera, [0., 0.], true).shapes.len() > 1);
        assert!(shapes_f32(200., 200., camera, [0., 0.], true).len() > 1);
    }
}
