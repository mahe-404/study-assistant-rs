//! WebAssembly 导出（target: wasm32-unknown-unknown）。
//!
//! 故意不用 wasm-bindgen：只暴露几个 `extern "C"` 函数，JS 侧用
//! `WebAssembly.instantiate` + 手写胶水（js/study-core.js）即可，构建链更短。
//!
//! ABI：
//!   alloc_bytes(len) -> ptr            调用方把 UTF-8 字节写进线性内存
//!   dispatch(opPtr, opLen, payloadPtr, payloadLen) -> ptr
//!   result_len() -> len                上一次 dispatch 的结果长度（UTF-8 JSON）
//!   dealloc_bytes(ptr, len)            释放
//!   parse_cmap_buf(fontPtr, fontLen) -> ptr   （u32 数组）
//!   u32_result_len() -> len
//!   dealloc_u32(ptr, len)

use std::alloc::{alloc, dealloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering};

static RESULT_LEN: AtomicUsize = AtomicUsize::new(0);
static U32_RESULT_LEN: AtomicUsize = AtomicUsize::new(0);

#[no_mangle]
pub extern "C" fn core_abi_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn alloc_bytes(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    match Layout::from_size_align(len, 1) {
        Ok(layout) => unsafe { alloc(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dealloc_bytes(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { dealloc(ptr, layout) };
    }
}

unsafe fn bytes_from<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

fn leak_bytes(bytes: Vec<u8>) -> *mut u8 {
    let mut boxed = bytes.into_boxed_slice();
    let ptr = boxed.as_mut_ptr();
    let len = boxed.len();
    RESULT_LEN.store(len, Ordering::SeqCst);
    std::mem::forget(boxed);
    ptr
}

#[no_mangle]
pub extern "C" fn result_len() -> usize {
    RESULT_LEN.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn dispatch(
    op_ptr: *const u8,
    op_len: usize,
    payload_ptr: *const u8,
    payload_len: usize,
) -> *mut u8 {
    let op_bytes = unsafe { bytes_from(op_ptr, op_len) };
    let payload_bytes = unsafe { bytes_from(payload_ptr, payload_len) };
    let op = String::from_utf8_lossy(op_bytes);
    let payload = String::from_utf8_lossy(payload_bytes);
    let out = study_core::api::dispatch(&op, &payload);
    leak_bytes(out.into_bytes())
}

/// 解析 TTF/OTF 的 cmap，返回堆上的 u32 数组（长度用 `u32_result_len()` 取）。
#[no_mangle]
pub extern "C" fn parse_cmap_buf(ptr: *const u8, len: usize) -> *mut u32 {
    let data = unsafe { bytes_from(ptr, len) };
    let codes = study_core::api::parse_cmap_bytes(data);
    let mut boxed = codes.into_boxed_slice();
    let out_ptr = boxed.as_mut_ptr();
    let out_len = boxed.len();
    U32_RESULT_LEN.store(out_len, Ordering::SeqCst);
    std::mem::forget(boxed);
    out_ptr
}

#[no_mangle]
pub extern "C" fn u32_result_len() -> usize {
    U32_RESULT_LEN.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn dealloc_u32(ptr: *mut u32, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    unsafe {
        let _ = Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len));
    }
}
