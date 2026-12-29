//! Byte- and count-bounded GPU texture cache for [`RgbaImage`] bitmaps and icons.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{ImageQuality, ImageSampler};
use vello_gpu::{Image, ImageSource, Scene, TextureBindings, TextureId, TextureRegion};

use super::display_list_gpu_helpers::{has_radius, rounded_path, to_kurbo_rect};
use super::display_list_gpu_text::with_clip;
use crate::ir::{CornerRadii, ObjectFit, Rect, RgbaImage};
use crate::paint::resolve_object_fit_pos;

pub(crate) const MAX_IMAGE_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_IMAGE_CACHE_ENTRIES: usize = 256;
pub(crate) const IMAGE_IDLE_EVICT_FRAMES: u64 = 600;

/// Cached GPU texture uploaded for an [`RgbaImage`] icon or bitmap.
struct CachedTexture {
    id: TextureId,
    view: wgpu::TextureView,
    _texture: wgpu::Texture,
    owner: Weak<RgbaImage>,
    bytes: usize,
    last_frame: u64,
}

/// Byte- and count-bounded cache of uploaded `Rgba8Unorm` textures keyed by `Arc` address.
#[derive(Default)]
pub(crate) struct GpuImageCache {
    next_id: u64,
    total_bytes: usize,
    evicted_since_reset: bool,
    entries: HashMap<usize, CachedTexture>,
    premul_scratch: Vec<u8>,
}

impl GpuImageCache {
    /// Returns `true` if any texture was evicted since the last call, signaling binding rebuild.
    pub(crate) const fn take_evicted(&mut self) -> bool {
        let evicted = self.evicted_since_reset;
        self.evicted_since_reset = false;
        evicted
    }

    /// Drops dead `Weak` owners and textures unused for at least `idle_frames` frames.
    pub(crate) fn evict_idle(&mut self, frame_gen: u64, idle_frames: u64) {
        let before = self.entries.len();
        let mut freed = 0usize;
        self.entries.retain(|_, v| {
            let dead = v.owner.strong_count() == 0 && v.last_frame < frame_gen;
            let stale = frame_gen.saturating_sub(v.last_frame) >= idle_frames;
            if dead || stale {
                freed = freed.saturating_add(v.bytes);
                false
            } else {
                true
            }
        });
        if self.entries.len() < before {
            self.total_bytes = self.total_bytes.saturating_sub(freed);
            self.evicted_since_reset = true;
        }
        if self.premul_scratch.capacity() > 64 * 1024 {
            self.premul_scratch.clear();
            self.premul_scratch.shrink_to_fit();
        }
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> (usize, usize) {
        (self.entries.len(), self.total_bytes)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bind_or_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: &Arc<RgbaImage>,
        frame_gen: u64,
        bindings: &mut TextureBindings,
        bound_ids: &mut HashSet<TextureId>,
    ) -> Option<TextureId> {
        if image.width == 0 || image.height == 0 {
            return None;
        }
        let expected = usize::try_from(image.width)
            .ok()?
            .checked_mul(usize::try_from(image.height).ok()?)?
            .checked_mul(4)?;
        if image.rgba.len() < expected || expected > MAX_IMAGE_CACHE_BYTES {
            return None;
        }
        let key = Arc::as_ptr(image) as usize;
        if let Some(existing) = self.entries.get_mut(&key)
            && existing.owner.strong_count() > 0
            && existing.owner.as_ptr() == Arc::as_ptr(image)
        {
            existing.last_frame = frame_gen;
            if bound_ids.insert(existing.id) {
                bindings.insert(existing.id, existing.view.clone());
            }
            return Some(existing.id);
        }
        self.evict_for_budget(expected, frame_gen);
        if self.total_bytes.saturating_add(expected) > MAX_IMAGE_CACHE_BYTES {
            return None;
        }

        premultiply_rgba_into(&image.rgba[..expected], &mut self.premul_scratch);
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rsswind-ui-image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.premul_scratch,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 4),
                rows_per_image: Some(image.height),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.next_id = self.next_id.saturating_add(1);
        let id = TextureId(self.next_id);
        bindings.insert(id, view.clone());
        bound_ids.insert(id);
        if let Some(prev) = self.entries.insert(
            key,
            CachedTexture {
                id,
                view,
                _texture: texture,
                owner: Arc::downgrade(image),
                bytes: expected,
                last_frame: frame_gen,
            },
        ) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.bytes);
            self.evicted_since_reset = true;
        }
        self.total_bytes = self.total_bytes.saturating_add(expected);
        Some(id)
    }

    fn evict_for_budget(&mut self, incoming_bytes: usize, frame_gen: u64) {
        let before = self.entries.len();
        let mut freed = 0usize;
        self.entries.retain(|_, v| {
            let keep = v.owner.strong_count() > 0 || v.last_frame == frame_gen;
            if !keep {
                freed = freed.saturating_add(v.bytes);
            }
            keep
        });
        if self.entries.len() < before {
            self.total_bytes = self.total_bytes.saturating_sub(freed);
            self.evicted_since_reset = true;
        }
        while (self.total_bytes.saturating_add(incoming_bytes) > MAX_IMAGE_CACHE_BYTES
            || self.entries.len() >= MAX_IMAGE_CACHE_ENTRIES)
            && !self.entries.is_empty()
        {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, v)| v.last_frame < frame_gen)
                .min_by_key(|(_, v)| v.last_frame)
                .map(|(k, _)| *k);
            let Some(victim) = oldest else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
                self.evicted_since_reset = true;
            }
        }
    }
}

