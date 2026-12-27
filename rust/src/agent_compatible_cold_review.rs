//! Read-only cold comparison of one prior actual public concept and its native preview.
use super::*;
use crate::source_receipt::{
    parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt, ByteCheck, RightsStatement,
    SourceLocation, SourceReceipt,
};

fn bad(s: &str) -> crate::types::Fault {
    err(ErrorCode::Stale, s)
}
pub(super) fn read_bounded(path: &Path, cap: usize) -> Result<Vec<u8>> {
    let m = std::fs::symlink_metadata(path).map_err(|_| bad("cold review artifact unavailable"))?;
    if !m.is_file()
        || m.len() == 0
        || m.len() > cap as u64
        || std::fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err(bad("cold review artifact path/size"));
    }
    let mut b = Vec::new();
    File::open(path)
        .and_then(|f| f.take(cap as u64 + 1).read_to_end(&mut b))
        .map_err(|_| bad("cold artifact read"))?;
    if b.len() as u64 != m.len() {
        return Err(bad("cold artifact changed"));
    }
    Ok(b)
}
fn json_file(path: &Path) -> Result<Value> {
    strict_json_bounded(&read_bounded(path, 64 * 1024 * 1024)?, 64 * 1024 * 1024)
        .map_err(|_| bad("invalid cold artifact JSON"))
}
fn verify_pixels(source: &SourceReceipt, bytes: &[u8], binding: &Value, media: &str) -> Result<()> {
    if !matches!(source.source, SourceLocation::PublicHttps { .. })
        || binding["canonical_source_receipt_sha256"]
            != hash(&serde_json::to_vec(source).map_err(|_| bad("public receipt encoding"))?)
        || binding["image_sha256"] != hash(bytes)
    {
        return Err(bad("cold public image/source binding"));
    }
    let (w, h, rgb) = match media {
        "image/jpeg" => crate::reference_image_roi::decoded_jpeg(bytes)?,
        "image/png" => crate::reference_input::decode(bytes)?,
        _ => return Err(bad("review image media unsupported")),
    };
    if binding["rgb_sha256"] != hash(&rgb) || binding["dimensions_px"] != json!([w, h]) {
        return Err(bad("cold public image decode differs"));
    }
    Ok(())
}
pub(super) fn read_reference(research: &Path, binding: &Value) -> Result<(String, Vec<u8>)> {
    // Only recognized existing product-owned source directories and screenshot
    // receipts are considered; never scan arbitrary user file trees.
    let entries = std::fs::read_dir(research).map_err(|_| bad("retained research unavailable"))?;
    let mut entries = entries
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|_| bad("retained research listing"))?;
    if entries.len() > 256 {
        return Err(bad("retained research inventory budget"));
    }
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if (name.starts_with("commons-") || name.starts_with("openverse-image-"))
            && e.file_type().is_ok_and(|t| t.is_dir())
        {
            let Ok(raw) = read_bounded(&p.join("source-receipt.json"), 256 * 1024) else {
                continue;
            };
            let Ok(source) = std::str::from_utf8(&raw)
                .map_err(|_| bad("source UTF8"))
                .and_then(parse_source_receipt)
            else {
                continue;
            };
            let AcquisitionReceipt::Bytes {
                media_type, sha256, ..
            } = &source.acquisition
            else {
                continue;
            };
            if binding["image_sha256"] != *sha256 {
                continue;
            }
            let bytes = read_bounded(&p.join("source.bin"), 4 * 1024 * 1024)?;
            if !matches!(source.rights, RightsStatement::DeclaredLicense { .. })
                || verify_supplied_bytes(&source, Some(&bytes))? != ByteCheck::ByteIdentityMatches
            {
                return Err(bad("retained image source bytes not verified"));
            }
            verify_pixels(&source, &bytes, binding, media_type)?;
            return Ok((media_type.clone(), bytes));
        }
        if name.starts_with("tomoai-visual-") && e.file_type().is_ok_and(|t| t.is_dir()) {
            let Ok(bytes) = read_bounded(&p.join("public-page.png"), 4 * 1024 * 1024) else {
                continue;
            };
            if binding["image_sha256"] != hash(&bytes) {
                continue;
            }
            let preflight = json_file(&p.join("preflight.json"))?;
            if preflight["schema"] != "tomoai.public-browser-preflight/1"
                || preflight["navigation_http_status"] != 200
                || preflight["same_url"] != true
                || preflight["ordinary"] != true
                || preflight["blocked"] != false
                || preflight["visible_image"] != true
                || binding["browser_capture"]["public_page_url_sha256"] != preflight["url_sha256"]
                || binding["browser_capture"]["screenshot_sha256"] != binding["image_sha256"]
            {
                return Err(bad("retained article screenshot preflight differs"));
            }
            for row in
                std::fs::read_dir(research).map_err(|_| bad("retained article receipt listing"))?
            {
                let row = row.map_err(|_| bad("retained article receipt entry"))?;
                if !row
                    .file_name()
                    .to_string_lossy()
                    .starts_with("public-research-source")
                    || !row.file_type().is_ok_and(|t| t.is_dir())
                {
                    continue;
                }
                let Ok(raw) = read_bounded(&row.path().join("source-receipt.json"), 256 * 1024)
                else {
                    continue;
                };
                let Ok(source) = std::str::from_utf8(&raw)
                    .map_err(|_| bad("article source UTF8"))
                    .and_then(parse_source_receipt)
                else {
                    continue;
                };
                let SourceLocation::PublicHttps { url } = &source.source else {
                    continue;
                };
                if preflight["url_sha256"] != hash(url.as_bytes())
                    || binding["canonical_source_receipt_sha256"]
                        != hash(
                            &serde_json::to_vec(&source)
                                .map_err(|_| bad("article receipt encoding"))?,
                        )
                {
                    continue;
                }
                let html = read_bounded(&row.path().join("source.bin"), 4 * 1024 * 1024)?;
                if verify_supplied_bytes(&source, Some(&html))? != ByteCheck::ByteIdentityMatches {
                    return Err(bad("retained article source bytes changed"));
                }
                verify_pixels(&source, &bytes, binding, "image/png")?;
                return Ok(("image/png".into(), bytes));
            }
            return Err(bad("retained public article screenshot source missing"));
        }
        if name.starts_with("browser-image-open-receipt")
            && name.ends_with(".json")
            && e.file_type().is_ok_and(|t| t.is_file())
        {
            let r = json_file(&p)?;
            if r["local_image"]["encoded_sha256"] != binding["image_sha256"] {
                continue;
            }
            if r["local_image"]["state"] != "ordinary_public_browser_screenshot_checked"
                || r["local_image"]["navigation_http_status"] != 200
                || r["original_image_bytes_acquired"] != false
            {
                return Err(bad("public screenshot provenance unavailable"));
            }
            let filename = r["screenshot_file"]
                .as_str()
                .filter(|s| {
                    s.starts_with("browser-selected-screenshot")
                        && s.ends_with(".png")
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
                })
                .ok_or_else(|| bad("screenshot filename"))?;
            let source = parse_source_receipt(&r["page_source_citation"].to_string())?;
            let bytes = read_bounded(&research.join(filename), 4 * 1024 * 1024)?;
            verify_pixels(&source, &bytes, binding, "image/png")?;
            return Ok(("image/png".into(), bytes));
        }
    }
    Err(bad("no exact retained public pixels for observed image"))
}
// Keep original PNG bytes and source receipts unchanged. Only transport may
// use a smaller lossless RGB8 representation; never resize or crop.
pub(crate) fn compact_rgb_png(
    raw: Vec<u8>,
    w: usize,
    h: usize,
    rgb: &[u8],
) -> Result<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Balanced);
        let mut writer = e.write_header().map_err(|_| bad("review PNG encoding"))?;
        writer
            .write_image_data(rgb)
            .map_err(|_| bad("review PNG re-encoding"))?;
        writer.finish().map_err(|_| bad("review PNG completion"))?;
    }
    if out.len() >= raw.len() {
        return Ok((raw, false));
    }
    let (ow, oh, orgb) = crate::reference_input::decode(&out)?;
    if (ow, oh) != (w, h) || orgb != rgb {
        return Err(bad("review PNG transport changed decoded pixels"));
    }
    Ok((out, true))
}

