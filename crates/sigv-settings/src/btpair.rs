//! Interactive BlueZ pairing bridge for `sigv-settings`.
//!
//! Backed by the native `org.bluez.Agent1` D-Bus implementation in `sigv_sys::bluez`
//! (zero `stdbuf` / `bluetoothctl` stdout scraping).

pub use sigv_sys::bluez::{BtPairPrompt, run_pairing_session};
