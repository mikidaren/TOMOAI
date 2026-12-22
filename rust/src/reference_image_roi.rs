//! Original decoded photograph pixel crops, with source-bound parent and
//! derivative receipts. No enlargement, reprojection, EXIF rotation, geometry
//! inference, remote model call, or source photo redistribution.
use crate::{
    public_source_acquisition::{bounded_file, MAX_JPEG},
    request::strict_json_bounded,
    source_receipt::{
        parse_source_receipt, validate_derivation_receipt, validate_source_receipt,
        verify_supplied_bytes, AcquisitionReceipt, DerivationReceipt, Retention, SourceLocation,
        SourceReceipt,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};
const MAX_PIXELS: usize = 8_000_000;
const MAX_SIDE: usize = 4096;
pub const MAX_ROI_INPUT: usize = 16 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    expected_source_sha256: String,
    roi_id: String,
    rect_xywh: [usize; 4],
}
pub(crate) fn decoded_jpeg(raw: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    if raw.len() > MAX_JPEG || !raw.starts_with(&[0xff, 0xd8]) || !raw.ends_with(&[0xff, 0xd9]) {
        return Err(bad("bounded complete JPEG required"));
    }
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(raw));
    d.set_max_decoding_buffer_size(MAX_PIXELS * 3);
    d.read_info().map_err(|_| bad("JPEG header refused"))?;
    let i = d.info().ok_or_else(|| bad("JPEG dimensions unavailable"))?;
    let (w, h) = (usize::from(i.width), usize::from(i.height));
    if w == 0
        || h == 0
        || w > MAX_SIDE
        || h > MAX_SIDE
        || w * h > MAX_PIXELS
        || i.pixel_format != jpeg_decoder::PixelFormat::RGB24
    {
        return Err(bad("bounded RGB JPEG required"));
    }
    let rgb = d.decode().map_err(|_| bad("JPEG decoding refused"))?;
    if rgb.len() != w * h * 3 {
        return Err(bad("JPEG decoded size mismatch"));
    }
    Ok((w, h, rgb))
}
fn copy_crop(rgb: &[u8], width: usize, height: usize, rect: [usize; 4]) -> Result<Vec<u8>> {
    let [x, y, w, h] = rect;
    if !(80..=1024).contains(&w)
        || !(80..=1024).contains(&h)
        || w * h > 300_000
        || x.checked_add(w).is_none_or(|n| n > width)
        || y.checked_add(h).is_none_or(|n| n > height)
        || width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(rgb.len())
    {
        return Err(bad(
            "ROI must be entirely inside original decoded raster and within pixel budget",
        ));
    }
    let mut out = Vec::with_capacity(w * h * 3);
    for row in y..y + h {
        let offset = (row * width + x) * 3;
        out.extend_from_slice(&rgb[offset..offset + w * 3]);
    }
    Ok(out)
}
fn encode_rgb(rgb: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|_| bad("ROI PNG header"))?;
        writer
            .write_image_data(rgb)
            .map_err(|_| bad("ROI PNG lossless encode"))?;
        writer.finish().map_err(|_| bad("ROI PNG finish"))?;
    }
    Ok(out)
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .map_err(|_| bad("ROI output write refused"))
}
/// Trusted operator selects a local acquired source and a bounded original-pixel
/// rectangle. IDs are metadata, never paths. Entire parent is rehashed.
pub fn derive_acquired_image_roi(bytes: &[u8], source_dir: &Path, out: &Path) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_ROI_INPUT).map_err(|_| bad("ROI request"))?;
    if !v.is_object() {
        return Err(bad("named ROI request required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid ROI request"))?;
    if r.schema != "tomoai.acquired-image-roi/1"
        || !source_dir.is_absolute()
        || !out.is_absolute()
        || r.roi_id.is_empty()
        || r.roi_id.len() > 64
        || !r
            .roi_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(bad("ROI identity and absolute operator paths required"));
    }
    let parent = String::from_utf8(bounded_file(
        &source_dir.join("source-receipt.json"),
        256 * 1024,
    )?)
    .map_err(|_| bad("source receipt UTF-8"))?;
    let p = parse_source_receipt(&parent)?;
    let raw = bounded_file(&source_dir.join("source.bin"), MAX_JPEG)?;
    verify_supplied_bytes(&p, Some(&raw))?;
    if !matches!(&p.acquisition,AcquisitionReceipt::Bytes{media_type,sha256,..}
        if media_type=="image/jpeg" && sha256==&r.expected_source_sha256)
    {
        return Err(bad("source JPEG receipt or expected SHA mismatch"));
    }
    let acquired_utc = crate::public_source_acquisition::utc_date(std::time::SystemTime::now())?;
    if p.source_id == r.roi_id {
        return Err(bad("ROI must have distinct identity"));
    }
    let (width, height, rgb) = decoded_jpeg(&raw)?;
    let crop = copy_crop(&rgb, width, height, r.rect_xywh)?;
    let [x, y, w, h] = r.rect_xywh;
    let encoded = encode_rgb(&crop, w, h)?;
    let receipt = SourceReceipt {
        schema: "tomoai.source-receipt/1".into(),
        source_id: r.roi_id.clone(),
        publisher: p.publisher.clone(),
        title: "Local original decoded pixel ROI".into(),
        source: SourceLocation::HostLocalRef {
            reference: r.roi_id.clone(),
        },
        acquisition: AcquisitionReceipt::Bytes {
            acquired_utc,
            media_type: "image/png".into(),
            bytes: encoded.len() as u64,
            sha256: sha(&encoded),
            retention: Retention::AvailableForLocalRecheck,
        },
        rights: p.rights.clone(),
        claims: vec![],
    };
    validate_source_receipt(&receipt)?;
    let derivation=DerivationReceipt{
        schema:"tomoai.derivation-receipt/1".into(),parent_source_id:p.source_id.clone(),parent_sha256:sha(&raw),output_sha256:sha(&encoded),
        tool_version:"jpeg-decoder 0.3.2 platform_independent; png 0.18.1 RGB8".into(),
        operation:format!("Copy decoded RGB raster rect x={x} y={y} w={w} h={h} with no resize, rotation or interpolation; lossless PNG"),
        disposition_ref:r.roi_id,error_bound_ref:None,
    };
    validate_derivation_receipt(&derivation, &p)?;
    fs::create_dir(out).map_err(|_| bad("fresh isolated ROI directory required"))?;
    write_new(&out.join("roi.png"), &encoded)?;
    write_new(
        &out.join("image-receipt.json"),
        &serde_json::to_vec(&receipt).map_err(|_| bad("ROI receipt"))?,
    )?;
    write_new(
        &out.join("derivation-receipt.json"),
        &serde_json::to_vec(&derivation).map_err(|_| bad("ROI derivation"))?,
    )?;
    let report = json!({"schema":"tomoai.acquired-image-roi-report/1","source_id":p.source_id,
        "source_jpeg_sha256":sha(&raw),"source_original_dimensions_px":[width,height],
        "source_decoded_rgb_sha256":sha(&rgb),"rect_xywh":r.rect_xywh,"roi_rgb_sha256":sha(&crop),"roi_png_sha256":sha(&encoded),
        "roi_bytes":encoded.len(),"source_coordinate_convention":"decoded JPEG raster, top-left pixel center is (0,0), EXIF not applied",
        "no_resampling_or_interpolation":true,"jpeg_originally_lossy_not_sensor_pixels":true,
        "roi_source_rights_not_verified":true,"image_geometry_not_verified":true,
        "actual_network_calls":0,"actual_model_calls":0,"execution_authorized":false,"local_only":true});
    write_new(
        &out.join("roi-report.json"),
        &serde_json::to_vec(&report).map_err(|_| bad("ROI report"))?,
    )?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_jpeg_fixture_decodes_color_quadrants_and_source_receipt() {
        let hex = include_str!("../../tests/fixtures/roi-synthetic-jpeg.hex").trim();
        let raw = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        let (w, h, rgb) = decoded_jpeg(&raw).unwrap();
        assert_eq!((w, h), (96, 96));
        for (x, y, expected) in [
            (24, 24, [180u8, 50, 40]),
            (72, 24, [35, 180, 60]),
            (24, 72, [40, 60, 180]),
            (72, 72, [180, 180, 60]),
        ] {
            for (actual, expected) in rgb[(y * w + x) * 3..(y * w + x) * 3 + 3]
                .iter()
                .zip(expected)
            {
                assert!(actual.abs_diff(expected) <= 4);
            }
        }
        let root = std::env::temp_dir().join(format!(
            "tomoai-roi-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        let p = json!({"schema":"tomoai.source-receipt/1","sourceId":"fixture-jpeg","publisher":"Fixture","title":"Pillow encoded quadrants",
          "source":{"kind":"host_local_ref","reference":"fixture-jpeg"},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"image/jpeg","bytes":raw.len(),"sha256":sha(&raw),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
        fs::write(source.join("source.bin"), &raw).unwrap();
        fs::write(source.join("source-receipt.json"), p.to_string()).unwrap();
        let req = json!({"schema":"tomoai.acquired-image-roi/1","expected_source_sha256":sha(&raw),"roi_id":"fixture-roi","rect_xywh":[8,8,80,80]});
        let out = root.join("result");
        let report = derive_acquired_image_roi(req.to_string().as_bytes(), &source, &out).unwrap();
        let expected = copy_crop(&rgb, w, h, [8, 8, 80, 80]).unwrap();
        assert_eq!(report["roi_rgb_sha256"], sha(&expected));
        let mut review_request = json!({"schema":"tomoai.acquired-image-roi-review/1","expected_source_sha256":sha(&raw),"rect_xywh":[8,8,80,80],
            "calibration":{"corners_px":[[1,1],[78,1],[78,78],[1,78]],"rectified_width":77,"rectified_height":77,"basis":"manual_image_plane_estimate"},
            "dark_luma_max":100,"min_region_pixels":12});
        let review =
            review_acquired_image_roi(review_request.to_string().as_bytes(), &source).unwrap();
        assert_eq!(review["roi_rgb_sha256"], sha(&expected));
        assert_eq!(
            review["review"]["assembly_state"],
            "evidence_only_pixel_scope"
        );
        assert!(review["review"]["assembly"].is_null());
        assert_eq!(
            review["review"]["detail_evidence"]["can_generate_geometry"],
            false
        );
        review_request["facade"] = json!({"width_mm":12345});
        assert!(review_acquired_image_roi(review_request.to_string().as_bytes(), &source).is_err());
        assert!(derive_acquired_image_roi(req.to_string().as_bytes(), &source, &out).is_err());
        let mut tampered = raw.clone();
        tampered[50] ^= 1;
        fs::write(source.join("source.bin"), tampered).unwrap();
        let absent = root.join("bad-output");
        assert!(derive_acquired_image_roi(req.to_string().as_bytes(), &source, &absent).is_err());
        assert!(!absent.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn crop_preserves_exact_decoded_pixels_and_refuses_clipping() {
        let (w, h) = (160, 120);
        let rgb = (0..w * h * 3).map(|p| (p % 251) as u8).collect::<Vec<_>>();
        let p = copy_crop(&rgb, w, h, [20, 30, 90, 80]).unwrap();
        for row in 0..80 {
            assert_eq!(
                &p[row * 90 * 3..(row + 1) * 90 * 3],
                &rgb[((row + 30) * w + 20) * 3..((row + 30) * w + 110) * 3]
            );
        }
        let buf = encode_rgb(&p, 90, 80).unwrap();
        let mut rd = png::Decoder::new(Cursor::new(buf)).read_info().unwrap();
        let mut px = vec![0; rd.output_buffer_size().unwrap()];
        let o = rd.next_frame(&mut px).unwrap();
        assert_eq!(&px[..o.buffer_size()], p.as_slice());
        assert!(copy_crop(&rgb, w, h, [100, 30, 90, 80]).is_err());
        assert!(copy_crop(&rgb, w, h, [usize::MAX, 30, 90, 80]).is_err());
        assert!(copy_crop(&rgb, w, h, [20, 30, 79, 80]).is_err());
        assert!(decoded_jpeg(b"not a JPEG").is_err());
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PixelReview {
    schema: String,
    expected_source_sha256: String,
    rect_xywh: [usize; 4],
    calibration: Value,
    dark_luma_max: u8,
    local_contrast_min: Option<u8>,
    min_region_pixels: usize,
}
/// Review a high-resolution region without declaring or inventing metric
/// dimensions. Caller supplies only local image-plane estimates in crop
/// coordinates; original source and all pixels are re-derived.
pub fn review_acquired_image_roi(bytes: &[u8], source_dir: &Path) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_ROI_INPUT).map_err(|_| bad("strict ROI review"))?;
    if !v.is_object() {
        return Err(bad("named ROI review required"));
    }
    let r: PixelReview = serde_json::from_value(v).map_err(|_| bad("invalid ROI review"))?;
    if r.schema != "tomoai.acquired-image-roi-review/1" || !source_dir.is_absolute() {
        return Err(bad(
            "ROI review schema and absolute source directory required",
        ));
    }
    let p = String::from_utf8(bounded_file(
        &source_dir.join("source-receipt.json"),
        256 * 1024,
    )?)
    .map_err(|_| bad("ROI parent receipt UTF-8"))?;
    let receipt = parse_source_receipt(&p)?;
    let raw = bounded_file(&source_dir.join("source.bin"), MAX_JPEG)?;
    verify_supplied_bytes(&receipt, Some(&raw))?;
    if !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,sha256,..} if media_type=="image/jpeg" && sha256==&r.expected_source_sha256)
    {
        return Err(bad("ROI review source SHA mismatch"));
    }
    let (width, height, rgb) = decoded_jpeg(&raw)?;
    let pixels = copy_crop(&rgb, width, height, r.rect_xywh)?;
    let [x, y, w, h] = r.rect_xywh;
    let rgb_sha = sha(&pixels);
    let crop_png = encode_rgb(&pixels, w, h)?;
    let mut q = json!({"schema":"tomoai.facade-pixel-observation/1","source_image_sha256":sha(&crop_png),"rgb_sha256":rgb_sha,
        "width":w,"height":h,"rgb_hex":pixels.iter().map(|x|format!("{x:02x}")).collect::<String>(),
        "calibration":r.calibration,"dark_luma_max":r.dark_luma_max,"min_region_pixels":r.min_region_pixels,
        "periodic_grid":false,"include_repeated_hypotheses":false});
    if let Some(v) = r.local_contrast_min {
        q["local_contrast_min"] = json!(v);
    }
    let review = crate::facade_observation::review_facade_pixels(q.to_string().as_bytes())?;
    Ok(
        json!({"schema":"tomoai.acquired-image-roi-pixel-review/1","source_id":receipt.source_id,
        "source_jpeg_sha256":sha(&raw),"source_dimensions_px":[width,height],"rect_xywh":r.rect_xywh,
        "crop_origin_in_source_px":[x,y],"roi_rgb_sha256":rgb_sha,"roi_png_sha256":sha(&crop_png),
        "no_metric_dimensions_or_geometry_supplied":true,"source_plane_host_estimate":true,
        "actual_geometry_generated":false,"execution_authorized":false,"actual_network_calls":0,
        "review":review}),
    )
}
