//! Direct GPU adapter ranking, software-renderer detection, and `wgpu` acquisition.

#[cfg(feature = "gpu")]
use super::pci_power::is_pci_gpu_active;
pub use super::pci_power::{kind_rank_for_power, rank_candidates, rank_candidates_with_active};
use super::{GpuBackend, GpuBackendPreference, GpuPowerPreference};
#[cfg(feature = "gpu")]
use crate::error::{Result, RsswindError};

/// Hardware vs software classification for a discovered graphics adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdapterKind {
    /// Dedicated discrete GPU.
    HardwareDiscrete,
    /// Integrated GPU sharing system memory.
    HardwareIntegrated,
    /// Software rasterizer on CPU (e.g. `lavapipe`, `llvmpipe`, `WARP`, `SwiftShader`).
    SoftwareCpu,
    /// Adapter type could not be determined from driver metadata.
    Unknown,
}

/// Platform-agnostic adapter descriptor used for deterministic preference ranking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterCandidate {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub driver: String,
    pub driver_info: String,
    pub backend: GpuBackend,
    pub kind: AdapterKind,
}

/// Metadata returned for the selected adapter, including CPU-parity guidance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedAdapterInfo {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub driver: String,
    pub driver_info: String,
    pub backend: GpuBackend,
    pub kind: AdapterKind,
    /// `true` when the adapter is a software CPU rasterizer (suggests `vello_cpu` parity/fallback).
    pub recommend_cpu_parity: bool,
}

impl From<AdapterCandidate> for SelectedAdapterInfo {
    fn from(candidate: AdapterCandidate) -> Self {
        let recommend_cpu_parity = candidate.kind == AdapterKind::SoftwareCpu;
        Self {
            name: candidate.name,
            vendor: candidate.vendor,
            device: candidate.device,
            driver: candidate.driver,
            driver_info: candidate.driver_info,
            backend: candidate.backend,
            kind: candidate.kind,
            recommend_cpu_parity,
        }
    }
}

/// Converts a [`GpuBackend`] into the corresponding `wgpu::Backends` bitflags.
#[cfg(feature = "gpu")]
#[must_use]
pub const fn to_wgpu_backends(backend: GpuBackend) -> wgpu::Backends {
    match backend {
        GpuBackend::Vulkan => wgpu::Backends::VULKAN,
        GpuBackend::Metal => wgpu::Backends::METAL,
        GpuBackend::Dx12 => wgpu::Backends::DX12,
        GpuBackend::CpuFallback => wgpu::Backends::empty(),
    }
}

pub(super) fn push_unique(list: &mut Vec<GpuBackend>, candidate: GpuBackend) {
    if !list.contains(&candidate) {
        list.push(candidate);
    }
}

/// Returns the default direct-GPU backend preference for the given OS name (`std::env::consts::OS`).
#[must_use]
pub fn default_preference_for_os(os: &str) -> GpuBackendPreference {
    match os {
        "macos" => GpuBackendPreference {
            primary: GpuBackend::Metal,
            fallback: GpuBackend::CpuFallback,
            allow_cpu_fallback: true,
            power_preference: GpuPowerPreference::LowPower,
        },
        "windows" => GpuBackendPreference {
            primary: GpuBackend::Vulkan,
            fallback: GpuBackend::Dx12,
            allow_cpu_fallback: true,
            power_preference: GpuPowerPreference::LowPower,
        },
        _ => GpuBackendPreference {
            primary: GpuBackend::Vulkan,
            fallback: GpuBackend::CpuFallback,
            allow_cpu_fallback: true,
            power_preference: GpuPowerPreference::LowPower,
        },
    }
}

/// Detects common CPU/software Vulkan and DX12 rasterizers from adapter metadata.
#[must_use]
pub fn is_software_adapter_name(name: &str, driver: &str, driver_info: &str) -> bool {
    const MARKERS: [&str; 6] =
        ["lavapipe", "llvmpipe", "swiftshader", "warp", "microsoft basic render", "software"];
    [name, driver, driver_info].into_iter().any(|field| {
        let lower = field.to_ascii_lowercase();
        MARKERS.iter().any(|marker| lower.contains(marker))
    })
}

/// Classifies an adapter using `wgpu`'s device kind plus software driver markers.
#[must_use]
pub fn classify_adapter(
    name: &str,
    driver: &str,
    driver_info: &str,
    is_cpu_device_type: bool,
    is_discrete: bool,
    is_integrated: bool,
) -> AdapterKind {
    if is_cpu_device_type || is_software_adapter_name(name, driver, driver_info) {
        AdapterKind::SoftwareCpu
    } else if is_discrete {
        AdapterKind::HardwareDiscrete
    } else if is_integrated {
        AdapterKind::HardwareIntegrated
    } else {
        AdapterKind::Unknown
    }
}

/// Acquired `wgpu` instance, adapter, and classified metadata.
#[cfg(feature = "gpu")]
#[derive(Debug)]
pub struct AcquiredAdapter {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub info: SelectedAdapterInfo,
    pub raw_info: wgpu::AdapterInfo,
}

