//! Linux PCI sysfs runtime-power inspection for hybrid GPU selection.
//!
//! Reads only tiny virtual sysfs attributes (`class`, `vendor`, `device`, `power/runtime_status`).
//! Never calls NVML, opens `/dev/nvidia*`, or issues ioctls that could wake a suspended dGPU.

use std::fs;
use std::path::Path;

use super::adapter::{AdapterCandidate, AdapterKind};
use super::{GpuBackendPreference, GpuPowerPreference};

const PCI_DISPLAY_CLASS_PREFIX: &str = "0x03";

/// Returns the index of the highest-ranked adapter matching `preference`.
///
/// Ranking prioritizes backend order first (e.g. Vulkan before DX12 on Windows, native Metal
/// on macOS), then the [`GpuPowerPreference`] kind order. For [`GpuPowerPreference::Auto`],
/// this pure entry point treats discrete runtime status as not-confirmed-active; use
/// [`rank_candidates_with_active`] to supply live PCI runtime-power flags.
#[must_use]
pub fn rank_candidates(
    candidates: &[AdapterCandidate],
    preference: GpuBackendPreference,
) -> Option<usize> {
    rank_candidates_with_active(candidates, preference, &[])
}

/// Pure adapter ranker applying backend order first, then [`GpuPowerPreference`] kind order.
///
/// `discrete_active[i]` indicates whether candidate `i` (when discrete) is already `active`
/// under runtime power management; it is consulted only for [`GpuPowerPreference::Auto`].
#[must_use]
pub fn rank_candidates_with_active(
    candidates: &[AdapterCandidate],
    preference: GpuBackendPreference,
    discrete_active: &[bool],
) -> Option<usize> {
    let ordered = preference.ordered_candidates();
    candidates
        .iter()
        .enumerate()
        .filter_map(|(idx, candidate)| {
            let backend_rank = ordered.iter().position(|b| *b == candidate.backend)?;
            let is_active = discrete_active.get(idx).copied().unwrap_or(false);
            let kind_rank =
                kind_rank_for_power(candidate.kind, preference.power_preference, is_active);
            Some(((backend_rank, kind_rank, idx), idx))
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, idx)| idx)
}

/// Computes the intra-backend priority rank for an [`AdapterKind`] under `power`.
#[must_use]
pub const fn kind_rank_for_power(
    kind: AdapterKind,
    power: GpuPowerPreference,
    discrete_active: bool,
) -> u8 {
    match power {
        GpuPowerPreference::LowPower => match kind {
            AdapterKind::HardwareIntegrated => 0,
            AdapterKind::HardwareDiscrete => 1,
            AdapterKind::Unknown => 2,
            AdapterKind::SoftwareCpu => 3,
        },
        GpuPowerPreference::HighPerformance => match kind {
            AdapterKind::HardwareDiscrete => 0,
            AdapterKind::HardwareIntegrated => 1,
            AdapterKind::Unknown => 2,
            AdapterKind::SoftwareCpu => 3,
        },
        GpuPowerPreference::Auto => match kind {
            AdapterKind::HardwareDiscrete if discrete_active => 0,
            AdapterKind::HardwareIntegrated => 1,
            AdapterKind::HardwareDiscrete => 2,
            AdapterKind::Unknown => 3,
            AdapterKind::SoftwareCpu => 4,
        },
    }
}

/// Returns `true` when the matching PCI display controller reports `runtime_status == "active"`.
///
/// Missing, unreadable, or non-Linux sysfs entries conservatively return `false`.
#[cfg(feature = "gpu")]
#[must_use]
pub(crate) fn is_pci_gpu_active(vendor: u32, device: u32, pci_bus_id: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        is_pci_gpu_active_in(Path::new("/sys/bus/pci/devices"), vendor, device, pci_bus_id)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (vendor, device, pci_bus_id);
        false
    }
}