// A public source PNG may carry color-space metadata or other meaningful
// information; do not strip it. Compact only plain, decoded RGB8 PNGs.
fn plain_png(raw: &[u8]) -> bool {
    if !raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut pos = 8usize;
    while let Some(header) = raw.get(pos..pos.saturating_add(8)) {
        let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let Some(end) = pos.checked_add(12).and_then(|x| x.checked_add(len)) else {
            return false;
        };
        if end > raw.len() {
            return false;
        }
        match &header[4..8] {
            b"IHDR" | b"IDAT" => pos = end,
            b"IEND" => return len == 0 && end == raw.len(),
            _ => return false,
        }
    }
    false
}
fn review_reference_transport(
    media: &str,
    raw: Vec<u8>,
    binding: &Value,
) -> Result<(Vec<u8>, Value)> {
    let raw_sha = hash(&raw);
    let raw_bytes = raw.len();
    let (transport, reencoded) = if media == "image/png" && plain_png(&raw) {
        let (w, h, rgb) = crate::reference_input::decode(&raw)?;
        // read_reference verified the original receipt; independently retain
        // the exact decoded RGB and dimensions through the transport change.
        if binding["rgb_sha256"] != hash(&rgb) || binding["dimensions_px"] != json!([w, h]) {
            return Err(bad("public reference changed before transport"));
        }
        compact_rgb_png(raw, w, h, &rgb)?
    } else {
        (raw, false)
    };
    let meta = json!({"source_image_sha256":raw_sha,"source_image_bytes":raw_bytes,
        "media_type":media,"dimensions_px":binding["dimensions_px"],"decoded_rgb_sha256":binding["rgb_sha256"],
        "transport_image_sha256":hash(&transport),"transport_image_bytes":transport.len(),
        "lossless_reencoded":reencoded,"decoded_pixels_identical":true,"resampled":false});
    Ok((transport, meta))
}

