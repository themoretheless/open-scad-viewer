use super::*;

#[test]
fn the_grid_misses_no_segment_whose_box_is_near() {
    let mut seed = 7u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 40) as f64 / (1u64 << 24) as f64
    };
    let mut lines: Vec<[Flat; 2]> = (0..400)
        .map(|i| {
            let a = [next() * 50., next() * 3.];
            let reach = if i % 20 == 0 { 50. } else { 1. };
            [a, [a[0] + (next() - 0.5) * reach, a[1] + (next() - 0.5) * reach]]
        })
        .collect();
    lines.push([[10., 1.], [10., 1.]]);
    let grid = Grid::new(lines.iter());
    for a in &lines {
        let near = grid.near(a);
        for (i, b) in lines.iter().enumerate() {
            let apart = (0..2).any(|k| b[0][k].max(b[1][k]) < a[0][k].min(a[1][k]) - SAGITTA || b[0][k].min(b[1][k]) > a[0][k].max(a[1][k]) + SAGITTA);
            assert!(apart || near.contains(&i));
        }
    }
}