fn premultiply_rgba_into(rgba: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(rgba.len());
    let (chunks, _) = rgba.as_chunks::<4>();
    for &[r, g, b, a] in chunks {
        let af = u16::from(a);
        let pm = |c: u8| -> u8 { u8::try_from((u16::from(c) * af + 127) / 255).unwrap_or(c) };
        out.extend_from_slice(&[pm(r), pm(g), pm(b), a]);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_image(
    scene: &mut Scene,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cache: &mut GpuImageCache,
    frame_gen: u64,
    bindings: &mut TextureBindings,
    bound_ids: &mut HashSet<TextureId>,
    rect: Rect,
    radii: CornerRadii,
    image: &Arc<RgbaImage>,
    object_fit: ObjectFit,
    object_position: [f32; 2],
    clip: Option<Rect>,
) {
    let Some(tex_id) = cache.bind_or_upload(device, queue, image, frame_gen, bindings, bound_ids)
    else {
        return;
    };
    let (draw_rect, uv_rect) =
        resolve_object_fit_pos(rect, image.width, image.height, object_fit, object_position);
    if draw_rect.width <= 0.0 || draw_rect.height <= 0.0 {
        return;
    }
    let (iw, ih) = (f64::from(image.width), f64::from(image.height));
    let sx = f64::from(draw_rect.width) / (iw * f64::from(uv_rect[2]).max(1e-4));
    let sy = f64::from(draw_rect.height) / (ih * f64::from(uv_rect[3]).max(1e-4));
    let tx = f64::from(draw_rect.x) - f64::from(uv_rect[0]) * iw * sx;
    let ty = f64::from(draw_rect.y) - f64::from(uv_rect[1]) * ih * sy;
    with_clip(scene, clip, |s| {
        // Clip to `draw_rect` so `Extend::Pad` never smears edge texels in `ObjectFit::Contain`.
        let clip_draw =
            matches!(object_fit, ObjectFit::Contain | ObjectFit::None | ObjectFit::ScaleDown);
        if clip_draw {
            s.push_clip_rect(&to_kurbo_rect(draw_rect));
        }
        s.set_paint(Image {
            image: ImageSource::external_texture(tex_id, TextureRegion::Full, true),
            sampler: ImageSampler::new().with_quality(ImageQuality::Medium),
        });
        s.set_paint_transform(Affine::translate((tx, ty)) * Affine::scale_non_uniform(sx, sy));
        if has_radius(radii) {
            s.fill_path(&rounded_path(rect, radii));
        } else {
            s.fill_rect(&to_kurbo_rect(if clip_draw {
                draw_rect
            } else {
                rect
            }));
        }
        s.reset_paint_transform();
        if clip_draw {
            s.pop_clip();
        }
    });
}