fn review_preview_transport(
    raw: Vec<u8>,
    capture: &Value,
    report: &Value,
) -> Result<(Vec<u8>, Value)> {
    use crate::native_preview_capture::NativePreviewSpec;
    let view = capture
        .get("view")
        .and_then(Value::as_str)
        .unwrap_or("4view");
    let dimension = |key: &str| {
        capture[key]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| bad("native preview dimensions missing"))
    };
    let spec = NativePreviewSpec::new(view, dimension("width")?, dimension("height")?)?;
    let (w, h, rgb) = crate::reference_input::decode(&raw)?;
    if (w as u32, h as u32) != spec.dimensions()
        || report["views"] != spec.view()
        || report["width"] != w
        || report["height"] != h
        || report["bytes"] != raw.len()
    {
        return Err(bad(
            "native report, captured view and decoded raster differ",
        ));
    }
    let raw_sha = hash(&raw);
    let rgb_sha = hash(&rgb);
    let (transport, reencoded) = compact_rgb_png(raw, w, h, &rgb)?;
    if transport.len() > 4 * 1024 * 1024 {
        return Err(err(
            ErrorCode::LimitExceeded,
            "lossless native preview exceeds provider image limit; choose fewer native pixels",
        ));
    }
    let meta = json!({"view":view,"width":w,"height":h,"native_png_sha256":raw_sha,
        "decoded_rgb_sha256":rgb_sha,"transport_png_sha256":hash(&transport),"transport_png_bytes":transport.len(),
        "lossless_reencoded":reencoded,"decoded_pixels_identical":true,"resampled":false});
    Ok((transport, meta))
}
struct ColdReview {
    references: Vec<(String, Vec<u8>)>,
    preview: Vec<u8>,
    receipt: Value,
}
fn recovered_result(run: &Path, root: &Path, r: &Value, raw_receipt: &[u8]) -> Result<Value> {
    // The failed run remains failed. The actual separately published native
    // recovery must bind the exact prior receipt, candidate and physical batch.
    if r["native_draft"]["state"] != "isolated_execution_refused_or_failed"
        || r["native_draft"]["verified_native_draft_available"] != false
        || r["outcome"]["state"] != "prepared_draft"
    {
        return Err(bad(
            "recovered review requires the original failed native run",
        ));
    }
    let leaf = json_file(&root.join("agent-draft-result.json"))?;
    let v = &leaf["verified_recovery"];
    if leaf["schema"] != "tomoai.agent-isolated-draft/1"
        || v["prior_failed_receipt_sha256"] != hash(raw_receipt)
        || v["recovered_checkpoint_sha256"] != leaf["native_document"]["native_checkpoint_sha256"]
        || v["remote_model_replayed"] != false
        || v["geometry_regenerated"] != false
        || v["original_draft_unchanged"] != true
        || v["native_invocations_during_recovery_publication"] != 0
        || leaf["native_document"]["native_graph_verified"] != true
        || leaf["native_document"]["actual_native_document_written"] != true
        || leaf["binding"]["receipt_id"] != r["outcome"]["receipt_id"]
    {
        return Err(bad(
            "trusted recovery receipt does not bind original failed run",
        ));
    }
    let candidate = read_bounded(&root.join("agent-candidate.json"), 4 * 1024 * 1024)?;
    let binding = read_bounded(&root.join("agent-binding.json"), 4 * 1024 * 1024)?;
    if candidate != read_bounded(&run.join("draft/agent-candidate.json"), 4 * 1024 * 1024)?
        || binding != read_bounded(&run.join("draft/agent-binding.json"), 4 * 1024 * 1024)?
        || leaf["candidate_sha256"] != hash(&candidate)
        || strict_json_bounded(&candidate, 4 * 1024 * 1024)
            .map_err(|_| bad("recovered candidate JSON"))?
            != r["prepared_draft"]
        || strict_json_bounded(&binding, 4 * 1024 * 1024)
            .map_err(|_| bad("recovered binding JSON"))?
            != leaf["binding"]
    {
        return Err(bad(
            "recovered native draft differs from original prepared candidate",
        ));
    }
    let seed = read_bounded(
        &root.join("document/source.checkpoint.json"),
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES,
    )?;
    if v["source_checkpoint_sha256"] != hash(&seed)
        || seed
            != read_bounded(
                &run.join("draft/document/source.checkpoint.json"),
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES,
            )?
        || v["physical_batch_sha256"]
            != hash(&read_bounded(
                &root.join("document/document.batch.json"),
                16 * 1024 * 1024,
            )?)
        || v["native_receipt_sha256"]
            != hash(&read_bounded(
                &root.join("document/stage-000.stdout.json"),
                4 * 1024 * 1024,
            )?)
    {
        return Err(bad("recovered physical native evidence differs"));
    }
    Ok(leaf)
}
struct WorldProfileReview<'a> {
    attempt: &'a Path,
    successor: &'a Path,
    manifest_sha: &'a str,
    previous_facades: &'a [PathBuf],
}

