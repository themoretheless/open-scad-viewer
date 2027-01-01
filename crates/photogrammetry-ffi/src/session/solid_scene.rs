//! Photos of a painted half ball on a painted table, through a known lens.
use photogrammetry_core::{Image, calibration::Calibration, camera::Camera};

pub type V3 = [f64; 3];
pub const SIDE: usize = 256;
pub const LENS: Calibration = Calibration {
    width: SIDE,
    height: SIDE,
    fx: 270.,
    fy: 270.,
    cx: SIDE as f64 / 2.,
    cy: SIDE as f64 / 2.,
    k1: -0.14,
    k2: 0.,
    k3: 0.,
    p1: 0.,
    p2: 0.,
};
/// The table is at height zero, and the radius is one.
const CENTER: V3 = [0.; 3];
/// Volume above the table.
pub const VOLUME: f64 = std::f64::consts::TAU / 3.;

fn join(a: V3, b: V3, by: f64) -> V3 {
    std::array::from_fn(|k| a[k] + b[k] * by)
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V3) -> V3 {
    a.map(|v| v / dot(a, a).sqrt())
}
/// Nearest place of the scene.
pub fn on_scene(p: V3) -> V3 {
    let ball = join(CENTER, unit(join(p, CENTER, -1.)), 1.);
    let off = join(ball, p, -1.);
    if p[2].abs() < dot(off, off).sqrt() {
        [p[0], p[1], 0.]
    } else {
        ball
    }
}

/// Smooth noise from 0 to 1 that depends on the place in space only.
fn noise(p: V3, seed: u64) -> f64 {
    let cell = p.map(f64::floor);
    let f: V3 = std::array::from_fn(|k| {
        let t = p[k] - cell[k];
        t * t * (3. - 2. * t)
    });
    (0..8)
        .map(|corner| {
            let bit = |k: usize| (corner >> k) & 1;
            let mut h = seed;
            for (k, c) in cell.iter().enumerate() {
                h = (h ^ (*c as i64 + bit(k)) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                h ^= h >> 29;
            }
            let weight = (0..3).map(|k| if bit(k) == 1 { f[k] } else { 1. - f[k] });
            weight.product::<f64>() * ((h >> 20) & 0xffff) as f64 / 65535.
        })
        .sum()
}
pub fn paint(p: V3) -> V3 {
    std::array::from_fn(|channel| {
        let seed = 11 + channel as u64;
        let coarse = noise(p.map(|v| v * 5. + 40.), seed);
        let fine = noise(p.map(|v| v * 14. + 90.), 77);
        30. + 90. * coarse + 110. * fine
    })
}

fn look(from: V3, to: V3) -> Camera {
    let z = unit(join(to, from, -1.));
    let x = unit(cross(z, [0., 0., 1.]));
    let mut camera = Camera::identity(LENS.fx, LENS.cx, LENS.cy);
    camera.rotation = [x, cross(z, x), z];
    camera.translation = camera.rotation.map(|row| -dot(row, from));
    camera
}

fn photo(camera: &Camera) -> Image {
    let center = camera.center();
    let mut rgb = Vec::with_capacity(SIDE * SIDE * 3);
    for i in 0..SIDE * SIDE {
        let pixel = [(i % SIDE) as f64, (i / SIDE) as f64];
        let [u, v] = LENS.unproject_pixel(pixel).expect("a mild lens");
        let r = camera.rotation;
        let ray = unit(std::array::from_fn(|k| r[0][k] * u + r[1][k] * v + r[2][k]));
        let to = join(center, CENTER, -1.);
        let b = dot(to, ray);
        let d = b * b - dot(to, to) + 1.;
        let hit = if d > 0. {
            join(center, ray, -b - d.sqrt())
        } else {
            join(center, ray, -center[2] / ray[2])
        };
        rgb.extend(paint(hit).map(|v| v.round() as u8));
    }
    Image {
        width: SIDE,
        height: SIDE,
        rgb,
        focal: LENS.fx,
    }
}

/// Two rings of cameras that look down at the ball.
pub fn photos() -> (Vec<Camera>, Vec<Image>) {
    let mut cameras = Vec::new();
    for (count, lift, distance) in [(12, 32f64, 3.9f64), (8, 62., 3.7)] {
        for i in 0..count {
            let turn = std::f64::consts::TAU * (i as f64 + lift / 90.) / count as f64;
            let (up, out) = lift.to_radians().sin_cos();
            let from = [
                distance * out * turn.cos(),
                distance * out * turn.sin(),
                distance * up,
            ];
            cameras.push(look(from, [0., 0., 0.2]));
        }
    }
    let images = cameras.iter().map(photo).collect();
    (cameras, images)
}
