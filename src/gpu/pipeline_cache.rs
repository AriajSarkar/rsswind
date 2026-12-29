//! Isolated `wgpu::PipelineCache` persistence wrapper.
//!
//! This module is the ONLY place in `rsswind` permitted to opt out of `deny(unsafe_code)`.
//! `wgpu::Device::create_pipeline_cache` is strictly gated on
//! `wgpu::Features::PIPELINE_CACHE` (Vulkan-only in `wgpu` today) and guarded by an explicit
//! adapter/driver fingerprint + CRC32 envelope header before any bytes reach the driver.

use std::fs;
use std::path::Path;

use crate::error::{Result, RsswindError};

const CACHE_MAGIC: &[u8; 8] = b"RSWPPC01";
const CACHE_VERSION: u32 = 1;
const HEADER_LEN: usize = 8 + 7 * 4;
pub(crate) const MAX_PIPELINE_CACHE_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Adapter and driver identity header bound to a persisted pipeline cache blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheFingerprint {
    pub vendor: u32,
    pub device: u32,
    pub driver: String,
    pub driver_info: String,
}

impl CacheFingerprint {
    /// Extracts the cache fingerprint from a `wgpu::AdapterInfo`.
    #[must_use]
    pub fn from_adapter_info(info: &wgpu::AdapterInfo) -> Self {
        Self {
            vendor: info.vendor,
            device: info.device,
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
        }
    }

    /// Returns a safe filename unique to the adapter vendor and device (Vulkan only).
    #[must_use]
    pub fn file_name_for_adapter(info: &wgpu::AdapterInfo) -> Option<String> {
        wgpu::util::pipeline_cache_key(info).map(|key| format!("{key}.bin"))
    }
}

/// Returns `wgpu::Features::PIPELINE_CACHE` only when the adapter advertises it (Vulkan today).
#[must_use]
pub fn device_features_for_adapter(adapter: &wgpu::Adapter) -> wgpu::Features {
    if adapter.features().contains(wgpu::Features::PIPELINE_CACHE) {
        wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    }
}

/// Encodes raw `PipelineCache::get_data()` bytes inside a fingerprinted, checksummed envelope.
///
/// # Errors
///
/// Returns [`RsswindError::Gpu`] if any string or payload length exceeds `u32::MAX`.
pub fn encode_cache_blob(fingerprint: &CacheFingerprint, payload: &[u8]) -> Result<Vec<u8>> {
    let driver_bytes = fingerprint.driver.as_bytes();
    let driver_info_bytes = fingerprint.driver_info.as_bytes();
    let driver_len = u32::try_from(driver_bytes.len()).map_err(|_| gpu_err("driver too long"))?;
    let info_len =
        u32::try_from(driver_info_bytes.len()).map_err(|_| gpu_err("driver_info too long"))?;
    let payload_len = u32::try_from(payload.len()).map_err(|_| gpu_err("payload too large"))?;

    let mut body = Vec::with_capacity(
        HEADER_LEN + driver_bytes.len() + driver_info_bytes.len() + payload.len(),
    );
    body.extend_from_slice(CACHE_MAGIC);
    body.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    body.extend_from_slice(&fingerprint.vendor.to_le_bytes());
    body.extend_from_slice(&fingerprint.device.to_le_bytes());
    body.extend_from_slice(&driver_len.to_le_bytes());
    body.extend_from_slice(&info_len.to_le_bytes());
    body.extend_from_slice(&payload_len.to_le_bytes());
    body.extend_from_slice(&[0_u8; 4]);
    body.extend_from_slice(driver_bytes);
    body.extend_from_slice(driver_info_bytes);
    body.extend_from_slice(payload);

    let checksum = crc32_ieee(body.get(HEADER_LEN..).unwrap_or(&[]));
    let mut header_crc = crc32_ieee(body.get(..HEADER_LEN - 4).unwrap_or(&[]));
    header_crc = crc32_continue(header_crc, &checksum.to_le_bytes());
    if let Some(slot) = body.get_mut(HEADER_LEN - 4..HEADER_LEN) {
        slot.copy_from_slice(&header_crc.to_le_bytes());
    }
    Ok(body)
}

