//! Local operator composition: source bytes -> numeric ledger, attached PNG ->
//! RGB, then the same evidence-concept and native runner. No new network,
//! provider calls, invented dimensions, or image disclosure.
use crate::{
    evidence_reference_concept::prepare_evidence_concept,
    public_source_acquisition::{bounded_file, prepare_acquired_ledger},
    reference_runner::run_evidence_reference_concept,
    request::strict_json_bounded,
    source_receipt::{
        parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt, SourceLocation,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::{Cursor, Write},
    path::Path,
};

pub const MAX_INPUT: usize = 256 * 1024;
const MAX_PNG: usize = 4 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
fn digest(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    prompt: String,
    artifact_ledger: Value,
    image_receipt_json: String,
    envelope_source_id: String,
    station_source_id: String,
    support_source_id: String,
    terrace_source_id: String,
    policy: String,
}
fn decode_rgb(raw: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    if raw.len() > MAX_PNG {
        return Err(bad("PNG input exceeds byte budget"));
    }
    let decoder = png::Decoder::new_with_limits(
        Cursor::new(raw),
        png::Limits {
            bytes: 8 * 1024 * 1024,
        },
    );
    let mut reader = decoder
        .read_info()
        .map_err(|_| bad("invalid bounded PNG"))?;
    let i = reader.info();
    let (w, h) = (i.width as usize, i.height as usize);
    // Intentional initial support boundary. No alpha composition or
    // undocumented channel/bit-depth conversion.
    if !(80..=1024).contains(&w)
        || !(80..=1024).contains(&h)
        || w * h > 300_000
        || i.color_type != png::ColorType::Rgb
        || i.bit_depth != png::BitDepth::Eight
        || i.animation_control.is_some()
        || i.trns.is_some()
    {
        return Err(bad("only bounded static opaque RGB8 PNG is supported"));
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| bad("PNG output size"))?;
    if size != w * h * 3 {
        return Err(bad("unexpected PNG RGB buffer size"));
    }
    let mut rgb = vec![0; size];
    let o = reader
        .next_frame(&mut rgb)
        .map_err(|_| bad("PNG RGB decode failed"))?;
    if o.buffer_size() != size
        || o.color_type != png::ColorType::Rgb
        || o.bit_depth != png::BitDepth::Eight
        || o.width as usize != w
        || o.height as usize != h
    {
        return Err(bad("PNG decoded frame shape mismatch"));
    }
    reader.finish().map_err(|_| bad("PNG stream incomplete"))?;
    Ok((w, h, rgb))
}

fn compose(bytes: &[u8], root: &Path, image: &Path) -> Result<(String, Value)> {
    let v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict acquired concept request"))?;
    if !v.is_object() {
        return Err(bad("named acquired concept required"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid acquired concept request"))?;
    if r.schema != "tomoai.acquired-reference-concept/1"
        || !root.is_absolute()
        || !image.is_absolute()
    {
        return Err(bad("operator absolute artifact and image paths required"));
    }
    let receipt = parse_source_receipt(&r.image_receipt_json)?;
    if !matches!(receipt.source, SourceLocation::HostLocalRef { .. })
        || !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="image/png")
    {
        return Err(bad("local PNG byte receipt required"));
    }
    let raw = bounded_file(image, MAX_PNG)?;
    verify_supplied_bytes(&receipt, Some(&raw))?;
    let (width, height, rgb) = decode_rgb(&raw)?;
    let ledger = prepare_acquired_ledger(r.artifact_ledger.to_string().as_bytes(), root)?;
    let ledger_json = ledger["ledger_input_json"]
        .as_str()
        .ok_or_else(|| bad("artifact ledger input missing"))?;
    let image_sha = digest(&raw);
    let rgb_sha = digest(&rgb);
    let concept=json!({"schema":"tomoai.evidence-reference-concept/1","prompt":r.prompt,
        "ledger_json":ledger_json,"ledger_sha256":digest(ledger_json.as_bytes()),
        "envelope_source_id":r.envelope_source_id,"station_source_id":r.station_source_id,
        "support_source_id":r.support_source_id,"terrace_source_id":r.terrace_source_id,
        "image":{"source_image_sha256":image_sha,"rgb_sha256":rgb_sha,"width":width,"height":height,"rgb_hex":hex(&rgb)},
        "policy":r.policy}).to_string();
    let audit = json!({"schema":"tomoai.acquired-reference-concept-audit/1",
        "source_original_and_derived_byte_identity_verified":true,
        "ledger_input_sha256":ledger["ledger_input_sha256"],
        "image_source_id":receipt.source_id,"image_sha256":image_sha,"rgb_sha256":rgb_sha,
        "width":width,"height":height,"decoder":"png 0.18.1 static RGB8",
        "operator_selected_source_roles":true,"source_meaning_not_verified":true,
        "manual_numeric_frame_or_rgb_not_supplied":true,"actual_network_calls":0,
        "actual_model_calls":0,"image_disclosed":false});
    Ok((concept, audit))
}

pub fn prepare_acquired_concept(bytes: &[u8], root: &Path, image: &Path) -> Result<Value> {
    let (input, audit) = compose(bytes, root, image)?;
    let mut out = prepare_evidence_concept(input.as_bytes())?;
    out["acquired_input_audit"] = audit;
    Ok(out)
}

/// Re-derive the same validated facade regions directly from source artifacts
/// and original PNG; report trace evidence only, never generate or alter CAD.
pub fn review_acquired_reference_details(bytes: &[u8], root: &Path, image: &Path) -> Result<Value> {
    let (input, audit) = compose(bytes, root, image)?;
    let concept = prepare_evidence_concept(input.as_bytes())?;
    let effective: Value = serde_json::from_str(
        concept["effective_session_json"]
            .as_str()
            .ok_or_else(|| bad("effective session absent"))?,
    )
    .map_err(|_| bad("effective session decode"))?;
    let faces = effective["evidence"]["facades"]
        .as_array()
        .ok_or_else(|| bad("facade evidence absent"))?;
    let mut report = Vec::new();
    for f in faces {
        let review =
            crate::facade_observation::review_facade_with_detail(f.to_string().as_bytes())?;
        report.push(json!({"orientation":f["facade"]["orientation"],
            "candidate_region_count":review["candidate_region_count"],"detail":review["detail_evidence"]}));
    }
    Ok(
        json!({"schema":"tomoai.acquired-reference-detail-review/1","acquired_input_audit":audit,
        "facades":report,"unclassified_trace_evidence_only":true,"actual_geometry_generated":false,
        "execution_authorized":false,"actual_model_calls":0,"actual_network_calls":0}),
    )
}

pub fn run_acquired_concept(
    bytes: &[u8],
    root: &Path,
    image: &Path,
    native: &Path,
    native_sha: &str,
    output: &Path,
) -> Result<Value> {
    let (input, audit) = compose(bytes, root, image)?;
    let mut out = run_evidence_reference_concept(input.as_bytes(), native, native_sha, output)?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join("acquired-input-audit.json"))
        .map_err(|_| bad("cannot create acquired source audit"))?;
    f.write_all(audit.to_string().as_bytes())
        .map_err(|_| bad("cannot write acquired source audit"))?;
    out["acquired_input_audit"] = audit;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(w: u32, h: u32, color: png::ColorType) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, w, h);
            enc.set_color(color);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            let channels = if color == png::ColorType::Rgb { 3 } else { 4 };
            let data = (0..w as usize * h as usize * channels)
                .map(|i| (i % 251) as u8)
                .collect::<Vec<_>>();
            writer.write_image_data(&data).unwrap();
        }
        buf
    }
    #[test]
    fn rgb_bytes_exact() {
        let raw = png(80, 81, png::ColorType::Rgb);
        let (w, h, r) = decode_rgb(&raw).unwrap();
        assert_eq!((w, h), (80, 81));
        assert_eq!(
            r,
            (0..80 * 81 * 3)
                .map(|i| (i % 251) as u8)
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn receipt_must_bind_local_attachment_before_ledger_lookup() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-png-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("input.png");
        let raw = png(80, 80, png::ColorType::Rgb);
        std::fs::write(&path, &raw).unwrap();
        let mut receipt = json!({"schema":"tomoai.source-receipt/1","sourceId":"test-image","publisher":"Fixture","title":"Fixture",
            "source":{"kind":"host_local_ref","reference":"test-image"},
            "acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"image/png","bytes":raw.len(),"sha256":"00".repeat(32),"retention":"available_for_local_recheck"},
            "rights":{"kind":"unknown"},"claims":[]});
        let mut r = json!({"schema":"tomoai.acquired-reference-concept/1","prompt":"reference","artifact_ledger":{},
            "image_receipt_json":receipt.to_string(),"envelope_source_id":"a","station_source_id":"a","support_source_id":"a","terrace_source_id":"a","policy":"test"});
        let e = compose(r.to_string().as_bytes(), &root, &path).unwrap_err();
        assert!(e.message.contains("digest"));
        receipt["acquisition"]["sha256"] = json!(digest(&raw));
        r["image_receipt_json"] = json!(receipt.to_string());
        let e = compose(r.to_string().as_bytes(), &root, &path).unwrap_err();
        assert!(e.message.contains("artifact"));
        assert!(compose(r.to_string().as_bytes(), &root, Path::new("input.png")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn local_png_rejects_wrong_format_and_bounds() {
        assert!(decode_rgb(b"jpg").is_err());
        assert!(decode_rgb(&png(79, 80, png::ColorType::Rgb)).is_err());
        assert!(decode_rgb(&png(600, 600, png::ColorType::Rgb)).is_err());
        assert!(decode_rgb(&png(80, 80, png::ColorType::Rgba)).is_err());
        let mut valid = png(80, 80, png::ColorType::Rgb);
        valid.truncate(valid.len() / 2);
        assert!(decode_rgb(&valid).is_err());
    }
}
