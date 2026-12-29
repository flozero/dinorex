#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;

#[cfg(feature = "wayland")]
pub use linux::key_from_xkb;
pub use linux::{current_platform, linux_platform};
