//! Direction and source index travel together when the user reverses the input list.
#[no_mangle]
pub extern "C" fn surface_section_source(index: u32, count: u32, reverse_order: bool) -> u32 {
    if reverse_order && index < count {
        count - 1 - index
    } else {
        index
    }
}

#[no_mangle]
pub extern "C" fn surface_section_direction(reversed: bool, toggle: bool) -> bool {
    reversed ^ toggle
}
