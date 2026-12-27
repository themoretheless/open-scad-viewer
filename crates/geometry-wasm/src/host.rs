//! What the module tells its host without importing anything: one slot, `abi_host`, that the host
//! may fill with a function of its own. It gets the stage of a long operation and the whole
//! percents behind it, and stops the operation by answering 0. The host calls `abi_watch(1)` once
//! the slot is filled; before that nobody is asked.
use geometry_bridge::progress;
use std::alloc::{GlobalAlloc, Layout, System};

#[cfg(target_arch = "wasm32")]
core::arch::global_asm!(
    ".globl abi_host",
    ".export_name abi_host, abi_host",
    ".tabletype abi_host, funcref, 1, 1",
    "abi_host:",
    ".globl tell_host",
    ".functype tell_host (i32, i32, i32) -> (i32)",
    "tell_host:",
    ".functype tell_host (i32, i32, i32) -> (i32)",
    "local.get 0",
    "local.get 1",
    "local.get 2",
    "i32.const 0",
    "call_indirect abi_host, (i32, i32, i32) -> (i32)",
    "end_function",
);
#[cfg(target_arch = "wasm32")]
unsafe extern "C" {
    safe fn tell_host(stage: *const u8, len: usize, percent: u32) -> u32;
}
/// Native builds of this crate have no host.
#[cfg(not(target_arch = "wasm32"))]
fn tell_host(_stage: *const u8, _len: usize, _percent: u32) -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn abi_watch(on: u32) {
    let tell = |stage: &'static str, percent| tell_host(stage.as_ptr(), stage.len(), percent) != 0;
    progress::watch((on != 0).then(|| Box::new(tell) as progress::Watcher));
}

/// Counts the live bytes, so that an operation is refused before the memory of the module ends.
struct Counted;

// SAFETY: every request goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            progress::allocated(layout.size());
        }
        block
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let block = unsafe { System.alloc_zeroed(layout) };
        if !block.is_null() {
            progress::allocated(layout.size());
        }
        block
    }
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let moved = unsafe { System.realloc(block, layout, size) };
        if !moved.is_null() {
            progress::freed(layout.size());
            progress::allocated(size);
        }
        moved
    }
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        progress::freed(layout.size());
        unsafe { System.dealloc(block, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;
