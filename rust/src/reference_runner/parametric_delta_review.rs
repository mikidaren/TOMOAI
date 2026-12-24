use super::*;

// The review is deterministic and local, not an authenticated desktop lease.
// All pins rebind at confirmation; same fresh destination may not be reused.
fn verify_current_capture(
    h: &mut EditHead,
    dir: &Path,
    complete_pin: &str,
    renderer_pin: &str,
) -> Result<Value> {
    if !dir.is_absolute()
        || fs::canonicalize(dir).map_err(|_| bad("capture directory missing"))? != dir
        || !dir.is_dir()
    {
        return Err(bad("canonical local capture directory required"));
    }
    if !matches!(fs::symlink_metadata(dir.join("complete.pending")), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err(bad("capture incomplete"));
    }
    let strict = |b: &[u8]| {
        crate::request::strict_json_bounded(b, 16384).map_err(|_| bad("strict capture receipt"))
    };
    let complete_bytes = pin_read(
        &mut h.pins,
        dir.join("complete.json"),
        16384,
        Some(complete_pin),
    )?;
    let complete = strict(&complete_bytes)?;
    let rev = h.doc["revision"]
        .as_u64()
        .ok_or_else(|| bad("current revision absent"))?;
    let cp = digest(&h.doc_raw);
    let count = h.plan["component_layout_plan"]["world_components"]
        .as_array()
        .ok_or_else(|| bad("current planned occurrences absent"))?
        .len();
    if !(1..=512).contains(&count)
        || complete["schema"] != "tomoai.native-preview/1"
        || complete["actual_carrier_started"] != true
        || complete["revision"].as_u64() != Some(rev)
        || complete["checkpoint_sha256"] != cp
        || complete["renderer_sha256"] != renderer_pin
        || complete["occurrence_count"].as_u64() != Some(count as u64)
        || [
            "execution_authorized",
            "model_egress_authorized",
            "project_write_authorized",
            "semantic_visual_match_verified",
            "per_view_camera_verified",
        ]
        .iter()
        .any(|k| complete[*k] != false)
    {
        return Err(bad("capture does not bind current isolated head"));
    }
    let checkpoint = pin_read(&mut h.pins, dir.join("checkpoint.json"), MAX_CP, Some(&cp))?;
    if checkpoint != h.doc_raw {
        return Err(bad("capture checkpoint differs"));
    }
    let report = pin_read(
        &mut h.pins,
        dir.join("report.json"),
        16384,
        Some(str_key(&complete, "report_sha256")?),
    )?;
    let report = strict(&report)?;
    let png = pin_read(
        &mut h.pins,
        dir.join("preview.png"),
        4 * 1024 * 1024,
        Some(str_key(&complete, "png_sha256")?),
    )?;
    let (w, height, _) = crate::reference_input::decode(&png)?;
    if (w, height) != (1200, 600)
        || complete["width"] != 1200
        || complete["height"] != 600
        || complete["png_bytes"].as_u64() != Some(png.len() as u64)
        || report["ok"] != true
        || report["command"] != "render-exact"
        || report["out"] != "preview.png"
        || report["chord_tolerance_m"].as_f64() != Some(0.001)
        || !report["assembly"]["model_instance_count"]
            .as_u64()
            .is_some_and(|n| (1..=512).contains(&n))
        || report["profile"] != "bounded_native_document_translation_assembly"
        || report["views"] != "4view"
        || report["gpu"] != false
        || report["width"] != 1200
        || report["height"] != 600
        || report["bytes"] != complete["png_bytes"]
        || report["body_count"].as_u64() != Some(count as u64)
        || report["assembly"]["occurrence_body_count"].as_u64() != Some(count as u64)
        || report["assembly"]["authored_material_body_count"].as_u64() != Some(count as u64)
        || report["assembly"]["hidden_body_count"] != 0
        || report["assembly"]["model_body_count"] != 0
    {
        return Err(bad("current capture render receipt differs"));
    }
    let started = pin_read(
        &mut h.pins,
        dir.join("started.json"),
        16384,
        Some(str_key(&complete, "started_sha256")?),
    )?;
    let started = strict(&started)?;
    let argv = json!([
        "render-exact",
        "checkpoint.json",
        "--out",
        "preview.png",
        "--input-format",
        "checkpoint",
        "--views",
        "4view",
        "--width",
        "1200",
        "--height",
        "600",
        "--chord-m",
        "0.001",
        "--bg",
        "light",
        "--assembly-view"
    ]);
    if started["schema"] != "tomoai.native-preview-started/1"
        || started["actual_carrier_started"] != false
        || started["checkpoint_sha256"] != cp
        || started["renderer_sha256"] != renderer_pin
        || started["revision"].as_u64() != Some(rev)
        || started["occurrence_count"].as_u64() != Some(count as u64)
        || started["invocation_argv"] != argv
        || started["invocation_argv_sha256"] != digest(&encode(&argv)?)
        || complete["invocation_argv_sha256"] != started["invocation_argv_sha256"]
    {
        return Err(bad("current capture invocation receipt differs"));
    }
    let spawned = pin_read(&mut h.pins, dir.join("spawned.json"), 16384, None)?;
    if strict(&spawned)? != json!({"actual_carrier_started":true}) {
        return Err(bad("capture launch receipt absent"));
    }
    // The actual renderer published empty stderr on all accepted captures.
    let stderr = pin_read(&mut h.pins, dir.join("stderr.txt"), 65536, None)?;
    if !stderr.is_empty() {
        return Err(bad("capture stderr is not empty"));
    }
    verify_all_pins(&h.pins)?;
    Ok(
        json!({"capture_complete_sha256":digest(&complete_bytes),"capture_png_sha256":digest(&png),"capture_report_sha256":complete["report_sha256"],"capture_started_sha256":complete["started_sha256"],"capture_spawned_sha256":digest(&spawned),"capture_stderr_sha256":digest(&stderr)}),
    )
}

