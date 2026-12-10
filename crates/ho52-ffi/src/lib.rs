//! C ABI for the ho52 driver. See `include/ho52.h`.
//!
//! Strings returned to C are UTF-8, NUL-terminated and owned by the caller,
//! who frees them with `ho52_free_string`. On failure, functions return NULL
//! or a negative value and, if `err` is not NULL, store an error message in
//! `*err` (also freed with `ho52_free_string`).

use std::ffi::{c_char, c_int, CStr, CString};
use std::ptr;
use std::time::Duration;

use ho52::Scope;

pub struct Ho52Scope(Scope);

fn out_str(s: String) -> *mut c_char {
    CString::new(s.replace('\0', " ")).unwrap().into_raw()
}

unsafe fn set_err(err: *mut *mut c_char, msg: impl ToString) {
    if !err.is_null() {
        *err = out_str(msg.to_string());
    }
}

unsafe fn in_str<'a>(p: *const c_char) -> Option<&'a str> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_str().ok()).flatten()
}

/// Run `f`, turning errors and panics into `err` plus `fail`.
unsafe fn guard<T>(err: *mut *mut c_char, fail: T, f: impl FnOnce() -> Result<T, String>) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            set_err(err, e);
            fail
        }
        Err(_) => {
            set_err(err, "internal panic in ho52");
            fail
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn ho52_list_json(err: *mut *mut c_char) -> *mut c_char {
    guard(err, ptr::null_mut(), || {
        let l = ho52::list().map_err(|e| e.to_string())?;
        Ok(out_str(serde_json::to_string(&l).unwrap()))
    })
}

#[no_mangle]
pub unsafe extern "C" fn ho52_open(serial: *const c_char, err: *mut *mut c_char) -> *mut Ho52Scope {
    guard(err, ptr::null_mut(), || {
        let s = Scope::open(in_str(serial)).map_err(|e| e.to_string())?;
        Ok(Box::into_raw(Box::new(Ho52Scope(s))))
    })
}

#[no_mangle]
pub unsafe extern "C" fn ho52_close(s: *mut Ho52Scope) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

#[no_mangle]
pub unsafe extern "C" fn ho52_set_timeout_ms(s: *mut Ho52Scope, ms: u32) {
    if let Some(s) = s.as_mut() {
        s.0.set_timeout(Duration::from_millis(ms.into()));
    }
}

#[no_mangle]
pub unsafe extern "C" fn ho52_send(s: *mut Ho52Scope, cmd: *const c_char, err: *mut *mut c_char) -> c_int {
    guard(err, -1, || {
        let s = s.as_mut().ok_or("null scope")?;
        let c = in_str(cmd).ok_or("bad command string")?;
        s.0.send(c).map_err(|e| e.to_string())?;
        Ok(0)
    })
}

#[no_mangle]
pub unsafe extern "C" fn ho52_query(s: *mut Ho52Scope, cmd: *const c_char, err: *mut *mut c_char) -> *mut c_char {
    guard(err, ptr::null_mut(), || {
        let s = s.as_mut().ok_or("null scope")?;
        let c = in_str(cmd).ok_or("bad command string")?;
        Ok(out_str(s.0.query(c).map_err(|e| e.to_string())?))
    })
}

/// Capture every enabled channel; returns the JSON form of `ho52::Capture`.
#[no_mangle]
pub unsafe extern "C" fn ho52_capture_json(s: *mut Ho52Scope, err: *mut *mut c_char) -> *mut c_char {
    guard(err, ptr::null_mut(), || {
        let s = s.as_mut().ok_or("null scope")?;
        let cap = s.0.capture().map_err(|e| e.to_string())?;
        Ok(out_str(serde_json::to_string(&cap).unwrap()))
    })
}

/// The screen as BMP bytes; free with `ho52_free_bytes(ptr, len)`.
#[no_mangle]
pub unsafe extern "C" fn ho52_screenshot(s: *mut Ho52Scope, len: *mut usize, err: *mut *mut c_char) -> *mut u8 {
    guard(err, ptr::null_mut(), || {
        let s = s.as_mut().ok_or("null scope")?;
        let b = s.0.screenshot().map_err(|e| e.to_string())?.into_boxed_slice();
        if !len.is_null() {
            *len = b.len();
        }
        Ok(Box::into_raw(b) as *mut u8)
    })
}

/// Render a capture (the JSON from `ho52_capture_json`) to PNG bytes; free
/// with `ho52_free_bytes(ptr, len)`. `title` may be NULL.
#[no_mangle]
pub unsafe extern "C" fn ho52_render_png(
    capture_json: *const c_char,
    width: u32,
    height: u32,
    title: *const c_char,
    len: *mut usize,
    err: *mut *mut c_char,
) -> *mut u8 {
    guard(err, ptr::null_mut(), || {
        let text = in_str(capture_json).ok_or("bad capture JSON string")?;
        let cap: ho52::Capture = serde_json::from_str(text).map_err(|e| format!("capture JSON: {e}"))?;
        let opt = ho52::RenderOptions { width, height, title: in_str(title).map(str::to_owned) };
        let png = ho52::render_png(&cap, &opt).map_err(|e| e.to_string())?.into_boxed_slice();
        if !len.is_null() {
            *len = png.len();
        }
        Ok(Box::into_raw(png) as *mut u8)
    })
}

#[no_mangle]
pub unsafe extern "C" fn ho52_free_bytes(p: *mut u8, len: usize) {
    if !p.is_null() {
        drop(Box::from_raw(ptr::slice_from_raw_parts_mut(p, len)));
    }
}

#[no_mangle]
pub unsafe extern "C" fn ho52_free_string(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}
