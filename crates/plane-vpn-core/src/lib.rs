//! Rust core of Plane VPN Fly.
//!
//! * [`config`] — WireGuard configuration model, key helpers and parser.
//! * [`warp`] — free Cloudflare WARP registration (no account, no payment).
//! * [`tunnel`] — WireGuard client engine on top of `nordisk-boringtun`.
//! * [`ffi`] — C ABI consumed by the iOS app and packet tunnel extension.
//! * [`util`] — time formatting helpers.

pub mod config;
pub mod ffi;
pub mod tunnel;
pub mod util;
pub mod warp;

pub use config::WgConfig;
pub use tunnel::{Tunnel, TunnelStatus};
pub use warp::{register_warp, WarpRegistration};

/// Version of the Rust core.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Quick self-check used by the CLI and tests: derives a public key from a
/// freshly generated private key and verifies it matches.
pub fn self_test() -> Result<(), String> {
    let (private, public) = config::generate_keypair();
    if config::derive_public_key(&private)? != public {
        return Err("X25519 key derivation self-test failed".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_test_passes() {
        super::self_test().unwrap();
    }
}
