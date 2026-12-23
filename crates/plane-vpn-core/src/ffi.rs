//! C ABI for the iOS packet tunnel extension and SwiftUI app.
//!
//! All functions are null-safe and catch Rust panics so a bug cannot unwind
//! across the FFI boundary. Strings returned by `plane_vpn_register_warp` and
//! `plane_vpn_parse_wg_config` must be freed with `plane_vpn_free_string`.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::config::{parse_wg_config, WgConfig};
use crate::tunnel::{PacketSink, Tunnel};
use crate::warp::register_warp;

/// Callback invoked by the tunnel engine for every decrypted IP packet.
/// `ctx` is the opaque pointer passed to [`plane_vpn_tunnel_start`],
/// `family` is 4 for IPv4 and 6 for IPv6. May be called from engine threads.
pub type PlanePacketCallback =
    Option<extern "C" fn(ctx: *mut c_void, packet: *const u8, len: usize, family: c_int)>;

/// Opaque handle to a running tunnel.
pub struct PlaneTunnel {
    tunnel: Tunnel,
}

fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().ok().map(str::to_owned)
}

fn cstring_to_raw(value: String) -> *mut c_char {
    // JSON produced by serde_json never contains NUL bytes, but be defensive.
    CString::new(value)
        .unwrap_or_else(|_| CString::new("{\"ok\":false,\"error\":\"internal NUL byte\"}").unwrap())
        .into_raw()
}

fn json_ok(payload: Value) -> *mut c_char {
    cstring_to_raw(payload.to_string())
}

fn json_error(message: &str) -> *mut c_char {
    let value = json!({ "ok": false, "error": message });
    cstring_to_raw(value.to_string())
}

fn write_c_string(buf: *mut c_char, cap: usize, text: &str) {
    if buf.is_null() || cap == 0 {
        return;
    }
    let bytes = text.as_bytes();
    let max = cap - 1;
    let len = bytes.len().min(max);
    // Truncate on a UTF-8 char boundary when needed.
    let mut len = len;
    while len > 0 && !text.is_char_boundary(len) {
        len -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, len);
        *buf.add(len) = 0;
    }
}

/// Register a new free Cloudflare WARP device.
///
/// Returns a malloc-like string owned by Rust:
/// `{"ok":true,"registration":{...}}` or `{"ok":false,"error":"..."}`.
/// Free the result with [`plane_vpn_free_string`].
///
/// # Safety
/// `api_base` and `endpoint_override` must be NUL-terminated UTF-8 strings or NULL.
#[no_mangle]
pub extern "C" fn plane_vpn_register_warp(
    api_base: *const c_char,
    endpoint_override: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let api_base = cstr_to_string(api_base).unwrap_or_default();
        let endpoint_override =
            cstr_to_string(endpoint_override).filter(|value| !value.trim().is_empty());
        match register_warp(&api_base, endpoint_override.as_deref()) {
            Ok(registration) => json_ok(json!({ "ok": true, "registration": registration })),
            Err(message) => json_error(&message),
        }
    }));
    result.unwrap_or_else(|_| json_error("Внутренняя ошибка Rust при регистрации WARP"))
}

/// Parse a WireGuard (`wg-quick`) configuration.
///
/// Returns `{"ok":true,"config":{...}}` or `{"ok":false,"error":"..."}`.
/// Free the result with [`plane_vpn_free_string`].
///
/// # Safety
/// `config_text` must be a NUL-terminated UTF-8 string or NULL.
#[no_mangle]
pub extern "C" fn plane_vpn_parse_wg_config(config_text: *const c_char) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = cstr_to_string(config_text) else {
            return json_error("Не передана конфигурация WireGuard");
        };
        match parse_wg_config(&text) {
            Ok(config) => json_ok(json!({ "ok": true, "config": config })),
            Err(message) => json_error(&message),
        }
    }));
    result.unwrap_or_else(|_| json_error("Внутренняя ошибка Rust при разборе конфигурации"))
}

