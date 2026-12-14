//! Exact oriented UV-chain cancellation, without closest-point welding.
use super::*;
pub(super) fn owner(m: &Model, face: usize) -> Result<(usize, bool)> {
    let uses = m
        .shells
        .iter()
        .enumerate()
        .flat_map(|(s, shell)| {
            shell
                .faces
                .iter()
                .filter(move |u| u.face == face)
                .map(move |u| (s, u.reversed))
        })
        .collect::<Vec<_>>();
    if uses.len() != 1 || !m.shells[uses[0].0].closed {
        return Err(fail(
            "same-carrier face needs one closed oriented shell owner",
        ));
    }
    Ok(uses[0])
}
pub(super) fn boundary(
    m: &Model,
    selected: &[usize],
) -> Result<(Vec<Vec<crate::Coedge>>, Vec<usize>)> {
    let surface = &m.faces[selected[0]].surface;
    let owned = owner(m, selected[0])?;
    for &i in selected {
        if &m.faces[i].surface != surface || owner(m, i)? != owned {
            return Err(fail(
                "seam cancellation requires the identical carrier and oriented owner",
            ));
        }
    }
    crate::retained_uv_boolean::cancel_seams(m, selected)
}
