//! The current revision sits between the undo and redo portions of this list.
//! Each step exchanges the entry at the cursor with its inverse.
#[derive(Default)]
pub struct Timeline<T> {
    entries: Vec<T>,
    cursor: usize,
}
impl<T> Timeline<T> {
    #[cfg(not(solid_palette_kernel))]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            cursor: 0,
        }
    }
    pub fn record(&mut self, previous: T) {
        self.entries.truncate(self.cursor);
        self.entries.push(previous);
        self.cursor += 1;
    }
    pub fn target(&self, redo: bool) -> Option<usize> {
        if redo {
            (self.cursor < self.entries.len()).then_some(self.cursor)
        } else {
            self.cursor.checked_sub(1)
        }
    }
    pub fn exchange(&mut self, redo: bool, inverse: T) -> Option<T> {
        let index = self.target(redo)?;
        self.cursor = if redo { index + 1 } else { index };
        Some(std::mem::replace(&mut self.entries[index], inverse))
    }
    pub fn retain_budget(&mut self, retained: usize) -> bool {
        if self.cursor > 80 || (self.cursor > 1 && retained > 16_000_000) {
            self.entries.remove(0);
            self.cursor -= 1;
            true
        } else {
            false
        }
    }
    #[cfg(not(solid_palette_kernel))]
    pub fn fill_target(&mut self, redo: bool, value: T) {
        let index = self.target(redo).expect("reserved history slot");
        self.entries[index] = value;
    }
    #[cfg(not(solid_palette_kernel))]
    pub fn entries(&self) -> &[T] {
        &self.entries
    }
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use super::Timeline;
    use std::cell::RefCell;
    thread_local! { static RESULT:RefCell<Vec<u32>>=const{RefCell::new(Vec::new())}; }

    // Return a permutation of the host's snapshot array, prefixed with its new
    // cursor and length. Index 'count' identifies the incoming snapshot.
    #[no_mangle]
    pub extern "C" fn history_transition(
        count: u32,
        cursor: u32,
        op: u32,
        retained: f64,
    ) -> *const u32 {
        if count > 81 || cursor > count {
            return std::ptr::null();
        }
        let mut list = Timeline {
            entries: (0..count).collect(),
            cursor: cursor as usize,
        };
        match op {
            0 => list.record(count),
            1 | 2 => {
                if list.exchange(op == 2, count).is_none() {
                    return std::ptr::null();
                }
            }
            3 => {
                if !list.retain_budget(retained as usize) {
                    return std::ptr::null();
                }
            }
            _ => return std::ptr::null(),
        }
        RESULT.with_borrow_mut(|out| {
            out.clear();
            out.push(list.cursor as u32);
            out.push(list.entries.len() as u32);
            out.extend(list.entries);
            out.as_ptr()
        })
    }
}