/// Start a WireGuard tunnel from a JSON-encoded [`WgConfig`].
///
/// On success returns an opaque handle and writes nothing to `error_buf`.
/// On failure returns NULL and, if `error_buf` is not NULL, writes a
/// NUL-terminated UTF-8 error message of at most `error_buf_len` bytes
/// (including the terminator).
///
/// # Safety
/// `config_json` must be a NUL-terminated UTF-8 string. `error_buf` must be
/// writable for `error_buf_len` bytes or NULL. `callback` must stay valid
/// until the tunnel is stopped and freed; `ctx` is passed through unchanged.
#[no_mangle]
pub extern "C" fn plane_vpn_tunnel_start(
    config_json: *const c_char,
    callback: PlanePacketCallback,
    ctx: *mut c_void,
    error_buf: *mut c_char,
    error_buf_len: usize,
) -> *mut PlaneTunnel {
    let outcome = catch_unwind(AssertUnwindSafe(
        || -> Result<*mut PlaneTunnel, String> {
            let Some(text) = cstr_to_string(config_json) else {
                return Err("Не передана конфигурация туннеля".to_string());
            };
            let config: WgConfig = serde_json::from_str(&text)
                .map_err(|e| format!("Некорректная конфигурация туннеля: {e}"))?;
            let callback = callback.ok_or("Не передан обработчик входящих пакетов")?;

            // Wrapper that lets the callback be shared across engine threads.
            struct CallbackCtx {
                callback: extern "C" fn(*mut c_void, *const u8, usize, c_int),
                ctx: *mut c_void,
            }
            unsafe impl Send for CallbackCtx {}
            unsafe impl Sync for CallbackCtx {}

            let cb = Arc::new(CallbackCtx { callback, ctx });
            let sink: PacketSink = Arc::new(move |packet: &[u8], family: u8| {
                (cb.callback)(cb.ctx, packet.as_ptr(), packet.len(), family as c_int);
            });
            let tunnel = Tunnel::start(&config, sink)?;
            Ok(Box::into_raw(Box::new(PlaneTunnel { tunnel })))
        },
    ));

    match outcome {
        Ok(Ok(handle)) => handle,
        Ok(Err(message)) => {
            write_c_string(error_buf, error_buf_len, &message);
            std::ptr::null_mut()
        }
        Err(_) => {
            write_c_string(
                error_buf,
                error_buf_len,
                "Внутренняя ошибка Rust при запуске туннеля",
            );
            std::ptr::null_mut()
        }
    }
}

/// Encrypt and send one outbound IP packet.
/// Returns 0 on success, negative on error.
///
/// # Safety
/// `handle` must come from [`plane_vpn_tunnel_start`]; `data` must be valid
/// for `len` bytes.
#[no_mangle]
pub extern "C" fn plane_vpn_tunnel_send(
    handle: *mut PlaneTunnel,
    data: *const u8,
    len: usize,
) -> c_int {
    let result = catch_unwind(AssertUnwindSafe(|| -> c_int {
        if handle.is_null() || data.is_null() || len == 0 {
            return -1;
        }
        let tunnel = unsafe { &(*handle).tunnel };
        let packet = unsafe { std::slice::from_raw_parts(data, len) };
        match tunnel.send_ip_packet(packet) {
            Ok(()) => 0,
            Err(_) => -2,
        }
    }));
    result.unwrap_or(-3)
}

/// Write the tunnel status as a NUL-terminated JSON object into `buf`.
///
/// Returns 0 on success, -1 on invalid arguments, -2 if the buffer is too
/// small (the required size including NUL is returned as a negative number
/// in that case).
///
/// # Safety
/// `handle` must come from [`plane_vpn_tunnel_start`]; `buf` must be writable
/// for `buf_len` bytes.
#[no_mangle]
pub extern "C" fn plane_vpn_tunnel_status(
    handle: *mut PlaneTunnel,
    buf: *mut c_char,
    buf_len: usize,
) -> c_int {
    let result = catch_unwind(AssertUnwindSafe(|| -> c_int {
        if handle.is_null() || buf.is_null() || buf_len == 0 {
            return -1;
        }
        let tunnel = unsafe { &(*handle).tunnel };
        let status = tunnel.status();
        let json = match serde_json::to_string(&status) {
            Ok(json) => json,
            Err(_) => return -1,
        };
        let needed = json.len() + 1;
        if needed > buf_len {
            return -(needed as c_int);
        }
        write_c_string(buf, buf_len, &json);
        0
    }));
    result.unwrap_or(-3)
}

/// Stop the tunnel and wait for its threads. Idempotent.
///
/// # Safety
/// `handle` must be NULL or a pointer from [`plane_vpn_tunnel_start`].
#[no_mangle]
pub extern "C" fn plane_vpn_tunnel_stop(handle: *mut PlaneTunnel) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let tunnel = unsafe { &(*handle).tunnel };
        tunnel.stop();
    }));
}

/// Stop (if still running) and free a tunnel handle.
///
/// # Safety
/// `handle` must be NULL or a pointer from [`plane_vpn_tunnel_start`] that
/// has not been freed yet. No other thread may use it afterwards.
#[no_mangle]
pub extern "C" fn plane_vpn_tunnel_free(handle: *mut PlaneTunnel) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let boxed = unsafe { Box::from_raw(handle) };
        drop(boxed);
    }));
}

/// Free a string returned by `plane_vpn_register_warp` / `plane_vpn_parse_wg_config`.
///
/// # Safety
/// `ptr` must be NULL or a pointer returned by those functions, not yet freed.
#[no_mangle]
pub extern "C" fn plane_vpn_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = unsafe { CString::from_raw(ptr) };
    }));
}

