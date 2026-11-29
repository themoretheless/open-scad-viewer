//! Orthographic camera used by the Solid sketch and body viewports.
#[derive(Clone, Copy)]
pub struct OrbitProjection {
    pub yaw_cos: f64,
    pub yaw_sin: f64,
    pub pitch_cos: f64,
    pub pitch_sin: f64,
}

impl OrbitProjection {
    pub fn new(yaw: f64, pitch: f64) -> Self {
        let (yaw_sin, yaw_cos) = yaw.sin_cos();
        let (pitch_sin, pitch_cos) = pitch.sin_cos();
        Self {
            yaw_cos,
            yaw_sin,
            pitch_cos,
            pitch_sin,
        }
    }

    pub fn point(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let horizontal = x * self.yaw_sin + y * self.yaw_cos;
        [
            x * self.yaw_cos - y * self.yaw_sin,
            horizontal * self.pitch_sin - z * self.pitch_cos,
            horizontal * self.pitch_cos + z * self.pitch_sin,
        ]
    }
}

pub fn face_shade([x, y, depth]: [f64; 3]) -> f64 {
    (48. + 20. * depth - 15. * y + 8. * x).clamp(24., 78.)
}

pub fn drag_angles(yaw: f64, pitch: f64, dx: f64, dy: f64) -> [f64; 2] {
    [yaw + dx * 0.007, (pitch + dy * 0.007).clamp(-1.5, 1.5)]
}
