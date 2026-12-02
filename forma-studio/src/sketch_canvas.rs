use crate::model::Model;
use forma::form_document::Image;

type Point = [f64; 2];

pub(crate) fn stroke(image: &mut Image, a: Point, b: Point, width: f64, color: &str) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length = dx.hypot(dy);
    if length == 0. {
        return;
    }
    let nx = -dy / length * width / 2.;
    let ny = dx / length * width / 2.;
    image.shapes.push((
        vec![
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ],
        color.into(),
    ));
}

pub(crate) fn stroke_f32(
    shapes: &mut Vec<(Vec<[f32; 2]>, [u8; 4])>,
    a: Point,
    b: Point,
    width: f64,
    color: [u8; 4],
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length = dx.hypot(dy);
    if length == 0. {
        return;
    }
    let nx = -dy / length * width * 0.5;
    let ny = dx / length * width * 0.5;
    shapes.push((
        vec![
            [(a[0] + nx) as f32, (a[1] + ny) as f32],
            [(b[0] + nx) as f32, (b[1] + ny) as f32],
            [(b[0] - nx) as f32, (b[1] - ny) as f32],
            [(a[0] - nx) as f32, (a[1] - ny) as f32],
        ],
        color,
    ));
}

pub fn scale(width: f64, height: f64) -> f64 {
    width.min(height) / 160.
}

pub fn layer(model: &Model, width: f64, height: f64) -> Image {
    use std::cell::RefCell;
    type GridKey = ([u64; 2], u64, [u64; 2]);
    thread_local! {
        static GRID_CACHE: RefCell<Option<(GridKey, Vec<(Vec<[f64; 2]>, String)>)>> = const { RefCell::new(None) };
    }
    let scale = scale(width, height) * model.sketch_zoom;
    let cx = width / 2. - model.sketch_center[0] * scale;
    let cy = height / 2. + model.sketch_center[1] * scale;
    let project = |[x, y]: Point| [cx + x * scale, cy - y * scale];
    let grid_key: GridKey = (
        [width.to_bits(), height.to_bits()],
        model.sketch_zoom.to_bits(),
        model.sketch_center.map(f64::to_bits),
    );
    let base_shapes = GRID_CACHE.with(|cache| {
        if let Some((k, shapes)) = cache.borrow().as_ref() {
            if *k == grid_key {
                return shapes.clone();
            }
        }
        let mut grid = Image {
            width,
            height,
            shapes: Vec::new(),
        };
        grid.shapes.push((
            vec![[0., 0.], [width, 0.], [width, height], [0., height]],
            "#1e1d1b".into(),
        ));
        let level = (160. / (model.sketch_zoom * 80.)).log10().floor();
        let step = 10. * 10_f64.powf(level) * scale;
        if step >= 1. && width > 0. && height > 0. {
            let mut x = cx.rem_euclid(step);
            while x <= width {
                if (x - cx).abs() > 0.5 {
                    stroke(&mut grid, [x, 0.], [x, height], 0.5, "#2b2926");
                }
                x += step;
            }
            let mut y = cy.rem_euclid(step);
            while y <= height {
                if (y - cy).abs() > 0.5 {
                    stroke(&mut grid, [0., y], [width, y], 0.5, "#2b2926");
                }
                y += step;
            }
        }
        if (0.0..=width).contains(&cx) {
            stroke(&mut grid, [cx, 0.], [cx, height], 1., "#59554e");
        }
        if (0.0..=height).contains(&cy) {
            stroke(&mut grid, [0., cy], [width, cy], 1., "#59554e");
        }
        *cache.borrow_mut() = Some((grid_key, grid.shapes.clone()));
        grid.shapes
    });
    let mut image = Image {
        width,
        height,
        shapes: base_shapes,
    };
    for (index, sketch) in model.sketches().iter().enumerate() {
        let points: Vec<Point> = sketch.points.iter().copied().map(project).collect();
        if sketch.closed && model.selected_sketch() == Some(index) {
            image.shapes.push((points.clone(), "#e29a5a14".into()));
        }
        for pair in points.windows(2) {
            stroke(&mut image, pair[0], pair[1], 2., "#e29a5a");
        }
        if sketch.closed {
            if let (Some(a), Some(b)) = (points.last(), points.first()) {
                stroke(&mut image, *a, *b, 2., "#e29a5a");
            }
        }
    }
    if model.dialog == "revolve" {
        let vertical = model.state["revolveAxis"] == "y";
        let offset = model.state["revolveOffset"].as_f64().unwrap_or(0.);
        let [x, y] = project([offset, offset]);
        let (position, span, limit) = if vertical {
            (x, height, width)
        } else {
            (y, width, height)
        };
        if (0. ..=limit).contains(&position) {
            let point = |t| {
                if vertical {
                    [position, t]
                } else {
                    [t, position]
                }
            };
            for start in (0..span.ceil() as usize).step_by(12) {
                stroke(
                    &mut image,
                    point(start as f64),
                    point((start as f64 + 8.).min(span)),
                    1.,
                    "#77eac5",
                );
            }
        }
    }
    if model.state["sketchTool"] == "slot" && model.draft.is_empty() {
        if let Ok(slot) = model.slot_draft.slot() {
            if let Ok(points) = planar_geometry::sketch_shapes::slot(slot.a, slot.b, slot.width) {
                for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
                    stroke(&mut image, project(*a), project(*b), 1.5, "#77eac5");
                }
            }
        }
    }
    for pair in model.draft.windows(2) {
        stroke(
            &mut image,
            project(pair[0]),
            project(pair[1]),
            2.,
            "#e29a5a",
        );
    }
    image
}

