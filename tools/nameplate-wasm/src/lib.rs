//! The nameplate rule behind a three-function C ABI: JSON in, JSON out.
//!
//! | Export | Takes | Returns |
//! |---|---|---|
//! | `np_alloc(len)` | a number of bytes | a buffer's pointer; null if memory is exhausted |
//! | `np_free(ptr, len)` | a buffer from `np_alloc` or `np_call` | nothing |
//! | `np_call(ptr, len)` | a UTF-8 request `nameplate.rule/1` | the answer, packed: pointer in the high 32 bits, length in the low; 0 if memory is exhausted |
//!
//! The module imports nothing. The host writes the request into a buffer from
//! `np_alloc`, calls `np_call`, reads the answer and frees both buffers with `np_free`.
//! Everything that decides is [`call`], the same `nameplate_core::rule::answer` the command
//! line uses, so the bytes are the same.
#![deny(unsafe_code)]

/// Answer a request given as bytes; invalid UTF-8 is refused like malformed JSON.
#[must_use]
pub fn call(input: &[u8]) -> String {
    match std::str::from_utf8(input) {
        Ok(s) => nameplate_core::rule::answer(s),
        Err(_) => nameplate_core::rule::refusal_json(&nameplate_core::Refusal::new(
            "request-malformed",
            "",
            "Die Anfrage ist kein UTF-8.",
        )),
    }
}

#[cfg(target_arch = "wasm32")]
mod abi {
    use std::alloc::{Layout, alloc, dealloc};

    /// A buffer of `len` bytes for the host to write a request into.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn np_alloc(len: usize) -> *mut u8 {
        match Layout::array::<u8>(len.max(1)) {
            // SAFETY: the layout has a non-zero size.
            Ok(layout) => unsafe { alloc(layout) },
            Err(_) => std::ptr::null_mut(),
        }
    }

    /// Release a buffer from `np_alloc` or `np_call`.
    ///
    /// # Safety
    /// `ptr` and `len` must come from `np_alloc(len)` or a packed `np_call` answer.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn np_free(ptr: *mut u8, len: usize) {
        if ptr.is_null() {
            return;
        }
        if let Ok(layout) = Layout::array::<u8>(len.max(1)) {
            // SAFETY: the caller passes a pointer this module allocated with this layout.
            unsafe { dealloc(ptr, layout) }
        }
    }

    /// Answer the request in `ptr[..len]`.
    ///
    /// # Safety
    /// `ptr[..len]` must be a buffer from `np_alloc` the host has written.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn np_call(ptr: *const u8, len: usize) -> u64 {
        if ptr.is_null() {
            return 0;
        }
        // SAFETY: the caller guarantees `ptr[..len]` is initialised memory from `np_alloc`.
        let input = unsafe { std::slice::from_raw_parts(ptr, len) };
        let answer = super::call(input).into_bytes();
        let out = np_alloc(answer.len());
        if out.is_null() {
            return 0;
        }
        // SAFETY: `out` has room for `answer.len()` bytes and does not overlap `answer`.
        unsafe { std::ptr::copy_nonoverlapping(answer.as_ptr(), out, answer.len()) };
        ((out as u64) << 32) | answer.len() as u64
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn invalid_utf8_is_refused() {
        assert!(super::call(&[0xff, 0xfe]).contains("request-malformed"));
    }
}
