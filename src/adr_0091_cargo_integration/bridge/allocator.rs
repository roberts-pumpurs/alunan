// The bridge owns Rust's global allocator. No Alunan arena can free these blocks.
use core::alloc::{GlobalAlloc, Layout};

struct SystemAllocator;

extern "C" {
    fn posix_memalign(ptr: *mut *mut core::ffi::c_void, alignment: usize, size: usize) -> i32;
    fn free(ptr: *mut core::ffi::c_void);
}

unsafe impl GlobalAlloc for SystemAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut ptr = core::ptr::null_mut();
        let alignment = layout.align().max(core::mem::size_of::<*mut u8>());
        // Layout gives a power of two. POSIX also requires a multiple of pointer size.
        if unsafe { posix_memalign(&mut ptr, alignment, layout.size()) } == 0 {
            ptr.cast()
        } else {
            core::ptr::null_mut()
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
        unsafe { free(ptr.cast()) }
    }
}

#[global_allocator]
static ALLOCATOR: SystemAllocator = SystemAllocator;