pub fn shapes_f32(model: &Model, width: f64, height: f64) -> Vec<(Vec<[f32; 2]>, [u8; 4])> {
    use std::cell::RefCell;
    type GridKey = ([u64; 2], u64, [u64; 2]);
    thread_local! {
        static GRID_CACHE: RefCell<Option<(GridKey, Vec<(Vec<[f32; 2]>, [u8; 4])>)>> = const { RefCell::new(None) };
    }
    let scale = scale(width, height) * model.sketch_zoom;
    let cx = width * 0.5 - model.sketch_center[0] * scale;
    let cy = height * 0.5 + model.sketch_center[1] * scale;
    let project = |[x, y]: Point| [cx + x * scale, cy - y * scale];
    let grid_key: GridKey = (
        [width.to_bits(), height.to_bits()],
        model.sketch_zoom.to_bits(),
        model.sketch_center.map(f64::to_bits),
    );
    let mut shapes = GRID_CACHE.with(|cache| {
        if let Some((k, cached)) = cache.borrow().as_ref() {
            if *k == grid_key {
                return cached.clone();
            }
        }
        let (w32, h32) = (width as f32, height as f32);
        let mut grid = Vec::with_capacity(64);
        grid.push((
            vec![[0., 0.], [w32, 0.], [w32, h32], [0., h32]],
            [0x1e, 0x1d, 0x1b, 255],
        ));
        let level = (160. / (model.sketch_zoom * 80.)).log10().floor();
        let step = 10. * 10_f64.powf(level) * scale;
        if step >= 1. && width > 0. && height > 0. {
            let mut x = cx.rem_euclid(step);
            while x <= width {
                if (x - cx).abs() > 0.5 {
                    stroke_f32(
                        &mut grid,
                        [x, 0.],
                        [x, height],
                        0.5,
                        [0x2b, 0x29, 0x26, 255],
                    );
                }
                x += step;
            }
            let mut y = cy.rem_euclid(step);
            while y <= height {
                if (y - cy).abs() > 0.5 {
                    stroke_f32(&mut grid, [0., y], [width, y], 0.5, [0x2b, 0x29, 0x26, 255]);
                }
                y += step;
            }
        }
        if (0.0..=width).contains(&cx) {
            stroke_f32(
                &mut grid,
                [cx, 0.],
                [cx, height],
                1.,
                [0x59, 0x55, 0x4e, 255],
            );
        }
        if (0.0..=height).contains(&cy) {
            stroke_f32(
                &mut grid,
                [0., cy],
                [width, cy],
                1.,
                [0x59, 0x55, 0x4e, 255],
            );
        }
        *cache.borrow_mut() = Some((grid_key, grid.clone()));
        grid
    });
    for (index, sketch) in model.sketches().iter().enumerate() {
        let points: Vec<Point> = sketch.points.iter().copied().map(project).collect();
        if sketch.closed && model.selected_sketch() == Some(index) {
            shapes.push((
                points.iter().map(|&[x, y]| [x as f32, y as f32]).collect(),
                [0xe2, 0x9a, 0x5a, 0x14],
            ));
        }
        for pair in points.windows(2) {
            stroke_f32(&mut shapes, pair[0], pair[1], 2., [0xe2, 0x9a, 0x5a, 255]);
        }
        if sketch.closed {
            if let (Some(a), Some(b)) = (points.last(), points.first()) {
                stroke_f32(&mut shapes, *a, *b, 2., [0xe2, 0x9a, 0x5a, 255]);
            }
        }
    }
    if model.dialog == "revolve" {
        let vertical = model.state["revolveAxis"] == "y";
        let offset = model.state["revolveOffset"].as_f64().unwrap_or(0.);
        let [x, y] = project([offset, offset]);
        let (position, span, limit) = if vertical {
            (x, height, width)
        } else {
            (y, width, height)
        };
        if (0. ..=limit).contains(&position) {
            let point = |t| {
                if vertical {
                    [position, t]
                } else {
                    [t, position]
                }
            };
            for start in (0..span.ceil() as usize).step_by(12) {
                stroke_f32(
                    &mut shapes,
                    point(start as f64),
                    point((start as f64 + 8.).min(span)),
                    1.,
                    [0x77, 0xea, 0xc5, 255],
                );
            }
        }
    }
    if model.state["sketchTool"] == "slot" && model.draft.is_empty() {
        if let Ok(slot) = model.slot_draft.slot() {
            if let Ok(points) = planar_geometry::sketch_shapes::slot(slot.a, slot.b, slot.width) {
                for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
                    stroke_f32(
                        &mut shapes,
                        project(*a),
                        project(*b),
                        1.5,
                        [0x77, 0xea, 0xc5, 255],
                    );
                }
            }
        }
    }
    for pair in model.draft.windows(2) {
        stroke_f32(
            &mut shapes,
            project(pair[0]),
            project(pair[1]),
            2.,
            [0xe2, 0x9a, 0x5a, 255],
        );
    }
    shapes
}
