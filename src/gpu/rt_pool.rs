//! Pooled offscreen render-target stack (capped depth) for nested GPU layers and backdrops.
//!
//! Lazily allocates textures only up to the maximum concurrent layer depth encountered, reusing
//! them across frames with zero per-frame allocation overhead and zero OOM risk.

pub(crate) const MAX_RT_POOL_DEPTH: usize = 8;

/// One reusable offscreen color target supporting `vello_gpu` rendering, copy, and sampling.
pub(crate) struct PooledTarget {
    pub(crate) tex: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    last_used: u64,
}

impl PooledTarget {
    fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        slot: usize,
    ) -> Self {
        let (tex, view) = create_scratch_tex(
            device,
            if slot == 0 {
                "rsswind-rt-pool-0"
            } else {
                "rsswind-rt-pool-n"
            },
            width,
            height,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        Self {
            tex,
            view,
            last_used: 0,
        }
    }
}

/// Depth-capped reusable pool of offscreen render targets for nested GPU filter/backdrop passes.
pub(crate) struct RenderTargetPool {
    width: u16,
    height: u16,
    format: wgpu::TextureFormat,
    slots: Vec<PooledTarget>,
}

impl RenderTargetPool {
    pub(crate) const fn new(width: u16, height: u16, format: wgpu::TextureFormat) -> Self {
        Self {
            width,
            height,
            format,
            slots: Vec::new(),
        }
    }

    /// Returns a reusable target for `depth` (`0..MAX_RT_POOL_DEPTH`), lazily creating it if needed.
    /// Returns `None` if `depth >= MAX_RT_POOL_DEPTH`.
    pub(crate) fn ensure_slot(
        &mut self,
        device: &wgpu::Device,
        depth: usize,
        frame_gen: u64,
    ) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        if depth >= MAX_RT_POOL_DEPTH {
            return None;
        }
        while self.slots.len() <= depth {
            let slot_idx = self.slots.len();
            self.slots.push(PooledTarget::new(
                device,
                self.width,
                self.height,
                self.format,
                slot_idx,
            ));
        }
        let slot = self.slots.get_mut(depth)?;
        slot.last_used = frame_gen;
        Some((slot.tex.clone(), slot.view.clone()))
    }

    pub(crate) fn trim_idle(&mut self, frame_gen: u64, idle_frames: u64) {
        while self
            .slots
            .last()
            .is_some_and(|s| frame_gen.saturating_sub(s.last_used) >= idle_frames)
        {
            self.slots.pop();
        }
    }

    #[cfg(test)]
    pub(crate) fn scratch_bytes(&self) -> usize {
        self.slots.len() * usize::from(self.width) * usize::from(self.height) * 4
    }

    #[cfg(test)]
    pub(crate) fn allocated_len(&self) -> usize {
        self.slots.len()
    }
}

pub(super) fn gpu_err(message: &str) -> crate::error::RsswindError {
    crate::error::RsswindError::Gpu {
        message: message.to_owned(),
    }
}

pub(super) fn compute_backdrop_bounds(
    rect: crate::ir::Rect,
    xf: vello_gpu::kurbo::Affine,
    sigma: f32,
    scale: f32,
    w: u32,
    h: u32,
) -> (u32, u32, u32, u32, u32) {
    use vello_gpu::kurbo::Point;
    let (x0, y0) = (f64::from(rect.x), f64::from(rect.y));
    let (x1, y1) = (f64::from(rect.x + rect.width), f64::from(rect.y + rect.height));
    let corners = [
        xf * Point::new(x0, y0),
        xf * Point::new(x1, y0),
        xf * Point::new(x0, y1),
        xf * Point::new(x1, y1),
    ];
    let (mut lx0, mut ly0, mut lx1, mut ly1) =
        (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in corners {
        lx0 = lx0.min(p.x);
        ly0 = ly0.min(p.y);
        lx1 = lx1.max(p.x);
        ly1 = ly1.max(p.y);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pad = if sigma > 0.05 {
        (sigma * scale * 3.0).ceil().clamp(1.0, 48.0) as u32
    } else {
        0
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (
        lx0.floor().max(0.0) as u32,
        ly0.floor().max(0.0) as u32,
        lx1.ceil().clamp(0.0, f64::from(w)) as u32,
        ly1.ceil().clamp(0.0, f64::from(h)) as u32,
        pad,
    )
}

pub(super) fn copy_tex_region(
    enc: &mut wgpu::CommandEncoder,
    src: &wgpu::Texture,
    dst: &wgpu::Texture,
    [sx, sy]: [u32; 2],
    [w, h]: [u32; 2],
) {
    let aspect = wgpu::TextureAspect::All;
    enc.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: src,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: sx,
                y: sy,
                z: 0,
            },
            aspect,
        },
        wgpu::TexelCopyTextureInfo {
            texture: dst,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect,
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

pub(super) fn bucket_dim(px: u32, max_dim: u16) -> u16 {
    let aligned = px.max(1).div_ceil(64).saturating_mul(64);
    u16::try_from(aligned).unwrap_or(max_dim).min(max_dim).max(1)
}

pub(crate) fn create_scratch_tex(
    device: &wgpu::Device,
    label: &str,
    width: u16,
    height: u16,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: u32::from(width),
            height: u32::from(height),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}