/// Static version string of the Rust core (do not free).
#[no_mangle]
pub extern "C" fn plane_vpn_core_version() -> *const c_char {
    concat!("plane-vpn-core ", env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take_json(ptr: *mut c_char) -> Value {
        assert!(!ptr.is_null());
        let text = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned();
        plane_vpn_free_string(ptr);
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn parse_config_over_ffi() {
        let text = CString::new(
            "[Interface]\nPrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\nAddress = 10.0.0.2/32\n[Peer]\nPublicKey = bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=\nEndpoint = 162.159.192.1:2408\n",
        )
        .unwrap();
        let value = take_json(plane_vpn_parse_wg_config(text.as_ptr()));
        assert_eq!(value["ok"], true);
        assert_eq!(value["config"]["address_v4"], "10.0.0.2");
        assert_eq!(value["config"]["endpoint"], "162.159.192.1:2408");
        assert_eq!(value["config"]["peer_public_key"], "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=");

        let bad = CString::new("[Peer]\nEndpoint = 162.159.192.1:2408\n").unwrap();
        let value = take_json(plane_vpn_parse_wg_config(bad.as_ptr()));
        assert_eq!(value["ok"], false);
        assert!(value["error"].as_str().unwrap().contains("Interface"));

        // NULL input must not crash.
        let value = take_json(plane_vpn_parse_wg_config(std::ptr::null()));
        assert_eq!(value["ok"], false);
    }

    #[test]
    fn tunnel_start_reports_errors() {
        let cfg = CString::new(r#"{"private_key":"AAAA"}"#).unwrap();
        let mut err = [0 as c_char; 256];
        extern "C" fn cb(_: *mut c_void, _: *const u8, _: usize, _: c_int) {}
        let handle = plane_vpn_tunnel_start(
            cfg.as_ptr(),
            Some(cb),
            std::ptr::null_mut(),
            err.as_mut_ptr(),
            err.len(),
        );
        assert!(handle.is_null());
        let len = err.iter().position(|&b| b == 0).unwrap();
        let bytes: Vec<u8> = err[..len].iter().map(|&b| b as u8).collect();
        let message = std::str::from_utf8(&bytes).unwrap();
        assert!(message.contains("конфигурация"), "{message}");

        // Invalid arguments are handled gracefully.
        assert_eq!(plane_vpn_tunnel_send(std::ptr::null_mut(), std::ptr::null(), 0), -1);
        assert_eq!(plane_vpn_tunnel_status(std::ptr::null_mut(), err.as_mut_ptr(), err.len()), -1);
        plane_vpn_tunnel_stop(std::ptr::null_mut());
        plane_vpn_tunnel_free(std::ptr::null_mut());
        plane_vpn_free_string(std::ptr::null_mut());
        assert!(cstr_to_string(plane_vpn_core_version()).unwrap().starts_with("plane-vpn-core "));
    }

    #[test]
    fn tunnel_runs_over_ffi() {
        use crate::config::generate_keypair;

        let (client_private, client_public) = generate_keypair();
        let (_server_private, server_public) = generate_keypair();
        let config = json!({
            "private_key": client_private,
            "public_key": client_public,
            "address_v4": "10.0.0.2",
            "address_v6": null,
            "dns": [],
            "mtu": 1280,
            "peer_public_key": server_public,
            "preshared_key": null,
            "endpoint": "127.0.0.1:9",
            "allowed_ips": ["0.0.0.0/0"],
            "persistent_keepalive": 0,
            "source": "test",
            "name": "test"
        });
        let cfg = CString::new(config.to_string()).unwrap();
        let mut err = [0 as c_char; 128];
        extern "C" fn cb(_: *mut c_void, _: *const u8, _: usize, _: c_int) {}
        let handle = plane_vpn_tunnel_start(
            cfg.as_ptr(),
            Some(cb),
            std::ptr::null_mut(),
            err.as_mut_ptr(),
            err.len(),
        );
        assert!(!handle.is_null());

        let mut status_buf = [0 as c_char; 512];
        assert_eq!(
            plane_vpn_tunnel_status(handle, status_buf.as_mut_ptr(), status_buf.len()),
            0
        );
        let status = take_c_string(&status_buf);
        let status: Value = serde_json::from_str(&status).unwrap();
        assert_eq!(status["connected"], false);
        assert_eq!(status["state"], "connecting");
        assert_eq!(status["endpoint"], "127.0.0.1:9");

        // Buffer too small → negative required size.
        let mut tiny = [0 as c_char; 4];
        assert!(plane_vpn_tunnel_status(handle, tiny.as_mut_ptr(), tiny.len()) < 0);

        let packet = [0x45u8; 20];
        assert_eq!(plane_vpn_tunnel_send(handle, packet.as_ptr(), packet.len()), 0);
        // Not an IP packet.
        let bad = [0x00u8, 1, 2, 3];
        assert!(plane_vpn_tunnel_send(handle, bad.as_ptr(), bad.len()) < 0);

        plane_vpn_tunnel_stop(handle);
        assert!(plane_vpn_tunnel_send(handle, packet.as_ptr(), packet.len()) < 0);
        plane_vpn_tunnel_free(handle);
    }

    fn take_c_string(buf: &[c_char]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let bytes: Vec<u8> = buf[..len].iter().map(|&c| c as u8).collect();
        String::from_utf8(bytes).unwrap()
    }
}
