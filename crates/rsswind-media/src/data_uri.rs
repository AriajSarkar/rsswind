use crate::{MAX_IMAGE_BYTES, MAX_SVG_BYTES, MediaError};

const MAX_DATA_URI_BYTES: usize = (MAX_IMAGE_BYTES / 3) * 4 + 4096;

pub(crate) fn parse_data_uri(uri: &str) -> Result<(String, Vec<u8>), MediaError> {
    if uri.len() > MAX_DATA_URI_BYTES {
        return Err(MediaError::InputTooLarge {
            bytes: uri.len(),
            max_bytes: MAX_DATA_URI_BYTES,
        });
    }
    let Some(prefix) = uri.get(..5) else {
        return Err(MediaError::InvalidDataUri("missing `data:` prefix".to_owned()));
    };
    if !prefix.eq_ignore_ascii_case("data:") {
        return Err(MediaError::InvalidDataUri("missing `data:` prefix".to_owned()));
    }
    let rest = uri.get(5..).unwrap_or_default();
    let Some((meta, payload)) = rest.split_once(',') else {
        return Err(MediaError::InvalidDataUri("missing `,` payload separator".to_owned()));
    };

    let (mime, is_base64) = parse_meta(meta)?;
    if !mime.starts_with("image/") {
        return Err(MediaError::UnsupportedFormat(format!("unsupported data URI MIME `{mime}`")));
    }

    let max_decoded = if mime == "image/svg+xml" {
        MAX_SVG_BYTES
    } else {
        MAX_IMAGE_BYTES
    };
    let bytes = if is_base64 {
        decode_base64(payload, max_decoded)?
    } else {
        percent_decode(payload, max_decoded)?
    };
    Ok((mime, bytes))
}

fn parse_meta(meta: &str) -> Result<(String, bool), MediaError> {
    let mut parts = meta.split(';');
    let mime = parts
        .next()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .ok_or_else(|| MediaError::InvalidDataUri("missing MIME type".to_owned()))?
        .to_ascii_lowercase();

    let mut is_base64 = false;
    for param in parts {
        let trimmed = param.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_base64 {
            return Err(MediaError::InvalidDataUri(
                "`base64` must be the final metadata parameter".to_owned(),
            ));
        }
        if trimmed.eq_ignore_ascii_case("base64") {
            is_base64 = true;
        } else if !trimmed.eq_ignore_ascii_case("utf8")
            && !trimmed.to_ascii_lowercase().starts_with("charset=")
        {
            return Err(MediaError::InvalidDataUri(format!(
                "unsupported data URI parameter `{trimmed}`"
            )));
        }
    }
    Ok((mime, is_base64))
}

fn decode_base64(input: &str, max_bytes: usize) -> Result<Vec<u8>, MediaError> {
    let mut quartet = [0_u8; 4];
    let mut q_len = 0_usize;
    let mut pad_count = 0_u8;
    let mut seen_padding = false;
    let mut out = Vec::with_capacity((input.len() / 4).saturating_mul(3).min(max_bytes));

    for byte in input.bytes() {
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            continue;
        }
        let val = if byte == b'=' {
            seen_padding = true;
            pad_count = pad_count.saturating_add(1);
            if pad_count > 2 || q_len < 2 {
                return Err(MediaError::InvalidDataUri("invalid base64 padding".to_owned()));
            }
            0
        } else {
            if seen_padding {
                return Err(MediaError::InvalidDataUri(
                    "unexpected base64 data after padding".to_owned(),
                ));
            }
            decode_b64_digit(byte)?
        };

        quartet[q_len] = val;
        q_len += 1;
        if q_len == 4 {
            flush_quartet(quartet, pad_count, max_bytes, &mut out)?;
            q_len = 0;
            pad_count = 0;
        }
    }

    if q_len != 0 {
        return Err(MediaError::InvalidDataUri(
            "base64 payload length is not a multiple of 4".to_owned(),
        ));
    }
    Ok(out)
}

fn flush_quartet(
    quartet: [u8; 4],
    pad_count: u8,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<(), MediaError> {
    let produced = match pad_count {
        0 => 3,
        1 => 2,
        _ => 1,
    };
    let next_len = out.len().saturating_add(produced);
    if next_len > max_bytes {
        return Err(MediaError::InputTooLarge {
            bytes: next_len,
            max_bytes,
        });
    }
    let packed = (u32::from(quartet[0]) << 18)
        | (u32::from(quartet[1]) << 12)
        | (u32::from(quartet[2]) << 6)
        | u32::from(quartet[3]);
    out.push(u8::try_from((packed >> 16) & 0xff).unwrap_or(0));
    if produced >= 2 {
        out.push(u8::try_from((packed >> 8) & 0xff).unwrap_or(0));
    }
    if produced == 3 {
        out.push(u8::try_from(packed & 0xff).unwrap_or(0));
    }
    Ok(())
}

#[inline]
fn decode_b64_digit(byte: u8) -> Result<u8, MediaError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(MediaError::InvalidDataUri(format!("invalid base64 byte 0x{byte:02x}"))),
    }
}

fn percent_decode(input: &str, max_bytes: usize) -> Result<Vec<u8>, MediaError> {
    let raw = input.as_bytes();
    let mut out = Vec::with_capacity(raw.len().min(max_bytes));
    let mut idx = 0_usize;

    while let Some(&byte) = raw.get(idx) {
        let decoded = if byte == b'%' {
            let Some(&hi) = raw.get(idx + 1) else {
                return Err(MediaError::InvalidDataUri("truncated percent-escape".to_owned()));
            };
            let Some(&lo) = raw.get(idx + 2) else {
                return Err(MediaError::InvalidDataUri("truncated percent-escape".to_owned()));
            };
            idx += 3;
            (hex_nibble(hi)? << 4) | hex_nibble(lo)?
        } else {
            idx += 1;
            byte
        };
        let next_len = out.len().saturating_add(1);
        if next_len > max_bytes {
            return Err(MediaError::InputTooLarge {
                bytes: next_len,
                max_bytes,
            });
        }
        out.push(decoded);
    }
    Ok(out)
}

#[inline]
fn hex_nibble(byte: u8) -> Result<u8, MediaError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => {
            Err(MediaError::InvalidDataUri(format!("invalid percent-escape hex byte 0x{byte:02x}")))
        }
    }
}