/// Pure sysfs-root variant of [`is_pci_gpu_active`] suitable for deterministic unit tests.
#[cfg(any(all(feature = "gpu", target_os = "linux"), test))]
#[must_use]
pub(crate) fn is_pci_gpu_active_in(
    sysfs_root: &Path,
    vendor: u32,
    device: u32,
    pci_bus_id: &str,
) -> bool {
    let slot = pci_bus_id.trim();
    if is_safe_pci_slot(slot) {
        let status_path = sysfs_root.join(slot).join("power").join("runtime_status");
        if let Ok(status) = fs::read_to_string(status_path) {
            return status.trim() == "active";
        }
    }

    let Ok(entries) = fs::read_dir(sysfs_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !is_display_controller(&dir) {
            continue;
        }
        if read_hex_u32(&dir.join("vendor")) != Some(vendor)
            || read_hex_u32(&dir.join("device")) != Some(device)
        {
            continue;
        }
        if let Ok(status) = fs::read_to_string(dir.join("power").join("runtime_status")) {
            return status.trim() == "active";
        }
        return false;
    }
    false
}

#[cfg(any(all(feature = "gpu", target_os = "linux"), test))]
fn is_safe_pci_slot(slot: &str) -> bool {
    !slot.is_empty() && !slot.contains('/') && !slot.contains('\\') && !slot.contains("..")
}

fn is_display_controller(dir: &Path) -> bool {
    fs::read_to_string(dir.join("class"))
        .is_ok_and(|raw| raw.trim().to_ascii_lowercase().starts_with(PCI_DISPLAY_CLASS_PREFIX))
}

fn read_hex_u32(path: &Path) -> Option<u32> {
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u32::from_str_radix(hex, 16).ok()
}

/// Returns a recommended `VK_LOADER_DRIVERS_SELECT` glob for avoiding unnecessary secondary
/// Vulkan ICD loading (e.g. `nvidia_icd.json` on hybrid laptops when targeting an iGPU).
///
/// Must be applied by the launcher/parent process before startup because mutating process
/// environment variables at runtime is `unsafe` in Rust 2024. Returns `None` on non-Linux,
/// single-vendor systems, or when a discrete GPU is preferred/already `active`.
#[must_use]
pub fn recommended_icd_hint(power: GpuPowerPreference) -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    {
        recommended_icd_hint_in(Path::new("/sys/bus/pci/devices"), power)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = power;
        None
    }
}

/// Pure sysfs-root variant of [`recommended_icd_hint`].
#[must_use]
pub fn recommended_icd_hint_in(
    sysfs_root: &Path,
    power: GpuPowerPreference,
) -> Option<&'static str> {
    if power == GpuPowerPreference::HighPerformance {
        return None;
    }
    let Ok(entries) = fs::read_dir(sysfs_root) else {
        return None;
    };
    let mut vendors = Vec::new();
    let mut active_vendors = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !is_display_controller(&dir) {
            continue;
        }
        if let Some(vendor) = read_hex_u32(&dir.join("vendor")) {
            vendors.push(vendor);
            if fs::read_to_string(dir.join("power").join("runtime_status"))
                .is_ok_and(|s| s.trim() == "active")
            {
                active_vendors.push(vendor);
            }
        }
    }
    let discrete_active = if vendors.contains(&0x10de) {
        active_vendors.contains(&0x10de)
    } else {
        vendors.contains(&0x8086) && active_vendors.contains(&0x1002)
    };
    if power == GpuPowerPreference::Auto && discrete_active {
        return None;
    }
    recommended_icd_hint_for_vendors(power, &vendors)
}

/// Pure vendor-list variant of [`recommended_icd_hint`].
#[must_use]
pub fn recommended_icd_hint_for_vendors(
    power: GpuPowerPreference,
    display_vendors: &[u32],
) -> Option<&'static str> {
    if power == GpuPowerPreference::HighPerformance || display_vendors.len() < 2 {
        return None;
    }
    if !display_vendors.contains(&0x10de) {
        return None;
    }
    if display_vendors.contains(&0x8086) {
        Some("*intel*")
    } else if display_vendors.contains(&0x1002) {
        Some("*radeon*")
    } else if display_vendors.contains(&0x106b) {
        Some("*asahi*")
    } else {
        None
    }
}
