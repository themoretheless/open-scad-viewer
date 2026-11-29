/// Replace, extend or toggle the ordered set of selected topological edges.
pub fn update(ids: &mut Vec<usize>, index: Option<usize>, append: bool, toggle: bool) {
    if !append {
        ids.clear();
    }
    let Some(index) = index else { return };
    if let Some(at) = ids.iter().position(|&id| id == index) {
        if toggle {
            ids.remove(at);
        }
    } else {
        ids.push(index);
    }
}

/// Keyboard movement in an inclusive range of selectable indices.
#[cfg(any(feature = "native", solid_palette_kernel))]
#[cfg_attr(solid_palette_kernel, no_mangle)]
pub extern "C" fn choice_index(current: i32, first: i32, last: i32, key: u32) -> i32 {
    if last < first {
        return first;
    }
    match key {
        0 => current.saturating_sub(1).clamp(first, last),
        1 => current.saturating_add(1).clamp(first, last),
        2 => first,
        3 => last,
        _ => current,
    }
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    thread_local! { static IDS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) }; }
    #[no_mangle]
    pub extern "C" fn reserve_edge_selection(count: usize) -> *mut usize {
        IDS.with_borrow_mut(|ids| {
            ids.resize(count + 1, 0);
            ids.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn update_edge_selection(index: i32, append: bool, toggle: bool) -> usize {
        IDS.with_borrow_mut(|ids| {
            ids.pop();
            super::update(ids, usize::try_from(index).ok(), append, toggle);
            ids.len()
        })
    }
}
