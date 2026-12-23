//! C ABI for hosting the shared Light terminal surface in a native application.

mod frame;

use light_bench::BenchRuntime;
use light_contracts::SimConfig;
use light_mock::MockClient;
use light_runtime::SimRuntime;
use light_tui::embedded::{Input, Key, LightSurface, Screen};
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

const SEED: u64 = 0x11_6487;
const MAX_COLUMNS: u16 = 240;
const MAX_ROWS: u16 = 120;

/// An opaque handle for the C caller. Access belongs to the host UI thread.
#[repr(C)]
pub struct LightIosHost {
    surface: LightSurface,
    columns: u16,
    rows: u16,
}

fn guarded<T>(fallback: T, run: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or(fallback)
}

fn dispatch(host: &mut LightIosHost, input: Input) -> bool {
    if matches!(host.surface.screen(), Screen::Closed) {
        return false;
    }
    host.surface.input(input);
    true
}

fn parse_key(key: &str) -> Option<Key> {
    let mut chars = key.chars();
    if let (Some(character), None) = (chars.next(), chars.next()) {
        return Some(Key::Char(character));
    }
    Some(match key.to_ascii_lowercase().as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "home" => Key::Home,
        "end" => Key::End,
        "tab" => Key::Tab,
        "backtab" => Key::BackTab,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        _ => return None,
    })
}

/// Creates the offline mock session and benchmark host.
#[unsafe(no_mangle)]
pub extern "C" fn light_ios_create() -> *mut LightIosHost {
    guarded(ptr::null_mut(), || {
        let Ok(sim) =
            SimRuntime::spawn(|| Box::new(MockClient::with_session(SEED, SimConfig::default())))
        else {
            return ptr::null_mut();
        };
        let bench = BenchRuntime::named("light-bench/mock", light_mock::bench_registry(SEED));
        Box::into_raw(Box::new(LightIosHost {
            surface: LightSurface::new(Box::new(sim), Box::new(bench)),
            columns: 0,
            rows: 0,
        }))
    })
}

/// # Safety
/// `host` must be null or a live handle returned by `light_ios_create`.
/// No other call may use the same handle during or after destruction.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_destroy(host: *mut LightIosHost) {
    if !host.is_null() {
        guarded((), || {
            // SAFETY: The caller transfers ownership of the live allocation.
            drop(unsafe { Box::from_raw(host) });
        });
    }
}

/// # Safety
/// `host` must be null or a live handle and calls on it must be serialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_screen(host: *const LightIosHost) -> u8 {
    guarded(2, || {
        // SAFETY: A non-null host is valid for the duration of this call.
        match unsafe { host.as_ref() }.map(|host| host.surface.screen()) {
            Some(Screen::Launch) => 0,
            Some(Screen::Lab) => 1,
            Some(Screen::Closed) | None => 2,
        }
    })
}

/// # Safety
/// `host` must be null or a live handle and calls on it must be serialized.
/// `key` must be null or a readable, NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_key(host: *mut LightIosHost, key: *const c_char) -> bool {
    guarded(false, || {
        // SAFETY: The caller provides exclusive access to the live host.
        let Some(host) = (unsafe { host.as_mut() }) else {
            return false;
        };
        if key.is_null() {
            return false;
        }
        // SAFETY: Non-null key pointers are valid NUL-terminated strings.
        let Some(key) = (unsafe { CStr::from_ptr(key) })
            .to_str()
            .ok()
            .and_then(parse_key)
        else {
            return false;
        };
        dispatch(host, Input::Key(key))
    })
}

/// # Safety
/// `host` must be null or a live handle and calls on it must be serialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_tap(host: *mut LightIosHost, column: u16, row: u16) -> bool {
    guarded(false, || {
        // SAFETY: The caller provides exclusive access to the live host.
        let Some(host) = (unsafe { host.as_mut() }) else {
            return false;
        };
        column < host.columns && row < host.rows && dispatch(host, Input::Tap { column, row })
    })
}

/// # Safety
/// `host` must be null or a live handle and calls on it must be serialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_scroll(host: *mut LightIosHost, up: bool) -> bool {
    guarded(false, || {
        // SAFETY: The caller provides exclusive access to the live host.
        unsafe { host.as_mut() }.is_some_and(|host| dispatch(host, Input::Scroll { up }))
    })
}

/// # Safety
/// `host` must be null or a live handle and calls on it must be serialized.
/// Free the returned pointer with `light_ios_string_free` without changing it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_frame(
    host: *mut LightIosHost,
    columns: u16,
    rows: u16,
) -> *mut c_char {
    guarded(ptr::null_mut(), || {
        if !(1..=MAX_COLUMNS).contains(&columns) || !(1..=MAX_ROWS).contains(&rows) {
            return ptr::null_mut();
        }
        // SAFETY: The caller provides exclusive access to the live host.
        let Some(host) = (unsafe { host.as_mut() }) else {
            return ptr::null_mut();
        };
        let editing_query = host.surface.wants_query_input();
        let buffer = host.surface.frame(columns, rows);
        host.columns = columns;
        host.rows = rows;
        frame::encode(buffer, editing_query)
            .ok()
            .and_then(|json| CString::new(json).ok())
            .map_or(ptr::null_mut(), CString::into_raw)
    })
}

/// # Safety
/// `frame` must be null or an unchanged allocation returned by `light_ios_frame`.
/// Release each allocation exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn light_ios_string_free(frame: *mut c_char) {
    if !frame.is_null() {
        // SAFETY: The caller transfers ownership of the original CString allocation.
        drop(unsafe { CString::from_raw(frame) });
    }
}

#[cfg(test)]
mod tests;
