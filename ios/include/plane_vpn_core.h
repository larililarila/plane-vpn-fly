// C ABI of the Plane VPN Fly Rust core (plane-vpn-core).
//
// All functions are null-safe. Functions returning `char *` return a
// NUL-terminated UTF-8 JSON string that must be freed with
// `plane_vpn_free_string`.
//
// JSON envelopes:
//   registration success: {"ok":true,"registration":{...WarpRegistration...}}
//   config parse success: {"ok":true,"config":{...WgConfig...}}
//   error:                {"ok":false,"error":"<Russian message>"}

#ifndef PLANE_VPN_CORE_H
#define PLANE_VPN_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Opaque handle to a running WireGuard tunnel.
typedef struct PlaneTunnel PlaneTunnel;

/// Invoked by the tunnel engine for every decrypted IP packet.
/// `family` is 4 for IPv4 and 6 for IPv6. May be called from engine threads.
/// `packet` is only valid for the duration of the callback.
typedef void (*PlanePacketCallback)(void *ctx, const uint8_t *packet,
                                    size_t len, int family);

/// Register a new free Cloudflare WARP device and return a WireGuard config.
/// `api_base` / `endpoint_override` may be NULL (defaults are used).
/// Returns JSON `{"ok":true,"registration":{...}}` or `{"ok":false,"error":"..."}`.
char *plane_vpn_register_warp(const char *api_base,
                              const char *endpoint_override);

/// Parse a WireGuard (`wg-quick`) configuration file.
/// Returns JSON `{"ok":true,"config":{...}}` or `{"ok":false,"error":"..."}`.
char *plane_vpn_parse_wg_config(const char *config_text);

/// Free a string returned by `plane_vpn_register_warp` or
/// `plane_vpn_parse_wg_config`. NULL is ignored.
void plane_vpn_free_string(char *ptr);

/// Start a WireGuard tunnel from a JSON-encoded WgConfig.
/// On success returns a non-NULL handle. On failure returns NULL and writes a
/// NUL-terminated Russian error message into `error_buf` (if non-NULL).
/// The callback and `ctx` are used from engine threads until the tunnel is
/// stopped and freed.
PlaneTunnel *plane_vpn_tunnel_start(const char *config_json,
                                    PlanePacketCallback callback, void *ctx,
                                    char *error_buf, size_t error_buf_len);

/// Encrypt and send one outbound IP packet. Returns 0 on success, < 0 on error.
int32_t plane_vpn_tunnel_send(PlaneTunnel *handle, const uint8_t *data,
                              size_t len);

/// Stop the tunnel and wait for its threads. Idempotent.
void plane_vpn_tunnel_stop(PlaneTunnel *handle);

/// Stop (if running) and free a tunnel handle.
void plane_vpn_tunnel_free(PlaneTunnel *handle);

/// Write a JSON snapshot of the tunnel status into `buf`.
/// Returns 0 on success, -1 on invalid arguments, or a negative value
/// `-needed` when the buffer is too small (`needed` includes the NUL byte).
int32_t plane_vpn_tunnel_status(PlaneTunnel *handle, char *buf, size_t buf_len);

/// Version string of the Rust core (static storage, do not free).
const char *plane_vpn_core_version(void);

#ifdef __cplusplus
}
#endif

#endif // PLANE_VPN_CORE_H
