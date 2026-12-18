//! Rust and WASI libc must share one allocator (mlua docs/wasm32.md).
use std::alloc::{GlobalAlloc, Layout};
use std::ffi::c_void;

struct WasiAllocator;

unsafe extern "C" {
    fn posix_memalign(ptr: *mut *mut c_void, align: usize, size: usize) -> i32;
    fn free(ptr: *mut c_void);
}

unsafe impl GlobalAlloc for WasiAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut ptr = std::ptr::null_mut();
        let align = layout.align().max(size_of::<usize>());
        if unsafe { posix_memalign(&mut ptr, align, layout.size()) } != 0 {
            return std::ptr::null_mut();
        }
        ptr.cast()
    }
    unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
        unsafe { free(ptr.cast()) };
    }
}

#[global_allocator]
static ALLOCATOR: WasiAllocator = WasiAllocator;

/// Read by miniquad's `init_plugins` and compared with `web/wasi_shim.js`'s
/// `version`: without it the page logs that the shim "is not used".
#[unsafe(no_mangle)]
pub extern "C" fn ember_wasi_shim_crate_version() -> u32 {
    1
}