fn load(
    run: &Path,
    capture: &Path,
    previous: &[PathBuf],
    recovered: Option<&Path>,
    profile: Option<WorldProfileReview<'_>>,
) -> Result<ColdReview> {
    let raw_receipt = read_bounded(&run.join("receipt.json"), 64 * 1024 * 1024)?;
    let r = strict_json_bounded(&raw_receipt, 64 * 1024 * 1024)
        .map_err(|_| bad("original run receipt JSON"))?;
    let top = &r["native_draft"];
    let (leaf, docroot) = if let Some(root) = recovered {
        (
            recovered_result(run, root, &r, &raw_receipt)?,
            root.to_path_buf(),
        )
    } else {
        match top["schema"].as_str() {
            Some("tomoai.agent-isolated-draft/1") => (top.clone(), run.join("draft")),
            Some("tomoai.parametric-building-isolated-result/1") => {
                (top["native_result"].clone(), run.join("draft/native"))
            }
            _ => return Err(bad("prior actual isolated native draft required")),
        }
    };
    if r["schema"] != "tomoai.compatible-agent-plan-run/1"
        || r["mode"] != "live_llm"
        || (recovered.is_none() && r["actual_geometry_generated"] != true)
        || r["public_image_vision_enabled"] != true
        || leaf["state"] != "isolated_native_document_verified"
        || leaf["project_write_authorized"] != false
        || leaf["binding"]["source_evidence"]["provisional_concept_only"] != true
        || json_file(&docroot.join("agent-draft-result.json"))? != leaf
    {
        return Err(bad("prior public concept/native receipt mismatch"));
    }
    let d = &leaf["native_document"];
    let cp = d["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("native checkpoint receipt absent"))?;
    let checkpoint = read_bounded(
        &docroot.join("document/master.checkpoint.json"),
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES,
    )?;
    if hash(&checkpoint) != cp {
        return Err(bad("native checkpoint changed"));
    }
    let original_cp = cp.to_owned();
    // Existing chain verifier cold-reconstructs the actual current graph, every
    // prior native transaction, source binding, subset and occurrence count.
    // Do not accept a caller-supplied successor or rerun the geometry commands.
    let mut profile_receipt = None;
    let (current_cp, current_rev, current_count, split_count, edit_count) = if let Some(profile) =
        profile
    {
        let manifest_raw =
            read_bounded(&profile.successor.join("seed-manifest.json"), 1024 * 1024)?;
        let mut verified = crate::reference_runner::component_split::load_world_profile_successor(
            &docroot,
            previous,
            profile.attempt,
            profile.successor,
            &manifest_raw,
            profile.manifest_sha,
        )?;
        let profile_result_sha256 = verified.receipt_sha256.clone();
        let profile_checkpoint_sha256 = verified.checkpoint_sha256.clone();
        let profile_proof = verified.controls["raw_material_proof"].clone();
        let profile_anchors = verified.controls["stationary_anchors"].clone();
        let mut facade_receipts = Vec::new();
        for prior in profile.previous_facades {
            verified = crate::reference_runner::component_split::facade_pattern::tapered::replay_verified_successor(verified, prior)?;
            facade_receipts.push(json!({"receipt_sha256":verified.receipt_sha256,"checkpoint_sha256":verified.checkpoint_sha256,"revision":verified.controls["revision"],"raw_material_proof":verified.controls["raw_material_proof"]}));
        }
        let head = &verified.controls;
        profile_receipt = Some(json!({
            "profile_result_sha256": profile_result_sha256,
            "profile_checkpoint_sha256": profile_checkpoint_sha256,
            "verified_facade_successors": facade_receipts,
            "retained_seed_manifest_sha256": profile.manifest_sha,
            "stationary_anchors": profile_anchors,
            "raw_material_proof": profile_proof,
            "advisory_only": true,
        }));
        (
            head["checkpoint_sha256"].clone(),
            head["revision"].clone(),
            head["world_occurrences_checked"].clone(),
            json!(null),
            json!(null),
        )
    } else if let Some(last) = previous.last() {
        let current = crate::reference_runner::component_split::inspect_chain(&docroot, previous)?;
        let last_raw = read_bounded(&last.join("result.json"), 4 * 1024 * 1024)?;
        let last_result = strict_json_bounded(&last_raw, 4 * 1024 * 1024)
            .map_err(|_| bad("invalid current successor receipt"))?;
        if current["receipt_sha256"] != hash(&last_raw)
            || current["checkpoint_sha256"] != last_result["successor_checkpoint_sha256"]
            || current["revision"] != last_result["successor_revision"]
        {
            return Err(bad("latest verified successor receipt changed"));
        }
        (
            current["checkpoint_sha256"].clone(),
            current["revision"].clone(),
            last_result["world_occurrences_checked"].clone(),
            current["verified_previous_splits"].clone(),
            current["verified_previous_edits"].clone(),
        )
    } else {
        (
            json!(cp),
            d["native_revision"].clone(),
            leaf["actual_occurrence_bounds_checked"].clone(),
            json!(0),
            json!(0),
        )
    };
    let c = json_file(&capture.join("complete.json"))?;
    let preview = read_bounded(
        &capture.join("preview.png"),
        crate::native_preview_capture::MAX_NATIVE_PREVIEW_PNG_BYTES as usize,
    )?;
    let report_raw = read_bounded(&capture.join("report.json"), 4 * 1024 * 1024)?;
    if c["schema"] != "tomoai.native-preview/1"
        || c["actual_carrier_started"] != true
        || c["project_write_authorized"] != false
        || c["checkpoint_sha256"] != current_cp
        || c["revision"] != current_rev
        || c["occurrence_count"] != current_count
        || c["png_sha256"] != hash(&preview)
        || c["png_bytes"] != preview.len()
        || c["report_sha256"] != hash(&report_raw)
    {
        return Err(bad("native preview does not belong to actual draft"));
    }
    let report = strict_json_bounded(&report_raw, 4 * 1024 * 1024)
        .map_err(|_| bad("native preview report JSON"))?;
    if report["ok"] != true
        || report["command"] != "render-exact"
        || report["body_count"] != current_count
        || report["profile"] != "bounded_native_document_translation_assembly"
    {
        return Err(bad(
            "native preview report does not describe current document",
        ));
    }
    let (preview, preview_transport) = review_preview_transport(preview, &c, &report)?;
    let receipts = r["public_image_vision_receipts"]
        .as_array()
        .filter(|x| !x.is_empty())
        .cloned()
        .unwrap_or_else(|| vec![r["public_image_vision_receipt"].clone()]);
    let mut refs = Vec::new();
    let mut bindings = Vec::new();
    let mut reference_transport = Vec::new();
    let mut unavailable = Vec::new();
    for observed in receipts {
        let candidate = &observed["qualitative_candidate"];
        let binding = &candidate["binding"];
        if observed["state"] != "reply_received"
            || observed["simulated"] != false
            || candidate["state"] != "model_suggested_qualitative_cues"
            || candidate["reply_sha256"] != observed["reply_sha256"]
            || binding["goal_sha256"] != leaf["binding"]["original_prompt_sha256"]
        {
            continue;
        }
        if refs.len() == 3 {
            break;
        }
        if bindings
            .iter()
            .any(|b: &Value| b["image_sha256"] == binding["image_sha256"])
        {
            continue;
        }
        if let Ok((media, raw)) = read_reference(&run.join("research"), binding) {
            let (transport, meta) = review_reference_transport(&media, raw, binding)?;
            refs.push((media, transport));
            reference_transport.push(meta);
            bindings.push(binding.clone());
        } else {
            unavailable.push(binding["image_sha256"].clone());
        }
    }
    if refs.is_empty() {
        return Err(bad(
            "no actual retained public reference image could be rechecked",
        ));
    }
    let mut receipt = json!({"schema":"tomoai.cold-public-draft-review/1","state":"prepared_local","reference_bindings":bindings,"reference_image_transport":reference_transport,"unavailable_reference_image_sha256":unavailable,"native_preview_sha256":c["png_sha256"],"native_preview_transport":preview_transport,"checkpoint_sha256":current_cp,"original_checkpoint_sha256":original_cp,"recovered_native_draft":recovered.is_some(),"prior_failed_receipt_sha256":leaf["verified_recovery"]["prior_failed_receipt_sha256"],"verified_previous_splits":split_count,"verified_previous_edits":edit_count,"revision":c["revision"],"occurrence_count":c["occurrence_count"],"project_write_authorized":false,"advisory_only":true,"automatic_replay_authorized":false});
    if let Some(profile_receipt) = profile_receipt {
        receipt["verified_world_profile_successor"] = profile_receipt;
        receipt["verified_previous_chain_entries"] = json!(previous.len());
    }
    Ok(ColdReview {
        references: refs,
        preview,
        receipt,
    })
}

impl CompatibleHost {
    /// Local preparation may be called with no credential; explicit execution
    /// is a new one-request public-photo comparison, never native editing.
    pub fn review_retained_public_draft(
        &mut self,
        run: &Path,
        capture: &Path,
        execute: bool,
    ) -> Result<Value> {
        self.review_retained_public_draft_chain(run, capture, &[], execute)
    }

    pub fn review_retained_public_draft_chain(
        &mut self,
        run: &Path,
        capture: &Path,
        previous: &[PathBuf],
        execute: bool,
    ) -> Result<Value> {
        self.review_retained_public_draft_with_recovery(run, capture, previous, None, execute)
    }
    pub fn review_retained_public_draft_with_recovery(
        &mut self,
        run: &Path,
        capture: &Path,
        previous: &[PathBuf],
        recovered: Option<&Path>,
        execute: bool,
    ) -> Result<Value> {
        self.review_retained_public_draft_internal(run, capture, previous, recovered, None, execute)
    }

    /// Review a verified local analytic profile successor; no native or provider replay.
    pub fn review_retained_public_world_profile(
        &mut self,
        run: &Path,
        capture: &Path,
        previous: &[PathBuf],
        recovered: Option<&Path>,
        attempt: &Path,
        successor: &Path,
        manifest_sha: &str,
        execute: bool,
    ) -> Result<Value> {
        self.review_retained_public_world_profile_chain(
            run,
            capture,
            previous,
            recovered,
            attempt,
            successor,
            manifest_sha,
            &[],
            execute,
        )
    }

    /// Advisory review of the current verified analytic chain, including any
    /// ordered tapered facade successors. No replay of native commands.
    pub fn review_retained_public_world_profile_chain(
        &mut self,
        run: &Path,
        capture: &Path,
        previous: &[PathBuf],
        recovered: Option<&Path>,
        attempt: &Path,
        successor: &Path,
        manifest_sha: &str,
        previous_facades: &[PathBuf],
        execute: bool,
    ) -> Result<Value> {
        self.review_retained_public_draft_internal(
            run,
            capture,
            previous,
            recovered,
            Some(WorldProfileReview {
                attempt,
                successor,
                manifest_sha,
                previous_facades,
            }),
            execute,
        )
    }

    fn review_retained_public_draft_internal(
        &mut self,
        run: &Path,
        capture: &Path,
        previous: &[PathBuf],
        recovered: Option<&Path>,
        profile: Option<WorldProfileReview<'_>>,
        execute: bool,
    ) -> Result<Value> {
        if self.run_started
            || self.config.provider.name() != "opencode-go"
            || self.config.model != "deepseek-v4.1-flash"
        {
            return Err(bad(
                "cold review requires fresh configured documented vision host",
            ));
        }
        let mut cold = load(run, capture, previous, recovered, profile)?;
        let view = &cold.receipt["native_preview_transport"];
        let description = if view["view"] == "4view"
            && view["width"] == 1200
            && view["height"] == 600
        {
            None
        } else {
            Some(format!("Native CAD {} view at {} × {} pixels; compare the visible architectural features, not an unrelated view. No dimension or survey inference.",
                view["view"].as_str().unwrap_or("selected"),view["width"],view["height"]))
        };
        let body = draft_review_body_with_view(
            &self.config,
            &cold.references,
            &cold.preview,
            description.as_deref(),
        )?;
        cold.receipt["request_sha256"] = json!(hash(&body));
        cold.receipt["request_bytes"] = json!(body.len());
        cold.receipt["provider_boundary_attempts"] = json!(0);
        cold.receipt["provider_http_receipts"] = json!([]);
        if !execute {
            return Ok(cold.receipt);
        }
        if !self.allow_text
            || !self.config.credential_ready()
            || self.cancel.is_cancelled()
            || verify_carrier(&self.curl, &self.curl_pin).is_err()
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "explicit cold public draft review/provider authorization required",
            ));
        }
        self.run_started = true;
        let raw = self.send_compatible_body(body, Instant::now() + Duration::from_secs(300), 8192);
        if let Some(r) = self.receipts.last_mut() {
            r["request_kind"] = json!("public_draft_visual_review");
        }
        cold.receipt["state"] = json!("observation_unavailable_no_replay");
        if let Ok(reply) = raw {
            cold.receipt["raw_reply_sha256"] = json!(hash(&reply));
            if let Some(v) = decode_draft_review(&reply) {
                cold.receipt["state"] = json!("review_received");
                cold.receipt["observation"] = v;
            } else {
                cold.receipt["state"] = json!("review_reply_invalid_no_replay");
            }
        }
        cold.receipt["provider_boundary_attempts"] = json!(self.receipts.len());
        cold.receipt["provider_http_receipts"] = json!(self.receipts);
        cold.receipt["total_reported_tokens"] = json!(self
            .receipts
            .iter()
            .any(|r| r["reported_usage"].is_object())
            .then_some(self.total_tokens));
        Ok(cold.receipt)
    }
}
