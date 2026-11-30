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

pub fn scale(width: f64, height: f64) -> f64 {
    width.min(height) / 160.
}

pub fn layer(model: &Model, width: f64, height: f64) -> Image {
    use std::cell::RefCell;
    thread_local! {
        static GRID_CACHE: RefCell<Option<([u64; 2], Vec<(Vec<[f64; 2]>, String)>)>> = const { RefCell::new(None) };
    }
    let cx = width / 2.;
    let cy = height / 2.;
    let scale = scale(width, height);
    let project = |[x, y]: Point| [cx + x * scale, cy - y * scale];
    let grid_key = [width.to_bits(), height.to_bits()];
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
        let step = 10. * scale;
        if step >= 1. {
            for i in 1..=(cx / step).floor() as usize {
                for x in [cx - i as f64 * step, cx + i as f64 * step] {
                    stroke(&mut grid, [x, 0.], [x, height], 0.5, "#2b2926");
                }
            }
            for i in 1..=(cy / step).floor() as usize {
                for y in [cy - i as f64 * step, cy + i as f64 * step] {
                    stroke(&mut grid, [0., y], [width, y], 0.5, "#2b2926");
                }
            }
        }
        stroke(&mut grid, [cx, 0.], [cx, height], 1., "#59554e");
        stroke(&mut grid, [0., cy], [width, cy], 1., "#59554e");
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
