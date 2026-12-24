//! Triangle colours in files: `0x01RRGGBB`, or 0 for a triangle without one.
use crate::{Result, check};

/// Channels as parts of one, cut to the range that a file can hold.
pub fn pack(rgb: [f64; 3]) -> u32 {
    rgb.iter().fold(1, |packed, part| {
        (packed << 8) | (part.clamp(0., 1.) * 255.).round() as u32
    })
}

pub fn channels(color: u32) -> [u32; 3] {
    [(color >> 16) & 255, (color >> 8) & 255, color & 255]
}

/// One colour for a triangle whose corners may differ: two equal corners win, otherwise the mean.
pub fn blend([a, b, c]: [u32; 3]) -> u32 {
    if a == b || a == c {
        return a;
    }
    if b == c {
        return b;
    }
    if a == 0 || b == 0 || c == 0 {
        return 0;
    }
    let [a, b, c] = [a, b, c].map(channels);
    [0, 1, 2].iter().fold(1, |packed, &k| (packed << 8) | ((a[k] + b[k] + c[k] + 1) / 3))
}

/// Exports take no colours or one for every triangle.
pub fn admit(colors: &[u32], triangles: usize) -> Result<()> {
    check(
        colors.is_empty() || (colors.len() == triangles && colors.iter().all(|c| c >> 24 == 1)),
        "Triangle colours do not match the mesh.",
    )
}