/// Validates envelope header, adapter/driver fingerprint, lengths, and CRC32 checksum.
///
/// # Errors
///
/// Returns [`RsswindError::Gpu`] on malformed, truncated, corrupted, or mismatched cache data.
pub fn decode_cache_blob(bytes: &[u8], expected: &CacheFingerprint) -> Result<Vec<u8>> {
    if bytes.len() < HEADER_LEN {
        return Err(gpu_err("pipeline cache header truncated"));
    }
    if bytes.get(..8) != Some(CACHE_MAGIC.as_slice()) {
        return Err(gpu_err("pipeline cache magic mismatch"));
    }
    let version = read_u32_le(bytes, 8)?;
    if version != CACHE_VERSION {
        return Err(gpu_err("pipeline cache format version mismatch"));
    }
    let vendor = read_u32_le(bytes, 12)?;
    let device = read_u32_le(bytes, 16)?;
    let driver_len =
        usize::try_from(read_u32_le(bytes, 20)?).map_err(|_| gpu_err("bad driver len"))?;
    let info_len = usize::try_from(read_u32_le(bytes, 24)?).map_err(|_| gpu_err("bad info len"))?;
    let payload_len =
        usize::try_from(read_u32_le(bytes, 28)?).map_err(|_| gpu_err("bad payload len"))?;
    let stored_crc = read_u32_le(bytes, 32)?;

    let body_len = driver_len
        .checked_add(info_len)
        .and_then(|n| n.checked_add(payload_len))
        .ok_or_else(|| gpu_err("pipeline cache size overflow"))?;
    let total_len = HEADER_LEN
        .checked_add(body_len)
        .ok_or_else(|| gpu_err("pipeline cache size overflow"))?;
    if bytes.len() != total_len {
        return Err(gpu_err("pipeline cache length mismatch"));
    }

    let body_crc = crc32_ieee(bytes.get(HEADER_LEN..).unwrap_or(&[]));
    let mut computed_crc = crc32_ieee(bytes.get(..HEADER_LEN - 4).unwrap_or(&[]));
    computed_crc = crc32_continue(computed_crc, &body_crc.to_le_bytes());
    if stored_crc != computed_crc {
        return Err(gpu_err("pipeline cache checksum mismatch"));
    }

    let driver_end = HEADER_LEN + driver_len;
    let info_end = driver_end + info_len;
    let driver = bytes.get(HEADER_LEN..driver_end).ok_or_else(|| gpu_err("truncated driver"))?;
    let driver_info = bytes.get(driver_end..info_end).ok_or_else(|| gpu_err("truncated info"))?;
    if vendor != expected.vendor
        || device != expected.device
        || driver != expected.driver.as_bytes()
        || driver_info != expected.driver_info.as_bytes()
    {
        return Err(gpu_err("pipeline cache adapter/driver fingerprint mismatch"));
    }

    let payload = bytes.get(info_end..).ok_or_else(|| gpu_err("truncated payload"))?;
    Ok(payload.to_vec())
}

/// Loads a validated `wgpu::PipelineCache` if supported by both adapter and device.
///
/// Missing, corrupt, or stale cache files gracefully fall back to a fresh empty cache.
#[must_use]
pub fn load_pipeline_cache(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    path: Option<&Path>,
) -> Option<wgpu::PipelineCache> {
    if !adapter.features().contains(wgpu::Features::PIPELINE_CACHE)
        || !device.features().contains(wgpu::Features::PIPELINE_CACHE)
    {
        return None;
    }

    let fingerprint = CacheFingerprint::from_adapter_info(&adapter.get_info());
    let validated_bytes = path
        .and_then(read_bounded_cache_file)
        .and_then(|raw| decode_cache_blob(&raw, &fingerprint).ok());

    Some(create_wgpu_pipeline_cache(device, validated_bytes.as_deref()))
}

