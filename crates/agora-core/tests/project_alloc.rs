//! A separate test binary keeps the allocation counter local to this check.
use agora_core::same_project;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards every call to the system allocator unchanged; only counts allocations on the calling thread.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn allocs() -> usize {
    ALLOCS.with(Cell::get)
}

#[test]
fn identical_legacy_ids_do_not_allocate_to_fold_their_paths() {
    // Folding this mixed-case path would allocate. Compare two separate strings with equal contents.
    let left = format!("github.com/Owner/Repo.GIT#{}", "a".repeat(40));
    let right = left.clone();
    assert!(same_project(&left, &right));
    let before = allocs();
    let equal = same_project(std::hint::black_box(&left), std::hint::black_box(&right));
    let after = allocs();
    assert!(equal);
    assert_eq!(after - before, 0);
}
