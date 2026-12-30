use mara_scene::Image;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAlloc;

static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards directly to the system allocator and only increments an atomic counter.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        // SAFETY: caller upholds GlobalAlloc layout invariants.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: caller upholds GlobalAlloc pointer and layout invariants.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[test]
fn from_straight_rgba8_uses_single_allocation_and_from_premul_uses_none() {
    let bytes = vec![200u8; 64 * 64 * 4];
    let before = ALLOC_COUNT.load(Ordering::Relaxed);
    let image = Image::from_straight_rgba8(64, 64, &bytes).expect("64x64 straight image");
    let after = ALLOC_COUNT.load(Ordering::Relaxed);
    assert_eq!(
        after - before,
        1,
        "expected exactly one allocation for from_straight_rgba8, got {}",
        after - before
    );

    let pixels = Arc::clone(&image.pixels);
    let before = ALLOC_COUNT.load(Ordering::Relaxed);
    let shared = Image::from_premul_bgra8(64, 64, Arc::clone(&pixels)).expect("64x64 packed");
    let after = ALLOC_COUNT.load(Ordering::Relaxed);
    assert_eq!(
        after - before,
        0,
        "expected zero allocations for from_premul_bgra8"
    );
    assert!(Arc::ptr_eq(&shared.pixels, &pixels));
}
