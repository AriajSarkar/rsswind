//! Platform GPU backend preferences, adapter selection, pipeline caching, and `vello_gpu` renderer.

pub mod adapter;
#[cfg(feature = "gpu")]
mod backdrop_replace_gpu;
#[cfg(feature = "gpu")]
mod blend_gpu;
#[cfg(feature = "gpu")]
mod blur_gpu;
#[cfg(feature = "gpu")]
mod color_filter_gpu;
#[cfg(feature = "gpu")]
mod display_list_gpu;
#[cfg(feature = "gpu")]
mod display_list_gpu_backdrop;
#[cfg(feature = "gpu")]
mod display_list_gpu_backdrop_pass;
#[cfg(feature = "gpu")]
mod display_list_gpu_bg;
#[cfg(feature = "gpu")]
mod display_list_gpu_effects;
#[cfg(feature = "gpu")]
mod display_list_gpu_encode;
#[cfg(feature = "gpu")]
mod display_list_gpu_gradient;
#[cfg(feature = "gpu")]
mod display_list_gpu_helpers;
#[cfg(feature = "gpu")]
mod display_list_gpu_shadow;
#[cfg(feature = "gpu")]
mod display_list_gpu_stroke;
#[cfg(feature = "gpu")]
mod display_list_gpu_text;
#[cfg(feature = "gpu")]
mod image_cache;
#[cfg(feature = "gpu")]
mod luminance_mask_gpu;
mod pci_power;
#[cfg(feature = "gpu")]
pub mod pipeline_cache;
#[cfg(feature = "gpu")]
mod pooled_composite;
#[cfg(feature = "gpu")]
mod pooled_layer;
#[cfg(feature = "gpu")]
mod pooled_pass;
#[cfg(feature = "gpu")]
mod pooled_shadow;
#[cfg(feature = "gpu")]
pub mod readback;
#[cfg(feature = "gpu")]
pub mod renderer;
#[cfg(feature = "gpu")]
mod rt_pool;
#[cfg(feature = "gpu")]
mod subpixel_cache;
#[cfg(feature = "gpu")]
mod subpixel_gpu;
#[cfg(feature = "gpu")]
mod subpixel_pass;
pub use self::pci_power::{
    recommended_icd_hint, recommended_icd_hint_for_vendors, recommended_icd_hint_in,
};
#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/effects.rs"]
mod tests_effects;
#[cfg(test)]
#[path = "test/parity.rs"]
mod tests_parity;
#[cfg(test)]
#[path = "test/parity_effects.rs"]
mod tests_parity_effects;
#[cfg(test)]
#[path = "test/parity_layers.rs"]
mod tests_parity_layers;
#[cfg(test)]
#[path = "test/parity_text.rs"]
mod tests_parity_text;
#[cfg(test)]
#[path = "test/phase2b.rs"]
mod tests_phase2b;
#[cfg(test)]
#[path = "test/phase5.rs"]
mod tests_phase5;
#[cfg(test)]
#[path = "test/phase6.rs"]
mod tests_phase6;
#[cfg(test)]
#[path = "test/phase7.rs"]
mod tests_phase7;
#[cfg(test)]
#[path = "test/phase8.rs"]
mod tests_phase8;
#[cfg(test)]
#[path = "test/phase8_opacity.rs"]
mod tests_phase8_opacity;
#[cfg(test)]
#[path = "test/power.rs"]
mod tests_power;
#[cfg(feature = "gpu")]
mod text_cache;

use self::adapter::push_unique;
#[cfg(feature = "gpu")]
pub use self::adapter::{
    AcquiredAdapter, acquire_adapter, acquire_adapter_blocking, acquire_adapter_on,
    candidate_from_wgpu_info, create_instance, to_wgpu_backends,
};
pub use self::adapter::{
    AdapterCandidate, AdapterKind, SelectedAdapterInfo, classify_adapter,
    default_preference_for_os, is_software_adapter_name, rank_candidates,
    rank_candidates_with_active,
};
#[cfg(feature = "gpu")]
pub use self::pipeline_cache::{
    CacheFingerprint, decode_cache_blob, device_features_for_adapter, encode_cache_blob,
    load_pipeline_cache, save_pipeline_cache,
};
#[cfg(feature = "gpu")]
pub use self::readback::{
    RenderPath, SceneRenderOutput, encode_boxes_scene, render_scene_gpu_or_cpu,
};
#[cfg(feature = "gpu")]
pub use self::renderer::GpuRenderer;

/// Rendering backend recognized by `rsswind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBackend {
    /// Vulkan (primary on Linux and Windows).
    Vulkan,
    /// Native Apple Metal (primary on macOS).
    Metal,
    /// DirectX 12 (fallback on Windows).
    Dx12,
    /// Software CPU fallback via `vello_cpu`.
    CpuFallback,
}

