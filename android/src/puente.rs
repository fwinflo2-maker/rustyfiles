use super::*;
use std::ffi::{CString, c_void};
// Pass UTF-8 byte[] over JNI instead of Modified UTF-8 jstring so supplementary code points survive intact.
#[unsafe(no_mangle)]
unsafe extern "C" fn operar(input: *const u8, len: usize) -> *mut std::ffi::c_char {
    std::panic::catch_unwind(|| {
        let bytes = unsafe { std::slice::from_raw_parts(input, len) };
        let response = match serde_json::from_slice(bytes)
            .map_err(anyhow::Error::from)
            .and_then(run)
        {
            Ok(v) => json!({"value":v}),
            Err(e) => json!({"error":e.to_string()}),
        };
        CString::new(response.to_string()).unwrap().into_raw()
    })
    .unwrap_or(std::ptr::null_mut())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn liberar(p: *mut std::ffi::c_char) {
    drop(unsafe { CString::from_raw(p) })
}
#[unsafe(no_mangle)]
extern "C" fn control_rust(_env: *mut c_void, _class: *mut c_void, cmd: i32) -> i64 {
    if cmd == 0 {
        DONE.store(0, Relaxed);
        STOP.store(false, Relaxed)
    }
    if cmd == 1 {
        STOP.store(true, Relaxed)
    }
    if cmd == 3 {
        QUERY.fetch_add(1, Relaxed);
    }
    DONE.load(Relaxed) as i64
}
