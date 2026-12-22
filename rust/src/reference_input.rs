//! Host-only first step for a novice's prompt and local image attachments.
//! Byte/pixel identity and requested visual priority are not evidence that
//! photographs depict the same construction, epoch, facade or camera.
use crate::{
    ask::{ask, AskOutcome},
    goal::GoalKind,
    goal_planner::GoalClarification,
    public_source_acquisition::bounded_file,
    reference_skill::descriptor,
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
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Cursor,
    path::Path,
};
const MAX_ATTACHMENT: usize = 4 * 1024 * 1024;
pub const MAX_INPUT: usize = 256 * 1024;
const MAX_PIXELS: usize = 8_000_000;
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
    prompt: String,
    attachments: Vec<Attachment>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachment {
    filename: String,
    receipt_json: String,
    requested_role: Role,
}
#[derive(Clone, Copy, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    TargetVisual,
    CandidateReference,
}
fn token(s: &str) -> bool {
    s.strip_suffix(".png").is_some_and(|p| {
        !p.is_empty()
            && p.len() <= 64
            && p.bytes()
                .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-')
    })
}
/// Full-resolution PNG RGB hash for attachment intake. No resizing, image
/// interpretation, alpha compositing or export. Larger than facade probe cap.
pub(crate) fn decode(raw: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    let d = png::Decoder::new_with_limits(
        Cursor::new(raw),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    let mut r = d.read_info().map_err(|_| bad("invalid attachment PNG"))?;
    let i = r.info();
    let (w, h) = (i.width as usize, i.height as usize);
    if w == 0
        || h == 0
        || w > 4096
        || h > 4096
        || w * h > MAX_PIXELS
        || i.color_type != png::ColorType::Rgb
        || i.bit_depth != png::BitDepth::Eight
        || i.animation_control.is_some()
        || i.trns.is_some()
    {
        return Err(bad(
            "static opaque RGB8 attachment within decoded budget required",
        ));
    }
    let n = r
        .output_buffer_size()
        .ok_or_else(|| bad("decoded attachment size"))?;
    if n != w * h * 3 {
        return Err(bad("unexpected RGB attachment shape"));
    }
    let mut data = vec![0; n];
    let out = r
        .next_frame(&mut data)
        .map_err(|_| bad("attachment PNG decode"))?;
    if out.buffer_size() != n {
        return Err(bad("decoded RGB length mismatch"));
    }
    r.finish().map_err(|_| bad("PNG incomplete"))?;
    Ok((w, h, data))
}
pub fn prepare_reference_input(bytes: &[u8], root: &Path) -> Result<Value> {
    let v =
        strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("strict reference input bundle"))?;
    if !v.is_object()
        || !v["attachments"]
            .as_array()
            .is_some_and(|x| x.iter().all(Value::is_object))
    {
        return Err(bad("named reference input bundle"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid reference input bundle"))?;
    if r.schema != "tomoai.reference-input-bundle/1"
        || !root.is_absolute()
        || r.attachments.is_empty()
        || r.attachments.len() > 8
        || r.attachments
            .iter()
            .filter(|x| x.requested_role == Role::TargetVisual)
            .count()
            != 1
    {
        return Err(bad(
            "absolute local attachment root, 1-8 images and one requested visual target required",
        ));
    }
    let a = ask(&r.prompt);
    // For a genuine building request "按图建模", the host already knows the
    // evidence category after checking local images. Do not auto-route an
    // unrecognized request, separate edits, general CAD or site-only goals.
    let route_ok = match &a.outcome {
        AskOutcome::GoalIntake { goal, .. } => goal.goal_kind == GoalKind::ReferenceReconstruction,
        AskOutcome::GoalClarify {
            candidate: Some(GoalKind::ReferenceReconstruction),
            ..
        } => true,
        AskOutcome::GoalClarify {
            candidate: None,
            fields,
            ..
        } => fields.contains(&GoalClarification::InputSource),
        _ => false,
    };
    if !route_ok {
        return Err(bad(
            "reference building reconstruction goal clarification required before attachment work",
        ));
    }
    let root = fs::canonicalize(root).map_err(|_| bad("attachment root unavailable"))?;
    let mut seen_names = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    let mut seen_rgb = BTreeMap::new();
    let mut views = Vec::new();
    for att in r.attachments {
        if !token(&att.filename) || !seen_names.insert(att.filename.clone()) {
            return Err(bad("attachment filename token repeated or invalid"));
        }
        let receipt = parse_source_receipt(&att.receipt_json)?;
        if !matches!(&receipt.source, SourceLocation::HostLocalRef { .. })
            || !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="image/png")
            || !seen_ids.insert(receipt.source_id.clone())
        {
            return Err(bad("distinct host-local PNG receipts required"));
        }
        let p = root.join(&att.filename);
        let raw = bounded_file(&p, MAX_ATTACHMENT)?;
        verify_supplied_bytes(&receipt, Some(&raw))?;
        let (w, h, rgb) = decode(&raw)?;
        let rgb_sha = sha(&rgb);
        let duplicate_key = (w, h, rgb_sha.clone());
        let duplicate = seen_rgb.get(&duplicate_key).cloned();
        seen_rgb
            .entry(duplicate_key)
            .or_insert(receipt.source_id.clone());
        views.push(json!({"source_id":receipt.source_id,"requested_role":att.requested_role,
            "encoded_sha256":sha(&raw),"decoded_rgb_sha256":rgb_sha,"dimensions_px":[w,h],
            "duplicate_of":duplicate,"identity":"unverified","epoch":"unknown","view_binding":"unresolved",
            "same_building_or_plane_verified":false,"semantic_measurements_verified":false,"local_only":true}));
    }
    Ok(
        json!({"schema":"tomoai.reference-input-review/1","skill":descriptor(),"state":"awaiting_identity_epoch_and_view_binding",
        "prompt_sha256":sha(r.prompt.as_bytes()),"request_sha256":sha(bytes),"views":views,"unique_decoded_views":seen_rgb.len(),"raw_images_retained_local":true,"actual_model_calls":0,"actual_network_calls":0,
        "actual_geometry_generated":false,"execution_authorized":false,
        "next_stage":"Check primary target and candidate source identity/epoch/orientation; do not fuse unresolved views. Use compatible independent landmarks and metric sources."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png_bytes(v: u8) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, 80, 80);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&vec![v; 80 * 80 * 3]).unwrap();
        }
        buf
    }
    fn att(root: &Path, id: &str, role: &str, raw: &[u8]) -> Value {
        fs::write(root.join(format!("{id}.png")), raw).unwrap();
        let p = json!({"schema":"tomoai.source-receipt/1","sourceId":id,"publisher":"Fixture","title":"Fixture local image",
            "source":{"kind":"host_local_ref","reference":id},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"image/png","bytes":raw.len(),"sha256":sha(raw),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
        json!({"filename":format!("{id}.png"),"receipt_json":p.to_string(),"requested_role":role})
    }
    #[test]
    fn duplicate_pixels_are_not_independent_and_unbound_views_not_fused() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-three-view-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let p = png_bytes(80);
        let q = png_bytes(90);
        let mut r = json!({"schema":"tomoai.reference-input-bundle/1","prompt":"根据这三张参考图把参考建筑建成可编辑模型",
            "attachments":[att(&root,"target","target_visual",&p),att(&root,"duplicate","candidate_reference",&p),att(&root,"other","candidate_reference",&q)]});
        let o = prepare_reference_input(r.to_string().as_bytes(), &root).unwrap();
        assert_eq!(o["unique_decoded_views"], 2);
        assert_eq!(
            o["prompt_sha256"],
            sha(r["prompt"].as_str().unwrap().as_bytes())
        );
        assert!(o.get("prompt").is_none());
        assert_eq!(o["views"][1]["duplicate_of"], "target");
        assert!(o["views"][2]["duplicate_of"].is_null());
        for v in o["views"].as_array().unwrap() {
            assert_eq!(v["same_building_or_plane_verified"], false);
            assert_eq!(v["identity"], "unverified");
        }
        assert_eq!(o["actual_model_calls"], 0);
        assert_eq!(o["execution_authorized"], false);
        r["prompt"] = json!("从OSM下载数据给场地做白模");
        assert!(prepare_reference_input(r.to_string().as_bytes(), &root).is_err());
        r["prompt"] = json!("根据参考图重建建筑");
        r["attachments"][2]["filename"] = json!("../other.png");
        assert!(prepare_reference_input(r.to_string().as_bytes(), &root).is_err());
        r["attachments"][2]["filename"] = json!("other.png");
        fs::write(root.join("other.png"), p).unwrap();
        assert!(prepare_reference_input(r.to_string().as_bytes(), &root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
