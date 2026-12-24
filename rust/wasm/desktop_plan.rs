//! Synchronous, single-owner WebAssembly transport for the existing desktop-plan/1
//! contract. No imports, filesystem, provider, geometry or host authority.
use std::cell::RefCell;
use tomoai_core::desktop_plan::{review, MAX_INPUT};

// JS copies a bounded request in and reads the response before the next call.
// The pointer is stable. Re-read memory.buffer after review, which can grow it.
thread_local! {
    static BUFFER: RefCell<[u8; MAX_INPUT]> = const { RefCell::new([0; MAX_INPUT]) };
}

#[no_mangle]
pub extern "C" fn tomoai_buffer_v1() -> *mut u8 {
    BUFFER.with(|slot| slot.borrow_mut().as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn tomoai_review_v1(len: usize) -> usize {
    run_review(len, review)
}

#[no_mangle]
pub extern "C" fn tomoai_session_review_v1(len: usize) -> usize {
    run_review(len, tomoai_core::desktop_session::review)
}

fn run_review(
    len: usize,
    review: fn(&[u8]) -> tomoai_core::types::Result<serde_json::Value>,
) -> usize {
    BUFFER.with(|slot| {
        let mut bytes = slot.borrow_mut();
        let result = bytes
            .get(..len)
            .and_then(|input| review(input).ok())
            .and_then(|value| serde_json::to_vec(&value).ok())
            .filter(|output| output.len() <= MAX_INPUT);
        bytes.fill(0);
        let Some(output) = result else { return 0 };
        bytes[..output.len()].copy_from_slice(&output);
        output.len()
    })
}
