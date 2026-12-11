//! C ABI for svg3dx-preview.
//!
//! Memory: Rust allocates PNG buffers; caller frees via `svg3dx_preview_buffer_free`.
//! On failure, APIs return NULL and set a message readable via `svg3dx_preview_last_error`.

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;
use std::slice;
use std::sync::Mutex;

use svg3dx_preview::{preview_document_bytes, preview_file, PreviewOptions, PreviewQuality};

/// Opaque PNG buffer returned by preview APIs.
pub struct Svg3dxPreviewBuffer {
    data: Vec<u8>,
}

static LAST_ERROR: Mutex<Option<CString>> = Mutex::new(None);

fn set_error(msg: impl Into<String>) {
    let msg = msg.into();
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = CString::new(msg).ok();
    }
}

fn clear_error() {
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = None;
    }
}

fn quality_from_cstr(q: *const c_char) -> Result<PreviewQuality, String> {
    if q.is_null() {
        return Ok(PreviewQuality::Fast);
    }
    let s = unsafe { CStr::from_ptr(q) }
        .to_str()
        .map_err(|e| format!("quality UTF-8: {e}"))?;
    if s.is_empty() {
        return Ok(PreviewQuality::Fast);
    }
    PreviewQuality::parse(s).ok_or_else(|| format!("unknown quality {s:?} (use fast|near)"))
}

fn parse_params_json(params_json: *const c_char) -> Result<HashMap<String, String>, String> {
    let mut map = HashMap::new();
    if params_json.is_null() {
        return Ok(map);
    }
    let raw = unsafe { CStr::from_ptr(params_json) }
        .to_str()
        .map_err(|e| format!("params_json UTF-8: {e}"))?;
    if raw.is_empty() {
        return Ok(map);
    }
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("params_json: {e}"))?;
    let serde_json::Value::Object(obj) = value else {
        return Err("params_json must be a JSON object".into());
    };
    for (k, v) in obj {
        let s = match v {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        };
        map.insert(k, s);
    }
    Ok(map)
}

fn box_png(png: Vec<u8>) -> *mut Svg3dxPreviewBuffer {
    clear_error();
    Box::into_raw(Box::new(Svg3dxPreviewBuffer { data: png }))
}

/// Preview a file path. `quality` is "fast" or "near" (NULL → fast).
/// `params_json` optional JSON object; `model` optional C string.
/// Returns NULL on failure — see `svg3dx_preview_last_error`.
#[no_mangle]
pub extern "C" fn svg3dx_preview_file(
    path: *const c_char,
    width: u32,
    height: u32,
    quality: *const c_char,
    params_json: *const c_char,
    model: *const c_char,
) -> *mut Svg3dxPreviewBuffer {
    if path.is_null() {
        set_error("path is null");
        return ptr::null_mut();
    }
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        set_error("path is not valid UTF-8");
        return ptr::null_mut();
    };
    let model = if model.is_null() {
        None
    } else {
        match unsafe { CStr::from_ptr(model) }.to_str() {
            Ok(s) if !s.is_empty() => Some(s.to_string()),
            Ok(_) => None,
            Err(e) => {
                set_error(format!("model UTF-8: {e}"));
                return ptr::null_mut();
            }
        }
    };
    let quality = match quality_from_cstr(quality) {
        Ok(q) => q,
        Err(e) => {
            set_error(e);
            return ptr::null_mut();
        }
    };
    let params = match parse_params_json(params_json) {
        Ok(p) => p,
        Err(e) => {
            set_error(e);
            return ptr::null_mut();
        }
    };
    let opts = PreviewOptions {
        quality,
        width: width.max(1),
        height: height.max(1),
        background: PreviewOptions::default().background,
        params,
        model,
    };
    match preview_file(path, &opts) {
        Ok(out) => box_png(out.png),
        Err(e) => {
            set_error(e.to_string());
            ptr::null_mut()
        }
    }
}

/// Preview document bytes (`.svg3dx` or `.svg3dxz`).
/// `hint` optional path hint for ZIP detection (may be NULL).
#[no_mangle]
pub extern "C" fn svg3dx_preview_bytes(
    data: *const u8,
    len: usize,
    hint: *const c_char,
    width: u32,
    height: u32,
    quality: *const c_char,
    params_json: *const c_char,
    model: *const c_char,
) -> *mut Svg3dxPreviewBuffer {
    if data.is_null() && len != 0 {
        set_error("data is null");
        return ptr::null_mut();
    }
    let bytes = if len == 0 {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(data, len) }
    };
    let hint = if hint.is_null() {
        None
    } else {
        match unsafe { CStr::from_ptr(hint) }.to_str() {
            Ok(s) => Some(s),
            Err(e) => {
                set_error(format!("hint UTF-8: {e}"));
                return ptr::null_mut();
            }
        }
    };
    let model = if model.is_null() {
        None
    } else {
        match unsafe { CStr::from_ptr(model) }.to_str() {
            Ok(s) if !s.is_empty() => Some(s.to_string()),
            Ok(_) => None,
            Err(e) => {
                set_error(format!("model UTF-8: {e}"));
                return ptr::null_mut();
            }
        }
    };
    let quality = match quality_from_cstr(quality) {
        Ok(q) => q,
        Err(e) => {
            set_error(e);
            return ptr::null_mut();
        }
    };
    let params = match parse_params_json(params_json) {
        Ok(p) => p,
        Err(e) => {
            set_error(e);
            return ptr::null_mut();
        }
    };
    let opts = PreviewOptions {
        quality,
        width: width.max(1),
        height: height.max(1),
        background: PreviewOptions::default().background,
        params,
        model,
    };
    match preview_document_bytes(bytes, hint, &opts) {
        Ok(out) => box_png(out.png),
        Err(e) => {
            set_error(e.to_string());
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn svg3dx_preview_buffer_data(buf: *const Svg3dxPreviewBuffer) -> *const u8 {
    if buf.is_null() {
        return ptr::null();
    }
    unsafe { (*buf).data.as_ptr() }
}

#[no_mangle]
pub extern "C" fn svg3dx_preview_buffer_len(buf: *const Svg3dxPreviewBuffer) -> usize {
    if buf.is_null() {
        return 0;
    }
    unsafe { (*buf).data.len() }
}

#[no_mangle]
pub extern "C" fn svg3dx_preview_buffer_free(buf: *mut Svg3dxPreviewBuffer) {
    if buf.is_null() {
        return;
    }
    unsafe {
        drop(Box::from_raw(buf));
    }
}

/// NUL-terminated last error message, or NULL if none. Valid until the next API call.
#[no_mangle]
pub extern "C" fn svg3dx_preview_last_error() -> *const c_char {
    match LAST_ERROR.lock() {
        Ok(slot) => slot
            .as_ref()
            .map(|s| s.as_ptr())
            .unwrap_or(ptr::null()),
        Err(_) => ptr::null(),
    }
}
