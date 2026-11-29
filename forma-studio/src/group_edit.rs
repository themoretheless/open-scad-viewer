//! Group names use the web document's UTF-16 length limit. Group zero means ungrouped.
pub fn create_valid(length: usize, exists: bool) -> Result<(), &'static str> {
    if length == 0 || length > 100 {
        return Err("Invalid object group.");
    }
    if exists {
        return Err("Group already exists.");
    }
    Ok(())
}

pub fn move_members(groups: &mut [u32], selected: &[u32], group: u32) {
    for (current, selected) in groups.iter_mut().zip(selected) {
        if *selected != 0 {
            *current = group;
        }
    }
}

// Parent links and group IDs share a one-based index. Zero is the scene root.
pub fn valid_hierarchy(parents: &[u32]) -> bool {
    let mut done = vec![false; parents.len()];
    let mut visited = vec![0; parents.len()];
    for start in 1..=parents.len() {
        let mut at = start;
        while at != 0 {
            let i = at - 1;
            if i >= parents.len() || visited[i] == start {
                return false;
            }
            if done[i] {
                break;
            }
            visited[i] = start;
            at = parents[i] as usize;
        }
        let mut at = start;
        while at != 0 && !done[at - 1] {
            done[at - 1] = true;
            at = parents[at - 1] as usize;
        }
    }
    true
}

pub fn change_parent(parents: &mut [u32], group: u32, parent: u32) -> bool {
    let Some(i) = group
        .checked_sub(1)
        .map(|n| n as usize)
        .filter(|&n| n < parents.len())
    else {
        return false;
    };
    let old = std::mem::replace(&mut parents[i], parent);
    if valid_hierarchy(parents) {
        true
    } else {
        parents[i] = old;
        false
    }
}

/// Root-first tree walk preserving the input order of siblings.
pub fn tree(parents: &[u32], root: u32) -> Vec<[u32; 2]> {
    let mut children = vec![Vec::new(); parents.len() + 1];
    for (i, &parent) in parents.iter().enumerate() {
        if let Some(list) = children.get_mut(parent as usize) {
            list.push(i as u32 + 1);
        }
    }
    let mut stack = vec![(root, 0)];
    let mut rows = Vec::new();
    let mut seen = vec![false; children.len()];
    while let Some((id, depth)) = stack.pop() {
        let Some(list) = children.get(id as usize) else {
            continue;
        };
        if std::mem::replace(&mut seen[id as usize], true) {
            continue;
        }
        if id != root {
            rows.push([id, depth - 1]);
        }
        stack.extend(list.iter().rev().map(|&child| (child, depth + 1)));
    }
    rows
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    thread_local! {static INPUT:RefCell<Vec<u32>>=const {RefCell::new(Vec::new())};}
    #[no_mangle]
    pub extern "C" fn group_hierarchy_valid(count: usize) -> bool {
        INPUT.with_borrow(|v| super::valid_hierarchy(&v[..count]))
    }
    #[no_mangle]
    pub extern "C" fn group_change_parent(count: usize, group: u32, parent: u32) -> bool {
        INPUT.with_borrow_mut(|v| super::change_parent(&mut v[..count], group, parent))
    }
    #[no_mangle]
    pub extern "C" fn group_tree(count: usize, root: u32) -> usize {
        INPUT.with_borrow_mut(|v| {
            let rows = super::tree(&v[..count], root);
            for (chunk, row) in v.chunks_exact_mut(2).zip(&rows) {
                chunk.copy_from_slice(row);
            }
            rows.len()
        })
    }
    #[no_mangle]
    pub extern "C" fn group_create_valid(length: u32, exists: u32) -> u32 {
        match super::create_valid(length as usize, exists != 0) {
            Ok(()) => 0,
            Err("Group already exists.") => 2,
            Err(_) => 1,
        }
    }
    #[no_mangle]
    pub extern "C" fn reserve_group_members(count: usize) -> *mut u32 {
        INPUT.with_borrow_mut(|v| {
            v.resize(count * 2, 0);
            v.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn group_move_members(group: u32) {
        INPUT.with_borrow_mut(|v| {
            let n = v.len() / 2;
            let (groups, selection) = v.split_at_mut(n);
            super::move_members(groups, selection, group);
        })
    }
}