/// Creates a headless `wgpu::Instance` configured for the backends listed in `preference`.
#[cfg(feature = "gpu")]
#[must_use]
pub fn create_instance(preference: GpuBackendPreference) -> wgpu::Instance {
    let mut backends = wgpu::Backends::empty();
    for backend in preference.ordered_candidates() {
        backends |= to_wgpu_backends(backend);
    }
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    wgpu::Instance::new(desc)
}

/// Converts a `wgpu::AdapterInfo` into an [`AdapterCandidate`] for recognized backends.
#[cfg(feature = "gpu")]
#[must_use]
pub fn candidate_from_wgpu_info(info: &wgpu::AdapterInfo) -> Option<AdapterCandidate> {
    let backend = match info.backend {
        wgpu::Backend::Vulkan => GpuBackend::Vulkan,
        wgpu::Backend::Metal => GpuBackend::Metal,
        wgpu::Backend::Dx12 => GpuBackend::Dx12,
        _ => return None,
    };
    let kind = classify_adapter(
        &info.name,
        &info.driver,
        &info.driver_info,
        info.device_type == wgpu::DeviceType::Cpu,
        info.device_type == wgpu::DeviceType::DiscreteGpu,
        info.device_type == wgpu::DeviceType::IntegratedGpu,
    );
    Some(AdapterCandidate {
        name: info.name.clone(),
        vendor: info.vendor,
        device: info.device,
        driver: info.driver.clone(),
        driver_info: info.driver_info.clone(),
        backend,
        kind,
    })
}

/// Selects the best available adapter on an existing `wgpu::Instance`.
///
/// # Errors
///
/// Returns [`RsswindError::Gpu`] when no backend in `preference` exposes a compatible adapter.
#[cfg(feature = "gpu")]
pub async fn acquire_adapter_on(
    instance: &wgpu::Instance,
    preference: GpuBackendPreference,
    compatible_surface: Option<&wgpu::Surface<'_>>,
) -> Result<AcquiredAdapter> {
    let ordered = preference.ordered_candidates();
    let has_gpu_backend = ordered.iter().any(|b| !to_wgpu_backends(*b).is_empty());
    if !has_gpu_backend {
        return Err(RsswindError::Gpu {
            message: "no GPU backends enabled in preference".to_owned(),
        });
    }

    let mut adapters = Vec::new();
    let mut candidates = Vec::new();
    // Enumerate backends in priority order and stop once one yields compatible adapters so unused
    // secondary backends (e.g. DX12 when Vulkan already matches) are never initialized.
    for backend in ordered {
        let mask = to_wgpu_backends(backend);
        if mask.is_empty() {
            continue;
        }
        for adapter in instance.enumerate_adapters(mask).await {
            if let Some(surface) = compatible_surface
                && !adapter.is_surface_supported(surface)
            {
                continue;
            }
            let raw_info = adapter.get_info();
            if let Some(candidate) = candidate_from_wgpu_info(&raw_info) {
                adapters.push((adapter, raw_info));
                candidates.push(candidate);
            }
        }
        if !candidates.is_empty() {
            break;
        }
    }

    let discrete_active: Vec<bool> = if preference.power_preference == GpuPowerPreference::Auto {
        candidates
            .iter()
            .zip(adapters.iter())
            .map(|(cand, (_, raw))| {
                cand.kind == AdapterKind::HardwareDiscrete
                    && is_pci_gpu_active(cand.vendor, cand.device, &raw.device_pci_bus_id)
            })
            .collect()
    } else {
        Vec::new()
    };

    let best_idx = rank_candidates_with_active(&candidates, preference, &discrete_active)
        .ok_or_else(|| RsswindError::Gpu {
            message: "no compatible GPU adapter found".to_owned(),
        })?;
    let (adapter, raw_info) = adapters.swap_remove(best_idx);
    let info = SelectedAdapterInfo::from(candidates.swap_remove(best_idx));
    Ok(AcquiredAdapter {
        instance: instance.clone(),
        adapter,
        info,
        raw_info,
    })
}

/// Selects the best available headless adapter matching `preference`.
///
/// # Errors
///
/// Returns [`RsswindError::Gpu`] when no matching adapter is present.
#[cfg(feature = "gpu")]
pub async fn acquire_adapter(preference: GpuBackendPreference) -> Result<AcquiredAdapter> {
    let instance = create_instance(preference);
    acquire_adapter_on(&instance, preference, None).await
}

/// Blocking wrapper around [`acquire_adapter`] using `pollster`.
///
/// # Errors
///
/// Returns [`RsswindError::Gpu`] when no matching adapter is present.
#[cfg(feature = "gpu")]
pub fn acquire_adapter_blocking(preference: GpuBackendPreference) -> Result<AcquiredAdapter> {
    pollster::block_on(acquire_adapter(preference))
}
