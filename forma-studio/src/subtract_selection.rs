//! Membership of the two ordered operand groups in the guided subtraction command.
pub fn pick(groups: &mut [Vec<usize>; 2], active: usize, id: usize, extend: bool) {
    crate::edge_selection::update(&mut groups[active], Some(id), extend, extend);
    if groups[active].contains(&id) {
        groups[1 - active].retain(|&other| other != id);
    }
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    thread_local! { static BUFFER: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) }; }

    // The first word stores the boundary between A and B. Reserve room for a new pick.
    #[no_mangle]
    pub extern "C" fn reserve_subtract_groups(count: usize) -> *mut usize {
        BUFFER.with_borrow_mut(|words| {
            words.resize(count + 2, 0);
            words.as_mut_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn pick_subtract_operand(active_b: bool, id: usize, extend: bool) -> usize {
        BUFFER.with_borrow_mut(|words| {
            let split = words[0] + 1;
            let mut groups = [
                words[1..split].to_vec(),
                words[split..words.len() - 1].to_vec(),
            ];
            super::pick(&mut groups, usize::from(active_b), id, extend);
            words[0] = groups[0].len();
            let count = groups[0].len() + groups[1].len();
            for (out, index) in words[1..].iter_mut().zip(groups.into_iter().flatten()) {
                *out = index;
            }
            count
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_replaces_and_toggles_without_reordering_other_operands() {
        let mut groups = [vec![4, 1], vec![3]];
        pick(&mut groups, 1, 4, true);
        assert_eq!(groups, [vec![1], vec![3, 4]]);
        pick(&mut groups, 1, 3, true);
        assert_eq!(groups, [vec![1], vec![4]]);
        pick(&mut groups, 0, 4, false);
        assert_eq!(groups, [vec![4], vec![]]);
    }
}
