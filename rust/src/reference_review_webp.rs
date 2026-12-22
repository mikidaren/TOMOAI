//! Static opaque WebP for trusted local reference observation only.
//! The caller binds original bytes/hash/media type; no transcode or provider egress.
use crate::types::{ErrorCode, Fault, Result};
use std::io::Cursor;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_SIDE: usize = 4096;
const MAX_PIXELS: usize = 8_000_000;
fn bad(m: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, m)
}
fn unsupported(m: &'static str) -> Fault {
    Fault::new(ErrorCode::Unsupported, m)
}
fn le32(b: &[u8]) -> usize {
    u32::from_le_bytes(b.try_into().expect("validated four bytes")) as usize
}
fn le24(b: &[u8]) -> usize {
    usize::from(b[0]) | (usize::from(b[1]) << 8) | (usize::from(b[2]) << 16)
}
fn bounded_size(w: usize, h: usize) -> Result<usize> {
    w.checked_mul(h)
        .filter(|n| w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && *n <= MAX_PIXELS)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| {
            Fault::new(
                ErrorCode::LimitExceeded,
                "WebP dimensions exceed local review budget",
            )
        })
}
fn image_header(tag: &[u8], c: &[u8]) -> Result<(usize, usize)> {
    let (w, h) = if tag == b"VP8 " {
        if c.len() < 10 || c[0] & 1 != 0 || &c[3..6] != b"\x9d\x01\x2a" {
            return Err(bad("invalid WebP VP8 keyframe header"));
        }
        (
            usize::from(u16::from_le_bytes([c[6], c[7]]) & 0x3fff),
            usize::from(u16::from_le_bytes([c[8], c[9]]) & 0x3fff),
        )
    } else {
        if c.len() < 5 || c[0] != 0x2f {
            return Err(bad("invalid WebP VP8L header"));
        }
        let n = le32(&c[1..5]);
        if n >> 28 != 0 {
            return Err(unsupported(
                "alpha or nonzero-version lossless WebP not admitted",
            ));
        }
        ((n & 0x3fff) + 1, ((n >> 14) & 0x3fff) + 1)
    };
    bounded_size(w, h)?;
    Ok((w, h))
}
fn riff_dimensions(raw: &[u8]) -> Result<(usize, usize)> {
    if raw.len() < 20
        || raw.len() > MAX_BYTES
        || &raw[..4] != b"RIFF"
        || &raw[8..12] != b"WEBP"
        || le32(&raw[4..8]).checked_add(8) != Some(raw.len())
    {
        return Err(bad("WebP RIFF length/signature mismatch"));
    }
    let mut index = 12usize;
    let mut canvas = None;
    let mut image = None;
    let mut flags = 0u8;
    let mut seen = 0u8;
    while index < raw.len() {
        if raw.len() - index < 8 {
            return Err(bad("truncated WebP chunk header"));
        }
        let tag = &raw[index..index + 4];
        let len = le32(&raw[index + 4..index + 8]);
        let start = index + 8;
        let end = start
            .checked_add(len)
            .filter(|n| *n <= raw.len())
            .ok_or_else(|| bad("truncated WebP chunk"))?;
        let next = end
            .checked_add(len % 2)
            .filter(|n| *n <= raw.len())
            .ok_or_else(|| bad("missing WebP chunk padding"))?;
        if len % 2 != 0 && raw[end] != 0 {
            return Err(bad("nonzero WebP padding"));
        }
        let c = &raw[start..end];
        match tag {
            b"VP8X" => {
                if index != 12 || len != 10 || c[1..4] != [0, 0, 0] {
                    return Err(bad("invalid WebP extended header"));
                }
                flags = c[0];
                if flags & 0xd3 != 0 {
                    return Err(unsupported(
                        "animated, alpha or reserved WebP extended flags not admitted",
                    ));
                }
                let wh = (le24(&c[4..7]) + 1, le24(&c[7..10]) + 1);
                bounded_size(wh.0, wh.1)?;
                canvas = Some(wh);
            }
            b"VP8 " | b"VP8L" => {
                if image.is_some() {
                    return Err(bad("duplicate WebP image chunk"));
                }
                if index != 12 && canvas.is_none() {
                    return Err(bad("noncanonical simple WebP container"));
                }
                image = Some(image_header(tag, c)?);
            }
            b"ICCP" | b"EXIF" | b"XMP " => {
                let bit = match tag {
                    b"ICCP" => 0x20,
                    b"EXIF" => 0x08,
                    _ => 0x04,
                };
                if canvas.is_none() || flags & bit == 0 || seen & bit != 0 {
                    return Err(bad("unexpected or duplicate WebP metadata"));
                }
                seen |= bit;
            }
            b"ANIM" | b"ANMF" | b"ALPH" => {
                return Err(unsupported("animated or alpha WebP not admitted"))
            }
            _ => {
                return Err(unsupported(
                    "unknown WebP chunk outside local review profile",
                ))
            }
        }
        index = next;
    }
    let wh = image.ok_or_else(|| bad("missing WebP image chunk"))?;
    if canvas.is_some_and(|x| x != wh) || seen != flags {
        return Err(bad("WebP canvas or metadata claims disagree"));
    }
    Ok(wh)
}
pub(super) fn decoded_webp(raw: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    let (w, h) = riff_dimensions(raw)?;
    let size = bounded_size(w, h)?;
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(raw))
        .map_err(|_| bad("cannot decode static WebP header"))?;
    decoder.set_memory_limit(96 * 1024 * 1024);
    if decoder.dimensions() != (w as u32, h as u32)
        || decoder.has_alpha()
        || decoder.is_animated()
        || decoder.output_buffer_size() != Some(size)
    {
        return Err(bad(
            "WebP decoder header differs from bounded opaque profile",
        ));
    }
    let mut rgb = vec![0; size];
    decoder
        .read_image(&mut rgb)
        .map_err(|_| bad("invalid WebP pixel data"))?;
    Ok((w, h, rgb))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn small() -> Vec<u8> {
        let mut out = Vec::new();
        let rgb = vec![125u8; 16 * 12 * 3];
        image_webp::WebPEncoder::new(&mut out)
            .encode(&rgb, 16, 12, image_webp::ColorType::Rgb8)
            .unwrap();
        out
    }
    #[test]
    fn true_encoded_opaque_webp_and_bounded_malformed_refusals() {
        let raw = small();
        let (w, h, p) = decoded_webp(&raw).unwrap();
        assert_eq!((w, h), (16, 12));
        assert_eq!(p, vec![125; 16 * 12 * 3]);
        assert!(decoded_webp(&raw[..raw.len() - 1]).is_err());
        let mut extra = raw.clone();
        extra.push(0);
        assert!(decoded_webp(&extra).is_err());
        let mut duplicate = raw.clone();
        duplicate.extend_from_slice(&raw[12..]);
        let n = (duplicate.len() - 8) as u32;
        duplicate[4..8].copy_from_slice(&n.to_le_bytes());
        assert!(decoded_webp(&duplicate).is_err());
        let mut alpha = raw.clone();
        let n = le32(&alpha[21..25]);
        alpha[21..25].copy_from_slice(&((n as u32) | (1 << 28)).to_le_bytes());
        assert!(decoded_webp(&alpha).is_err());
    }
    #[test]
    #[ignore = "operator-provided local official photo only, no distributed image bytes"]
    fn actual_public_webp_pinned_original_decode() {
        let p = std::env::var_os("TOMOAI_REFERENCE_WEBP_LOCAL").expect("local original path");
        let raw = std::fs::read(p).unwrap();
        assert_eq!(
            crate::agent_loop::hash(&raw),
            "174eaa7b81c63814f091569ff5d072ff15f190389f63c6262651b52adbba040c"
        );
        let (w, h, rgb) = decoded_webp(&raw).unwrap();
        assert_eq!((w, h, rgb.len()), (1440, 960, 1440 * 960 * 3));
    }
}