fn prepare_review_inner(
    raw: &[u8],
    native: &Path,
    pin: &str,
    renderer_pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
) -> Result<(EditHead, AdvanceRequest, Value)> {
    if renderer_pin.len() != 64
        || !renderer_pin
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad("strict renderer SHA-256 required"));
    }
    let q = parse_advance_request(raw)?;
    if q.stages.len() >= 8
        || out.to_str().is_none()
        || capture.to_str().is_none()
        || !out.is_absolute()
        || out.file_name().is_none()
        || fs::symlink_metadata(out).is_ok()
    {
        return Err(bad("bounded fresh isolated review destination required"));
    }
    let dirs = verified_chain_dirs(&q.original, &q.stages)?;
    let parent = out
        .parent()
        .ok_or_else(|| bad("review output parent absent"))?;
    if fs::canonicalize(parent).map_err(|_| bad("review output parent missing"))? != parent
        || dirs.iter().any(|d| out.starts_with(d))
        || out.starts_with(capture)
        || capture.starts_with(out)
    {
        return Err(bad("review destination must be outside immutable inputs"));
    }
    // Any unexpected metadata failure refuses rather than assuming absence.
    if !matches!(fs::symlink_metadata(out),Err(e)if e.kind()==std::io::ErrorKind::NotFound) {
        return Err(bad("fresh review destination required"));
    }
    let mut h = load_verified_chain(
        &q.original,
        &q.stages,
        native,
        pin,
        q.schema == "tomoai.parametric-wall-advance/2",
    )?;
    let evidence = verify_current_capture(&mut h, capture, complete_pin, renderer_pin)?;
    let delta =
        crate::parametric_building::prepare_wall_seed_delta(&h.recipe, &h.plan, q.thickness_mm)?;
    let body = json!({"schema":"tomoai.wall-advance-review/1","advance_request_sha256":digest(raw),"head_revision":h.doc["revision"],"head_checkpoint_sha256":digest(&h.doc_raw),"head_plan_sha256":digest(&encode(&h.plan)?),"current_mm":h.plan["recipe"]["wall_thickness_mm"],"target_mm":q.thickness_mm,"selected_native_body_ids":delta.selected(),"changes_count":delta.selected().len(),"native_sha256":pin,"renderer_sha256":renderer_pin,"capture":evidence,"capture_dir_abs":capture,"destination_abs":out,"preview_scope":"current_head_only_target_plan_not_rendered","project_write_authorized":false,"execution_authorized":false,"single_undo":false});
    Ok((h, q, body))
}
pub(crate) fn prepare_wall_advance_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    renderer_pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
) -> Result<Value> {
    let (_, _, review) =
        prepare_review_inner(raw, native, pin, renderer_pin, capture, complete_pin, out)?;
    let sha = digest(&encode(&review)?);
    Ok(
        json!({"state":"isolated_parameter_review_only","review":review,"review_sha256":sha,"native_invocations":0,"execution_authorized":false}),
    )
}
pub(crate) fn confirm_wall_advance_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    renderer_pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    if !allow {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated reviewed parameter advance required",
        ));
    }
    let (h, q, review) =
        prepare_review_inner(raw, native, pin, renderer_pin, capture, complete_pin, out)?;
    if digest(&encode(&review)?) != review_pin {
        return Err(bad("review digest differs"));
    }
    let metadata = chain_metadata(&q.original, &q.stages);
    execute_delta(
        h,
        q.thickness_mm,
        native,
        pin,
        out,
        Some((raw, metadata)),
        Some(review),
    )
}
