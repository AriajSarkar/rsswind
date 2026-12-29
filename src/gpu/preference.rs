//! Backend preference types and `wgpu` probe helpers for `rsswind::gpu`.

use super::adapter::push_unique;
#[cfg(feature = "gpu")]
use super::adapter::to_wgpu_backends;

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
            super::default_preference_for_os("macos")
        }
        #[cfg(target_os = "windows")]
        {
            super::default_preference_for_os("windows")
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            super::default_preference_for_os("linux")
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
