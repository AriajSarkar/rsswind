//! Platform GPU backend preferences, adapter selection, pipeline caching, and `vello_gpu` renderer.

pub mod adapter;
#[cfg(feature = "gpu")]
mod backdrop_replace_gpu;
#[cfg(feature = "gpu")]
mod backdrop_scratch;
#[cfg(feature = "gpu")]
mod blend_gpu;
#[cfg(feature = "gpu")]
mod blur_gpu;
#[cfg(feature = "gpu")]
mod blur_wgsl;
#[cfg(feature = "gpu")]
mod color_filter_gpu;
#[cfg(feature = "gpu")]
mod color_filter_wgsl;
#[cfg(feature = "gpu")]
mod display_list_gpu;
#[cfg(feature = "gpu")]
mod display_list_gpu_backdrop;
#[cfg(feature = "gpu")]
mod display_list_gpu_backdrop_pass;
#[cfg(feature = "gpu")]
mod display_list_gpu_bg;
#[cfg(feature = "gpu")]
mod display_list_gpu_bg_tile;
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
mod display_list_gpu_text_deco;
#[cfg(feature = "gpu")]
mod image_cache;
#[cfg(feature = "gpu")]
mod luminance_mask_gpu;
#[cfg(feature = "gpu")]
mod mask_geom_gpu;
mod pci_power;
#[cfg(feature = "gpu")]
mod perspective_gpu;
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
mod pooled_wrap;
mod preference;
#[cfg(feature = "gpu")]
pub mod readback;
#[cfg(feature = "gpu")]
pub mod renderer;
#[cfg(feature = "gpu")]
mod renderer_lifecycle;
#[cfg(feature = "gpu")]
mod rt_pool;
#[cfg(feature = "gpu")]
mod subpixel_cache;
#[cfg(feature = "gpu")]
mod subpixel_gpu;
#[cfg(feature = "gpu")]
mod subpixel_pass;
#[cfg(feature = "gpu")]
mod text_cache;

#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/effects.rs"]
mod tests_effects;
#[cfg(test)]
#[path = "test/parity.rs"]
mod tests_parity;
#[cfg(all(test, feature = "gpu", target_os = "linux"))]
pub(crate) use self::tests_parity::gpu_test_lock;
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
#[path = "test/phase9_budgets.rs"]
mod tests_phase9_budgets;
#[cfg(test)]
#[path = "test/phase9_leak.rs"]
mod tests_phase9_leak;
#[cfg(test)]
#[path = "test/phase9_parity.rs"]
mod tests_phase9_parity;
#[cfg(test)]
#[path = "test/power.rs"]
mod tests_power;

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
pub use self::pci_power::{
    recommended_icd_hint, recommended_icd_hint_for_vendors, recommended_icd_hint_in,
};
#[cfg(feature = "gpu")]
pub use self::pipeline_cache::{
    CacheFingerprint, decode_cache_blob, device_features_for_adapter, encode_cache_blob,
    load_pipeline_cache, save_pipeline_cache,
};
pub use self::preference::{GpuBackend, GpuBackendPreference, GpuPowerPreference};
#[cfg(feature = "gpu")]
pub use self::preference::{probe_wgpu_backends, supported_wgpu_backends};
#[cfg(feature = "gpu")]
pub use self::readback::{
    RenderPath, SceneRenderOutput, encode_boxes_scene, render_scene_gpu_or_cpu,
};
#[cfg(feature = "gpu")]
pub use self::renderer::GpuRenderer;
