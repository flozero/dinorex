//! Vulkan tries every installed driver, and the one of NVIDIA takes half a second to find out
//! that the machine has no such card.

use std::fs;

/// Names of drivers that Vulkan leaves alone.
pub const SKIPPED: &str = "VK_LOADER_DRIVERS_DISABLE";

const NVIDIA: &str = "0x10de";

/// Call it before anything starts a thread.
pub fn skip_absent_drivers() {
    if std::env::var_os(SKIPPED).is_none() && !has_nvidia() {
        // SAFETY: this is the only thread.
        unsafe { std::env::set_var(SKIPPED, "*nvidia*") };
    }
}

/// True when the devices cannot be read.
fn has_nvidia() -> bool {
    let Ok(devices) = fs::read_dir("/sys/bus/pci/devices") else {
        return true;
    };
    let vendor = |path| fs::read_to_string(path).unwrap_or_default();
    devices
        .flatten()
        .any(|device| vendor(device.path().join("vendor")).trim() == NVIDIA)
}
