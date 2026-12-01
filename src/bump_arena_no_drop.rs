use std::{alloc::Layout, cell::Cell, ptr::{self, NonNull}};

use crate::utils::alignment_utils::align;

pub struct BumpArenaNoDrop {
    buf: NonNull<u8>,
    capacity: usize,
    max_align: usize,
    offset: Cell<usize>
}

impl BumpArenaNoDrop {
    pub fn with_capacity(capacity: usize, max_align: usize) -> Option<Self> {
        if !max_align.is_power_of_two() {
            return None;
        }

        let allocation_layout = Layout::from_size_align(capacity.max(1), max_align).ok()?;
        
        // SAFETY: allocation_layout is valid and non-zero
        let raw = unsafe { std::alloc::alloc(allocation_layout) };
        
        let buf = NonNull::new(raw)?;

        Some(Self {
            buf,
            capacity,
            max_align,
            offset: Cell::new(0)
        })
    }

    pub fn alloc_raw(&self, layout: Layout) -> Option<NonNull<u8>> {
        if layout.align() > self.max_align {
            return None;
        }

        let current = self.offset.get();
        let aligned = align(current, layout.align())?;
        let next = aligned.checked_add(layout.size())?;

        if next > self.capacity {
            return None;
        }
        
        self.offset.set(next);
        
        // SAFETY: aligned <= nect <= self.buf.len()
        unsafe {
            let ptr = self.buf.as_ptr().add(aligned) as *mut u8;
            Some(NonNull::new_unchecked(ptr))
        } 
    }

