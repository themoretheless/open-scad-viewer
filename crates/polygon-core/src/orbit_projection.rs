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
        let horizontal = x * self.yaw_sin - y * self.yaw_cos;
        [
            x * self.yaw_cos + y * self.yaw_sin,
            horizontal * self.pitch_sin - z * self.pitch_cos,
            horizontal * self.pitch_cos + z * self.pitch_sin,
        ]
    }
}

pub fn face_shade([x, y, depth]: [f64; 3]) -> f64 {
    (48. + 20. * depth - 15. * y + 8. * x).clamp(24., 78.)
}

pub fn drag_angles(yaw: f64, pitch: f64, dx: f64, dy: f64) -> [f64; 2] {
    [yaw - dx * 0.007, (pitch + dy * 0.007).clamp(-1.5, 1.5)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_right_handed_z_up_screen_chirality_and_turntable_drag() {
        for yaw in [-2.4, -0.7, 0.0, std::f64::consts::FRAC_PI_4, 1.8] {
            for pitch in [-1.3, -0.4, 0.0, 0.6, 1.2] {
                let proj = OrbitProjection::new(yaw, pitch);
                let ex = proj.point([1.0, 0.0, 0.0]);
                let ey = proj.point([0.0, 1.0, 0.0]);
                let ez = proj.point([0.0, 0.0, 1.0]);
                // Screen right = +p[0], screen up = -p[1], towards viewer = +p[2].
                let r = [ex[0], ey[0], ez[0]];
                let u = [-ex[1], -ey[1], -ez[1]];
                let o = [ex[2], ey[2], ez[2]];
                let cross = [
                    r[1] * u[2] - r[2] * u[1],
                    r[2] * u[0] - r[0] * u[2],
                    r[0] * u[1] - r[1] * u[0],
                ];
                let det = cross[0] * o[0] + cross[1] * o[1] + cross[2] * o[2];
                assert!((det - 1.0).abs() < 1e-12, "expected right-handed det=+1, got {det}");
            }
        }
        // Bottom-back view (hooks at Y < 0 on top, floor Z = 0 facing viewer): +X must point right.
        let bottom_back = OrbitProjection::new(0.0, -1.31);
        assert!(bottom_back.point([1.0, 0.0, 0.0])[0] > 0.99);
        assert!(bottom_back.point([0.0, -9.6, 60.0])[1] < 0.0);
        assert!(bottom_back.point([0.0, 20.0, 0.0])[1] > 0.0);

        // Dragging right (dx > 0) moves a front point (0, -10, 0) to the right on screen.
        let [next_yaw, _] = drag_angles(0.0, 0.3, 40.0, 0.0);
        assert!(OrbitProjection::new(next_yaw, 0.3).point([0.0, -10.0, 0.0])[0] > 0.0);
    }
}
