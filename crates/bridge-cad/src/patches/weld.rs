use super::*;
use std::collections::BTreeMap;
/// Join display vertices in deterministic source order. The triangulation
/// and the pre-weld UV indices are independent of this position lookup.
pub fn weld(mesh: Mesh, tolerance: f64) -> Result<Mesh> {
    mesh.validate()?;
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(input("Expected a positive finite weld tolerance"));
    }
    let mut positions = Vec::<f64>::with_capacity(mesh.positions.len());
    let mut cells = BTreeMap::<[i64; 3], Vec<usize>>::new();
    let mut remap = Vec::with_capacity(mesh.positions.len() / 3);
    for p in mesh.positions.as_chunks::<3>().0 {
        let cell = [
            (p[0] / tolerance).floor() as i64,
            (p[1] / tolerance).floor() as i64,
            (p[2] / tolerance).floor() as i64,
        ];
        let mut found = None;
        'search: for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if let Some(ids) = cells.get(&[
                        cell[0].saturating_add(x),
                        cell[1].saturating_add(y),
                        cell[2].saturating_add(z),
                    ]) {
                        for &id in ids {
                            if (0..3)
                                .map(|a| (positions[3 * id + a] - p[a]).powi(2))
                                .sum::<f64>()
                                .sqrt()
                                <= tolerance
                            {
                                found = Some(id);
                                break 'search;
                            }
                        }
                    }
                }
            }
        }
        let id = found.unwrap_or_else(|| {
            let id = positions.len() / 3;
            positions.extend(p);
            cells.entry(cell).or_default().push(id);
            id
        });
        remap.push(id);
    }
    let out = Mesh {
        positions,
        indices: mesh.indices.iter().map(|i| remap[*i]).collect(),
        uv: None,
    };
    out.validate()?;
    Ok(out)
}
