pub fn align(offset: usize, alignment: usize) -> Option<usize> {
    debug_assert!(alignment.is_power_of_two());

    let mask = alignment - 1;
    offset.checked_add(mask).map(|sum| sum & !mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_rounds_up() {
        assert_eq!(align(5, 8), Some(8));
    }

    #[test]
    fn align_leaves_multiple_unchanged() {
        assert_eq!(align(16, 8), Some(16))
    }

    #[test]
    fn align_handles_overflow() {
        assert_eq!(align(usize::MAX - 6, 8), None)
    }
}
