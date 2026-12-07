//! A container for secret bytes that refuses to print them.
//!
//! Phase 1 keeps this std-only: the buffer is zeroed on drop with a volatile
//! barrier supplied by `core::hint::black_box`. Phase 2 replaces the zeroing
//! with the `zeroize` crate (volatile writes, compiler fences) once the crypto
//! crates land, and a test asserts the swap did not change the API.

use std::fmt;

/// Fixed-size secret bytes. `Debug` prints `<redacted>`; there is deliberately
/// no `Display` and no `Clone` that survives a `memcpy` audit.
pub struct Secret<const N: usize> {
    bytes: [u8; N],
}

impl<const N: usize> Secret<N> {
    pub fn new(bytes: [u8; N]) -> Self {
        Self { bytes }
    }

    pub fn zeros() -> Self {
        Self { bytes: [0u8; N] }
    }

    /// Borrow the bytes. Every call site is expected to keep the borrow short.
    pub fn expose(&self) -> &[u8; N] {
        &self.bytes
    }

    pub fn len(&self) -> usize {
        N
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

impl<const N: usize> Drop for Secret<N> {
    fn drop(&mut self) {
        for b in self.bytes.iter_mut() {
            *b = 0;
        }
        // Keep the compiler from eliding the wipe.
        let _ = core::hint::black_box(&self.bytes);
    }
}

impl<const N: usize> fmt::Debug for Secret<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_is_redacted() {
        let s = Secret::new([7u8; 32]);
        assert_eq!(format!("{s:?}"), "<redacted>");
        assert!(!format!("{s:?}").contains('7'));
    }

    #[test]
    fn exposes_exactly_the_bytes() {
        let s = Secret::new([1u8, 2, 3, 4]);
        assert_eq!(s.expose(), &[1u8, 2, 3, 4]);
        assert_eq!(s.len(), 4);
    }
}