/// Power-vs-performance preference when ranking hardware adapters within a backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GpuPowerPreference {
    /// Prefer integrated hardware GPUs to save battery and memory; falls back to discrete if only one exists.
    #[default]
    LowPower,
    /// Prefer discrete hardware GPUs when available.
    HighPerformance,
    /// Prefer a discrete GPU only if Linux PCI runtime power reports it is already `active`; otherwise integrated.
    Auto,
}

/// Ordered backend selection policy for renderer initialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuBackendPreference {
    /// Preferred primary backend.
    pub primary: GpuBackend,
    /// Secondary backend tried if `primary` is unavailable.
    pub fallback: GpuBackend,
    /// Whether CPU fallback via `vello_cpu` is allowed if hardware backends fail.
    pub allow_cpu_fallback: bool,
    /// Power preference used to rank hardware adapters within each backend.
    pub power_preference: GpuPowerPreference,
}

impl Default for GpuBackendPreference {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        {
            default_preference_for_os("macos")
        }
        #[cfg(target_os = "windows")]
        {
            default_preference_for_os("windows")
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            default_preference_for_os("linux")
        }
    }
}

impl GpuBackendPreference {
    /// Overrides the preferred primary backend.
    #[must_use]
    pub const fn with_primary(mut self, primary: GpuBackend) -> Self {
        self.primary = primary;
        self
    }

    /// Overrides the secondary fallback backend.
    #[must_use]
    pub const fn with_fallback(mut self, fallback: GpuBackend) -> Self {
        self.fallback = fallback;
        self
    }

    /// Controls whether [`GpuBackend::CpuFallback`] is appended as a last resort.
    #[must_use]
    pub const fn allow_cpu_fallback(mut self, allow: bool) -> Self {
        self.allow_cpu_fallback = allow;
        self
    }

    /// Overrides the hardware adapter power preference.
    #[must_use]
    pub const fn with_power_preference(mut self, power_preference: GpuPowerPreference) -> Self {
        self.power_preference = power_preference;
        self
    }

    /// Builds the default preference and applies an optional `RSSWIND_GPU` env override.
    ///
    /// Recognized values (case-insensitive): `integrated`, `low`, `discrete`, `high`, `auto`,
    /// `software`, `cpu`. Unset or unrecognized values keep the OS default (`LowPower`).
    #[must_use]
    pub fn from_env() -> Self {
        let raw = std::env::var("RSSWIND_GPU").ok();
        Self::from_env_value(raw.as_deref())
    }

    /// Pure parser variant of [`Self::from_env`] for deterministic tests.
    #[must_use]
    pub fn from_env_value(value: Option<&str>) -> Self {
        let base = Self::default();
        let Some(raw) = value else {
            return base;
        };
        match raw.trim().to_ascii_lowercase().as_str() {
            "integrated" | "low" => base.with_power_preference(GpuPowerPreference::LowPower),
            "discrete" | "high" => base.with_power_preference(GpuPowerPreference::HighPerformance),
            "auto" => base.with_power_preference(GpuPowerPreference::Auto),
            "software" | "cpu" => base
                .with_primary(GpuBackend::CpuFallback)
                .with_fallback(GpuBackend::CpuFallback)
                .allow_cpu_fallback(true),
            _ => base,
        }
    }

    /// Returns deduplicated backend candidates in preference order.
    #[must_use]
    pub fn ordered_candidates(self) -> Vec<GpuBackend> {
        let mut ordered = Vec::with_capacity(3);
        push_unique(&mut ordered, self.primary);
        push_unique(&mut ordered, self.fallback);
        if self.allow_cpu_fallback {
            push_unique(&mut ordered, GpuBackend::CpuFallback);
        }
        ordered
    }
}

/// Filters `preference` to backends compiled into `wgpu` for the current target.
#[cfg(feature = "gpu")]
#[must_use]
pub fn supported_wgpu_backends(preference: GpuBackendPreference) -> Vec<GpuBackend> {
    let compiled = wgpu::Instance::enabled_backend_features();
    preference
        .ordered_candidates()
        .into_iter()
        .filter(|backend| match backend {
            GpuBackend::CpuFallback => true,
            other => compiled.contains(to_wgpu_backends(*other)),
        })
        .collect()
}

/// Probes available `wgpu` adapters matching `preference` without touching any window surface.
#[cfg(feature = "gpu")]
pub async fn probe_wgpu_backends(preference: GpuBackendPreference) -> Vec<GpuBackend> {
    let mut found = Vec::new();
    let ordered = preference.ordered_candidates();
    let mut requested = wgpu::Backends::empty();
    for backend in &ordered {
        requested |= to_wgpu_backends(*backend);
    }

    if !requested.is_empty() {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = requested;
        let instance = wgpu::Instance::new(desc);
        for backend in &ordered {
            let mask = to_wgpu_backends(*backend);
            if mask.is_empty() {
                continue;
            }
            if !instance.enumerate_adapters(mask).await.is_empty() {
                push_unique(&mut found, *backend);
            }
        }
    }

    if preference.allow_cpu_fallback {
        push_unique(&mut found, GpuBackend::CpuFallback);
    }
    found
}