fn read_bounded_cache_file(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PIPELINE_CACHE_FILE_BYTES {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut out = Vec::new();
    file.take(MAX_PIPELINE_CACHE_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut out)
        .ok()?;
    (out.len() as u64 <= MAX_PIPELINE_CACHE_FILE_BYTES).then_some(out)
}

/// Persists `cache.get_data()` atomically via a temporary sibling file and rename.
///
/// # Errors
///
/// Returns [`RsswindError::Gpu`] if encoding, directory creation, writing, or renaming fails.
pub fn save_pipeline_cache(
    cache: &wgpu::PipelineCache,
    adapter_info: &wgpu::AdapterInfo,
    path: &Path,
) -> Result<()> {
    let Some(raw) = cache.get_data() else {
        return Ok(());
    };
    if raw.is_empty() {
        return Ok(());
    }

    let fingerprint = CacheFingerprint::from_adapter_info(adapter_info);
    let encoded = encode_cache_blob(&fingerprint, &raw)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| gpu_err(&format!("cache mkdir failed: {err}")))?;
    }

    let tmp_path = path.with_extension(format!("bin.{}.tmp", std::process::id()));
    fs::write(&tmp_path, &encoded).map_err(|err| gpu_err(&format!("cache write failed: {err}")))?;
    replace_file(&tmp_path, path)
}

pub(crate) fn replace_file(tmp_path: &Path, dst_path: &Path) -> Result<()> {
    #[cfg(not(windows))]
    {
        fs::rename(tmp_path, dst_path)
            .map_err(|err| gpu_err(&format!("cache rename failed: {err}")))
    }
    #[cfg(windows)]
    {
        match fs::rename(tmp_path, dst_path) {
            Ok(()) => Ok(()),
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                if let Err(rm_err) = fs::remove_file(dst_path)
                    && rm_err.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(gpu_err(&format!("cache remove failed: {rm_err}")));
                }
                fs::rename(tmp_path, dst_path)
                    .map_err(|err| gpu_err(&format!("cache rename failed: {err}")))
            }
            Err(err) => Err(gpu_err(&format!("cache rename failed: {err}"))),
        }
    }
}

#[allow(unsafe_code)]
fn create_wgpu_pipeline_cache(
    device: &wgpu::Device,
    validated_data: Option<&[u8]>,
) -> wgpu::PipelineCache {
    let desc = wgpu::PipelineCacheDescriptor {
        label: Some("rsswind-pipeline-cache"),
        data: validated_data,
        fallback: true,
    };
    // SAFETY: Caller verified `device.features().contains(wgpu::Features::PIPELINE_CACHE)`.
    // When `validated_data` is `Some`, bytes were validated against magic, format version,
    // exact adapter vendor/device/driver/driver_info fingerprint, exact length, and CRC32
    // checksum over the envelope produced exclusively by `PipelineCache::get_data()`.
    // `fallback: true` guarantees graceful empty-cache recovery if the driver rejects it.
    unsafe { device.create_pipeline_cache(&desc) }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32> {
    let slice = bytes.get(offset..offset + 4).ok_or_else(|| gpu_err("header slice OOB"))?;
    let array: [u8; 4] = slice.try_into().map_err(|_| gpu_err("invalid u32 header field"))?;
    Ok(u32::from_le_bytes(array))
}

fn crc32_ieee(data: &[u8]) -> u32 {
    crc32_continue(0, data)
}

fn crc32_continue(seed: u32, data: &[u8]) -> u32 {
    let mut crc = !seed;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0_u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn gpu_err(message: &str) -> RsswindError {
    RsswindError::Gpu {
        message: message.to_owned(),
    }
}
