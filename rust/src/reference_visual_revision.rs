//! Local visual revision advice. Pixel/byte binding is not semantic verification.
use crate::{
    reference_image_roi::decoded_jpeg,
    reference_input::decode,
    request::strict_json_bounded,
    source_receipt::{verify_supplied_bytes, AcquisitionReceipt, ByteCheck, SourceReceipt},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub const MAX_INPUT: usize = 16 * 1024;
const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_CP: usize = crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn stale(s: &str) -> Fault {
    Fault::new(ErrorCode::Stale, s)
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefRole {
    PhysicalPhoto,
    Drawing,
    ConceptRender,
    Unclassified,
}
pub struct VisualReference<'a> {
    pub receipt: &'a SourceReceipt,
    pub image: &'a [u8],
    pub role: RefRole,
}
pub struct VisualHost<'a> {
    pub expected_checkpoint_sha256: &'a str,
    pub expected_complete_sha256: &'a str,
    pub expected_renderer_sha256: &'a str,
    pub revision: u64,
    pub checkpoint: &'a [u8],
    pub complete: &'a [u8],
    pub report: &'a [u8],
    pub png: &'a [u8],
    pub references: &'a [VisualReference<'a>],
    pub selected: &'a [&'a str],
    pub protected: &'a [&'a str],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Visibility {
    Visible,
    Occluded,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Cue {
    OpeningRhythm,
    MaterialContrast,
    RecessSilhouette,
    RoofOutline,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Proposal {
    InspectSelected,
    RequestHostParameterReview,
    None,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    schema: String,
    checkpoint_sha256: String,
    native_png_sha256: String,
    observed_revision: u64,
    deviations: Vec<Deviation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deviation {
    reference_source_id: String,
    reference_sha256: String,
    reference_roi_xywh: [usize; 4],
    native_roi_xywh: [usize; 4],
    visibility: Visibility,
    cue: Cue,
    target_id: Option<String>,
    proposal: Proposal,
}
fn roi([x, y, w, h]: [usize; 4], (width, height): (usize, usize)) -> bool {
    w > 0
        && h > 0
        && x.checked_add(w).is_some_and(|n| n <= width)
        && y.checked_add(h).is_some_and(|n| n <= height)
}
fn checked_json(b: &[u8], limit: usize) -> Result<Value> {
    strict_json_bounded(b, limit).map_err(|_| bad("invalid bounded visual review JSON"))
}
fn match_hash(v: &Value, k: &str, b: &[u8]) -> bool {
    v[k].as_str().is_some_and(|x| sha(x) && x == hash(b))
}
fn read_reference(r: &VisualReference<'_>) -> Result<(usize, usize, String)> {
    if r.image.len() > MAX_IMAGE
        || verify_supplied_bytes(r.receipt, Some(r.image))? != ByteCheck::ByteIdentityMatches
    {
        return Err(stale("reference bytes do not match receipt"));
    }
    let (w, h, _) = match &r.receipt.acquisition {
        AcquisitionReceipt::Bytes { media_type, .. } if media_type == "image/png" => {
            decode(r.image)?
        }
        AcquisitionReceipt::Bytes { media_type, .. } if media_type == "image/jpeg" => {
            decoded_jpeg(r.image)?
        }
        _ => return Err(bad("reference must be verified PNG/JPEG bytes")),
    };
    Ok((w, h, hash(r.image)))
}
pub fn admit_review(input: &[u8], host: &VisualHost<'_>) -> Result<Value> {
    let req: Review = serde_json::from_value(checked_json(input, MAX_INPUT)?)
        .map_err(|_| bad("visual revision schema"))?;
    if req.schema != "tomoai.visual-revision/1"
        || !(1..=8).contains(&req.deviations.len())
        || !(1..=4).contains(&host.references.len())
        || host.selected.len() > 256
        || host.protected.len() > 4096
    {
        return Err(bad("visual revision scope"));
    }
    if host.checkpoint.is_empty()
        || host.checkpoint.len() > MAX_CP
        || host.png.len() > MAX_IMAGE
        || host.complete.len() > MAX_INPUT
        || host.report.len() > MAX_INPUT
    {
        return Err(bad("visual evidence budget"));
    }
    let cp_sha = hash(host.checkpoint);
    let png_sha = hash(host.png);
    if cp_sha != host.expected_checkpoint_sha256
        || cp_sha != req.checkpoint_sha256
        || req.native_png_sha256 != png_sha
        || req.observed_revision != host.revision
        || hash(host.complete) != host.expected_complete_sha256
        || !sha(host.expected_renderer_sha256)
    {
        return Err(stale("visual review does not bind current native draft"));
    }
    let cp: Value =
        serde_json::from_slice(host.checkpoint).map_err(|_| bad("invalid native checkpoint"))?;
    if cp["revision"].as_u64() != Some(host.revision) || cp["schema"] != "tomo.session-history/4" {
        return Err(stale("checkpoint revision or schema"));
    }
    let c = checked_json(host.complete, MAX_INPUT)?;
    let r = checked_json(host.report, MAX_INPUT)?;
    let (w, h, _) = decode(host.png)?;
    if !matches!(
        c["schema"].as_str(),
        Some("tomoai.native-undercroft-preview/1" | "tomoai.native-preview/1")
    ) || !match_hash(&c, "checkpoint_sha256", host.checkpoint)
        || !match_hash(&c, "report_sha256", host.report)
        || !match_hash(&c, "png_sha256", host.png)
        || c["renderer_sha256"].as_str() != Some(host.expected_renderer_sha256)
        || c["png_bytes"].as_u64() != Some(host.png.len() as u64)
        || c["width"].as_u64() != Some(w as u64)
        || c["height"].as_u64() != Some(h as u64)
        || r["ok"] != true
        || r["views"] != "4view"
        || r["width"] != c["width"]
        || r["height"] != c["height"]
        || r["bytes"] != c["png_bytes"]
        || r["body_count"] != c["occurrence_count"]
        || r["body_count"].as_u64().is_none_or(|n| n == 0)
    {
        return Err(stale("four-view render receipt mismatch"));
    }
    let selected: BTreeSet<_> = host.selected.iter().copied().collect();
    let protected: BTreeSet<_> = host.protected.iter().copied().collect();
    if selected.len() != host.selected.len()
        || protected.len() != host.protected.len()
        || selected.iter().chain(protected.iter()).any(|s| !id(s))
        || !selected.is_disjoint(&protected)
    {
        return Err(bad("invalid host selection or protected identity"));
    }
    let mut refs = std::collections::BTreeMap::new();
    for rr in host.references {
        let info = read_reference(rr)?;
        if !id(&rr.receipt.source_id)
            || refs
                .insert(rr.receipt.source_id.as_str(), (info, rr.role))
                .is_some()
        {
            return Err(bad("duplicate reference source"));
        }
    }
    let mut seen = BTreeSet::new();
    let mut advice = Vec::new();
    for d in req.deviations {
        let ((rw, rh, rs), role) = refs
            .get(d.reference_source_id.as_str())
            .ok_or_else(|| stale("reference not in host scope"))?;
        if *rs != d.reference_sha256
            || !roi(d.reference_roi_xywh, (*rw, *rh))
            || !roi(d.native_roi_xywh, (w, h))
            || !seen.insert((
                d.reference_source_id.clone(),
                d.reference_roi_xywh,
                d.native_roi_xywh,
            ))
        {
            return Err(bad("duplicate, stale or out-of-bounds visual cue"));
        }
        if d.visibility != Visibility::Visible
            && (d.proposal != Proposal::None || d.target_id.is_some())
        {
            return Err(bad("occluded/unknown reference cannot propose correction"));
        }
        if d.proposal != Proposal::None && d.target_id.is_none() {
            return Err(bad("advice requires host-selected target"));
        }
        if let Some(t) = &d.target_id {
            if !selected.contains(t.as_str()) || protected.contains(t.as_str()) {
                return Err(stale("target not in unlocked host review scope"));
            }
        }
        advice.push(json!({"source_id":d.reference_source_id,"source_sha256":rs,"role_declared_by_host":role,"reference_roi_xywh":d.reference_roi_xywh,"native_roi_xywh":d.native_roi_xywh,"visibility_declared_unverified":d.visibility,"cue_declared_unverified":d.cue,"target_id":d.target_id,"proposal":d.proposal,"same_frame_verified":false,"source_identity_verified":false,"measurement_verified":false,"requires_fresh_host_parameter_review":true}));
    }
    Ok(
        json!({"schema":"tomoai.visual-revision-review/1","state":"advice_only","checkpoint_sha256":cp_sha,"native_png_sha256":png_sha,"revision":host.revision,"four_view_composite_bytes_match_host_pins":true,"per_view_camera_verified":false,"reference_bytes_verified":true,"observations":advice,"semantic_visual_match_verified":false,"actual_model_calls":0,"actual_network_calls":0,"model_egress_authorized":false,"execution_authorized":false,"project_write_authorized":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_receipt::{Retention, RightsStatement, SourceLocation};
    fn png(color: [u8; 3]) -> Vec<u8> {
        let mut b = Vec::new();
        {
            let mut e = png::Encoder::new(&mut b, 4, 4);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            w.write_image_data(&color.repeat(16)).unwrap();
            w.finish().unwrap();
        }
        b
    }
    #[test]
    fn review_advice_only_and_refuses_stale_hidden_protected_or_forged() {
        let model = png([5, 100, 8]);
        let reference = png([100, 5, 8]);
        let cp = br#"{"schema":"tomo.session-history/4","revision":7}"#;
        let cp_sha = hash(cp);
        let img_sha = hash(&model);
        let ref_sha = hash(&reference);
        let ren = "a".repeat(64);
        let report=serde_json::to_vec(&json!({"ok":true,"views":"4view","width":4,"height":4,"body_count":1,"bytes":model.len()})).unwrap();
        let complete=serde_json::to_vec(&json!({"schema":"tomoai.native-preview/1","checkpoint_sha256":cp_sha,"report_sha256":hash(&report),"png_sha256":img_sha,"renderer_sha256":ren,"png_bytes":model.len(),"width":4,"height":4,"occurrence_count":1})).unwrap();
        let comp_sha = hash(&complete);
        let src = SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: "test-photo".into(),
            publisher: "Synthetic fixture".into(),
            title: "Synthetic color patch".into(),
            source: SourceLocation::HostLocalRef {
                reference: "fixture".into(),
            },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-24".into(),
                media_type: "image/png".into(),
                bytes: reference.len() as u64,
                sha256: ref_sha.clone(),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        let refs = [VisualReference {
            receipt: &src,
            image: &reference,
            role: RefRole::Unclassified,
        }];
        let h = VisualHost {
            expected_checkpoint_sha256: &cp_sha,
            expected_complete_sha256: &comp_sha,
            expected_renderer_sha256: &ren,
            revision: 7,
            checkpoint: cp,
            complete: &complete,
            report: &report,
            png: &model,
            references: &refs,
            selected: &["bay-1"],
            protected: &["bay-2"],
        };
        let req = json!({"schema":"tomoai.visual-revision/1","checkpoint_sha256":cp_sha,"native_png_sha256":img_sha,"observed_revision":7,"deviations":[{"reference_source_id":"test-photo","reference_sha256":ref_sha,"reference_roi_xywh":[0,0,1,1],"native_roi_xywh":[0,0,1,1],"visibility":"visible","cue":"opening_rhythm","target_id":"bay-1","proposal":"request_host_parameter_review"}]});
        let run = |v: &Value| admit_review(&serde_json::to_vec(v).unwrap(), &h);
        let r = run(&req).unwrap();
        for k in [
            "execution_authorized",
            "project_write_authorized",
            "model_egress_authorized",
            "semantic_visual_match_verified",
            "per_view_camera_verified",
        ] {
            assert_eq!(r[k], false)
        }
        assert_eq!(
            r["observations"][0]["proposal"],
            "request_host_parameter_review"
        );
        for (key, value) in [
            ("visibility", json!("occluded")),
            ("visibility", json!("unknown")),
            ("target_id", json!("bay-2")),
            ("native_roi_xywh", json!([4, 4, 1, 1])),
            ("reference_sha256", json!("0".repeat(64))),
            ("execution_authorized", json!(true)),
        ] {
            let mut n = req.clone();
            n["deviations"][0][key] = value;
            assert!(run(&n).is_err(), "{key}")
        }
        let mut n = req.clone();
        n["observed_revision"] = json!(8);
        assert!(run(&n).is_err());
        let mut n = req.clone();
        let d = n["deviations"][0].clone();
        n["deviations"].as_array_mut().unwrap().push(d);
        assert!(run(&n).is_err());
        let mut n = req.clone();
        n["deviations"][0]["visibility"] = json!("unknown");
        n["deviations"][0]["proposal"] = json!("none");
        n["deviations"][0]["target_id"] = Value::Null;
        assert!(run(&n).is_ok());
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostPinned {
    path: std::path::PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalVisualManifest {
    schema: String,
    revision: u64,
    renderer_sha256: String,
    checkpoint: HostPinned,
    complete: HostPinned,
    report: HostPinned,
    native_png: HostPinned,
    reference_image: HostPinned,
    reference_receipt: HostPinned,
    reference_role: RefRole,
}
fn read_host_pin(path: &std::path::Path, pin: &str, max: usize) -> Result<Vec<u8>> {
    if !path.is_absolute() || !sha(pin) {
        return Err(bad("absolute local visual input and SHA required"));
    }
    #[cfg(unix)]
    if path
        .ancestors()
        .any(|p| std::fs::symlink_metadata(p).map_or(true, |m| m.file_type().is_symlink()))
    {
        return Err(bad("nonlocal or symlink ancestor"));
    }
    let p = crate::native_preview_capture::canonical_file(path)?;
    let bytes = crate::native_preview_capture::bounded(&p, max as u64)?;
    if hash(&bytes) != pin {
        return Err(stale("host visual pin changed"));
    }
    Ok(bytes)
}
/// Read-only trusted operator input. No model-controlled path or automatic
/// image egress. All observations remain advice and unverified semantic claims.
pub fn review_local_manifest(input: &[u8], path: &std::path::Path, pin: &str) -> Result<Value> {
    let raw = read_host_pin(path, pin, MAX_INPUT)?;
    let m: LocalVisualManifest = serde_json::from_value(checked_json(&raw, MAX_INPUT)?)
        .map_err(|_| bad("visual host manifest schema"))?;
    if m.schema != "tomoai.visual-review-host/1" {
        return Err(bad("visual host manifest scope"));
    }
    let get = |p: &HostPinned, n| read_host_pin(&p.path, &p.sha256, n);
    let cp = get(&m.checkpoint, MAX_CP)?;
    let complete = get(&m.complete, MAX_INPUT)?;
    let c = checked_json(&complete, MAX_INPUT)?;
    if c["schema"] != "tomoai.native-preview/1"
        || c["actual_carrier_started"] != true
        || c["revision"].as_u64() != Some(m.revision)
    {
        return Err(stale("fresh native capture required"));
    }
    let report = get(&m.report, MAX_INPUT)?;
    let png = get(&m.native_png, MAX_IMAGE)?;
    let image = get(&m.reference_image, MAX_IMAGE)?;
    let rr = get(&m.reference_receipt, 256 * 1024)?;
    let receipt = crate::source_receipt::parse_source_receipt(
        std::str::from_utf8(&rr).map_err(|_| bad("reference receipt UTF8"))?,
    )?;
    let refs = [VisualReference {
        receipt: &receipt,
        image: &image,
        role: m.reference_role,
    }];
    admit_review(
        input,
        &VisualHost {
            expected_checkpoint_sha256: &m.checkpoint.sha256,
            expected_complete_sha256: &m.complete.sha256,
            expected_renderer_sha256: &m.renderer_sha256,
            revision: m.revision,
            checkpoint: &cp,
            complete: &complete,
            report: &report,
            png: &png,
            references: &refs,
            selected: &[],
            protected: &[],
        },
    )
}
