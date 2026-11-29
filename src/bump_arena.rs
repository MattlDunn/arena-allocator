use std::{alloc::Layout, cell::Cell, ptr::{self, NonNull}};

use crate::utils::alignment_utils::align;

struct BumpArena {
    buf: Box<[u8]>,
    offset: Cell<usize>
}

impl BumpArena {
    pub fn with_capacity(capacity: usize) -> Option<Self> {
        let mut buf = Vec::new();
        buf.try_reserve_exact(capacity).ok()?;
        buf.resize(capacity, 0);

        Some(Self {
            buf: buf.into_boxed_slice(),
            offset: Cell::new(0)
        })
    }

    pub fn alloc_raw(&self, layout: Layout) -> Option<NonNull<u8>> {
        let current = self.offset.get();
        let aligned = align(current, layout.align())?;
        let next = aligned.checked_add(layout.size())?;

        if next > self.buf.len() {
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

    pub fn reset(&self) {
        self.offset.set(0)
    }

    pub fn used(&self) -> usize {
        self.offset.get()
    }

    pub fn capacity(&self) -> usize {
        self.buf.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod with_capacity {
        use super::*;

        #[test]
        fn initializes_with_non_zero_capacity() {
            let arena = BumpArena::with_capacity(8).unwrap();
            assert_eq!(arena.capacity(), 8);
            assert_eq!(arena.used(), 0);
        }

        #[test]
        fn initializes_with_zero_capacity() {
            let arena = BumpArena::with_capacity(0).unwrap();
            assert_eq!(arena.capacity(), 0);
            assert_eq!(arena.used(), 0);
        }

        #[test]
        fn initializes_with_too_much_capacity() {
            let arena = BumpArena::with_capacity(usize::MAX);
            assert!(arena.is_none());
        }
    }

    mod alloc_raw {
        use super::*;

        #[test]
        fn alloc_raw_returns_ptr() {
            let arena = BumpArena::with_capacity(16).unwrap();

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
            let arena = BumpArena::with_capacity(64).unwrap();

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
            let arena = BumpArena::with_capacity(64).unwrap();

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
        fn alloc_raw_fails_when_too_lage() {
            let arena = BumpArena::with_capacity(4).unwrap();

            let layout = Layout::new::<i64>();
            let ptr = arena.alloc_raw(layout);

            assert!(ptr.is_none())
        }
    }
}