    pub fn alloc<'a, T>(&'a self, value: T) -> Option<&'a mut T> {
        let layout = Layout::new::<T>();
        let raw = self.alloc_raw(layout)?;
        let typed_ptr = raw.as_ptr() as *mut T;

        // SAFETY:
        // 1. raw has layout.size() and layout.align()
        // 2. the slice [aligned...next) is disjoint from other allocations
        // 3. ptr::write does not read uninitialized memory
        // 4. the 'a lifetime ties the returned reference to the arena
        unsafe {
            ptr::write(typed_ptr, value);
            Some(&mut *typed_ptr)
        }
    }

    pub fn reset(&mut self) {
        self.offset.set(0)
    }

    pub fn used(&self) -> usize {
        self.offset.get()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

impl Drop for BumpArenaNoDrop {
    fn drop(&mut self) {
        let layout = Layout::from_size_align(self.capacity.max(1), self.max_align).unwrap();
        unsafe { std::alloc::dealloc(self.buf.as_ptr(), layout) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod with_capacity {
        use super::*;

        #[test]
        fn initializes_with_non_zero_capacity() {
            let arena = BumpArenaNoDrop::with_capacity(8, 8).unwrap();
            assert_eq!(arena.capacity(), 8);
            assert_eq!(arena.used(), 0);
        }

        #[test]
        fn initializes_with_zero_capacity() {
            let arena = BumpArenaNoDrop::with_capacity(0, 4).unwrap();
            assert_eq!(arena.capacity(), 0);
            assert_eq!(arena.used(), 0);
        }

        #[test]
        fn none_initialized_with_too_much_capacity() {
            let arena = BumpArenaNoDrop::with_capacity(usize::MAX, 8);
            assert!(arena.is_none());
        }

        #[test]
        fn none_initialized_with_non_power_of_two_alignment() {
            let arena = BumpArenaNoDrop::with_capacity(8, 3);
            assert!(arena.is_none());
        }
    }

    mod alloc_raw {
        use super::*;

        #[test]
        fn alloc_raw_returns_ptr() {
            let arena = BumpArenaNoDrop::with_capacity(16, 8).unwrap();

            let layout = Layout::new::<i8>();
            let ptr = arena.alloc_raw(layout).unwrap();
            let typed_ptr = ptr.as_ptr().cast::<i8>();

            unsafe {
                typed_ptr.write(4);
                assert_eq!(typed_ptr.read(), 4);
            }

            assert_eq!(arena.used(), 1)
        }

        #[test]
        fn alloc_raw_multi_byte_returns_ptr() {
            let arena = BumpArenaNoDrop::with_capacity(64, 32).unwrap();

            let layout = Layout::new::<i32>();
            let ptr = arena.alloc_raw(layout).unwrap();
            let typed_ptr = ptr.as_ptr().cast::<i32>();

            assert_eq!((typed_ptr as usize) % layout.align(), 0);

            unsafe {
                typed_ptr.write(4);
                assert_eq!(typed_ptr.read(), 4);
            }

            assert_eq!(arena.used(), 4)
        }

        #[test]
        fn alloc_raw_allocates_different_types() {
            let arena = BumpArenaNoDrop::with_capacity(64, 32).unwrap();

            let layout_i16 = Layout::new::<i16>();
            let ptr_i16 = arena.alloc_raw(layout_i16).unwrap();
            let typed_ptr_i16 = ptr_i16.as_ptr().cast::<i16>();

            assert_eq!((typed_ptr_i16 as usize) % layout_i16.align(), 0);

            unsafe {
                typed_ptr_i16.write(4);
                assert_eq!(typed_ptr_i16.read(), 4);
            }

            assert_eq!(arena.used(), 2);

            let layout_i32 = Layout::new::<i32>();
            let ptr_i32 = arena.alloc_raw(layout_i32).unwrap();
            let typed_ptr_i32 = ptr_i32.as_ptr().cast::<i32>();

            assert_eq!((typed_ptr_i32 as usize) % layout_i32.align(), 0);

            unsafe {
                typed_ptr_i32.write(543);
                assert_eq!(typed_ptr_i32.read(), 543);
                
                assert_eq!(typed_ptr_i16.read(), 4);
            }

            assert_eq!(arena.used(), 8);

            unsafe {
                assert!(ptr_i16.as_ptr().add(layout_i16.size()) <= ptr_i32.as_ptr())
            }
        }

        #[test]
        fn alloc_raw_allocates_zero_bytes() {
            let arena = BumpArenaNoDrop::with_capacity(0, 4).unwrap();

            let layout = Layout::from_size_align(0, 4).unwrap();
            let ptr = arena.alloc_raw(layout).unwrap();

            assert_eq!((ptr.as_ptr() as usize) % layout.align(), 0);
            assert_eq!(arena.used(), 0);
        }

        #[test]
        fn alloc_raw_with_max_alignment() {
            let max_align = 32;
            let arena = BumpArenaNoDrop::with_capacity(1, max_align).unwrap();
            
            let layout = Layout::from_size_align(1, max_align).unwrap();
            let ptr = arena.alloc_raw(layout).unwrap();

            assert_eq!((ptr.as_ptr() as usize) % layout.align(), 0);
            assert_eq!(arena.used(), 1);
        }

        #[test]
        fn alloc_raw_allocates_after_failing() {
            let arena = BumpArenaNoDrop::with_capacity(4, 8).unwrap();

            let layout = Layout::new::<i64>();
            let ptr = arena.alloc_raw(layout);

            assert!(ptr.is_none());

            let layout = Layout::new::<i32>();
            let ptr = arena.alloc_raw(layout).unwrap();
            let typed_ptr = ptr.as_ptr().cast::<i32>();

            unsafe {
                typed_ptr.write(4);
                assert_eq!(typed_ptr.read(), 4);
            }

            assert_eq!(arena.used(), 4)
        }

        #[test]
        fn alloc_raw_fails_when_too_large() {
            let arena = BumpArenaNoDrop::with_capacity(4, 64).unwrap();

            let layout = Layout::new::<i64>();
            let ptr = arena.alloc_raw(layout);

            assert!(ptr.is_none())
        }

        #[test]
        fn alloc_raw_fails_when_alignment_greater_than_max() {
            let arena = BumpArenaNoDrop::with_capacity(64, 16).unwrap();

            let layout = Layout::from_size_align(32, 32).unwrap();
            let ptr = arena.alloc_raw(layout);

            assert!(ptr.is_none())
        }

        #[test]
        fn alloc_raw_fails_when_padding_overflows() {
            let arena = BumpArenaNoDrop::with_capacity(32, 16).unwrap();

            let layout = Layout::from_size_align(1, 1).unwrap();
            let ptr = arena.alloc_raw(layout);

            assert!(ptr.is_some());
            assert_eq!(arena.used(), 1);

            let layout = Layout::from_size_align(31, 16).unwrap();
            let ptr = arena.alloc_raw(layout);

            assert!(ptr.is_none());
            assert_eq!(arena.used(), 1);
        }
    }

    mod alloc {
        use super::*;

        #[repr(align(8))]
        struct AlignedZst;

        #[repr(align(16))]
        struct OverAligned {
            _byte: u8,
        }

        #[test]
        fn alloc_returns_initialized_mutable_value() {
            let arena = BumpArenaNoDrop::with_capacity(8, 4).unwrap();

            let value = arena.alloc(42_u32).unwrap();
            assert_eq!(*value, 42);

            *value = 7;
            assert_eq!(*value, 7);
            assert_eq!(arena.used(), std::mem::size_of::<u32>());
        }

        #[test]
        fn alloc_keeps_multiple_values_disjoint() {
            let arena = BumpArenaNoDrop::with_capacity(16, 8).unwrap();

            let first = arena.alloc(5_u16).unwrap();
            let second = arena.alloc(123_i32).unwrap();

            assert_eq!(*first, 5);
            assert_eq!(*second, 123);
            assert_eq!((second as *mut i32 as usize) % std::mem::align_of::<i32>(), 0);
            assert_eq!(arena.used(), 8);

            *first = 9;
            assert_eq!(*first, 9);
            assert_eq!(*second, 123);
        }

        #[test]
        fn alloc_fails_when_capacity_is_insufficient_without_consuming_space() {
            let arena = BumpArenaNoDrop::with_capacity(4, 8).unwrap();

            assert!(arena.alloc(1_i64).is_none());
            assert_eq!(arena.used(), 0);

            assert_eq!(*arena.alloc(7_i32).unwrap(), 7);
            assert_eq!(arena.used(), 4);
        }

        #[test]
        fn alloc_fails_when_type_alignment_exceeds_max_align() {
            let arena = BumpArenaNoDrop::with_capacity(16, 8).unwrap();

            assert!(arena.alloc(OverAligned { _byte: 1 }).is_none());
            assert_eq!(arena.used(), 0);
        }

        #[test]
        fn alloc_supports_aligned_zero_sized_types() {
            let arena = BumpArenaNoDrop::with_capacity(0, 8).unwrap();

            let value = arena.alloc(AlignedZst).unwrap();

            assert_eq!(
                (&*value as *const AlignedZst as usize) % std::mem::align_of::<AlignedZst>(),
                0
            );
            assert_eq!(arena.used(), 0);
        }
    }

    mod reset {
        use super::*;

        #[test]
        fn reset_clears_used_space_and_allows_reuse() {
            let mut arena = BumpArenaNoDrop::with_capacity(8, 8).unwrap();

            {
                let first = arena.alloc(1_u8).unwrap();
                let second = arena.alloc(2_u32).unwrap();
                assert_eq!(*first, 1);
                assert_eq!(*second, 2);
                assert_eq!(arena.used(), 8);
            }

            arena.reset();

            assert_eq!(arena.used(), 0);
            assert_eq!(arena.capacity(), 8);
            assert_eq!(*arena.alloc(3_u64).unwrap(), 3);
            assert_eq!(arena.used(), 8);
        }

        #[test]
        fn reset_recovers_space_after_arena_is_full() {
            let mut arena = BumpArenaNoDrop::with_capacity(4, 4).unwrap();

            {
                let value = arena.alloc(42_u32).unwrap();
                assert_eq!(*value, 42);
                assert!(arena.alloc(1_u8).is_none());
            }

            arena.reset();

            assert_eq!(arena.used(), 0);
            assert_eq!(*arena.alloc(7_u32).unwrap(), 7);
            assert_eq!(arena.used(), 4);
        }
    }
}
