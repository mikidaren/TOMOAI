//! Explicit local isolated bay-width proposal and confirmed single successor.
use super::*;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BayWidthRequest {
    schema: String,
    original: OriginalAnchor,
    stages: Vec<PinnedStage>,
    expected_width_mm: i64,
    target_width_mm: i64,
    frame_station_policy: String,
}
fn parse(raw: &[u8]) -> Result<BayWidthRequest> {
    let v = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict bay width request required"))?;
    if !v.is_object()
        || !v["original"].is_object()
        || !v["stages"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named original and stage records required"));
    }
    let q: BayWidthRequest =
        serde_json::from_value(v).map_err(|_| bad("invalid bay width edit fields"))?;
    if q.schema != "tomoai.parametric-bay-width-request/1" || q.stages.len() >= 8 {
        return Err(bad("bounded explicit history required"));
    }
    Ok(q)
}
fn review_record(
    raw: &[u8],
    h: &EditHead,
    q: &BayWidthRequest,
    pin: &str,
    out: &Path,
) -> Result<(
    crate::parametric_building::WallSeedDelta,
    Value,
    Value,
    Value,
)> {
    let delta = crate::parametric_building::prepare_bay_width_seed_delta(
        &h.recipe,
        &h.plan,
        q.expected_width_mm,
        q.target_width_mm,
        &q.frame_station_policy,
    )?;
    let source = graph(&h.doc)?;
    let mut expected = source.clone();
    let mut edits = Vec::new();
    append_floor_moves(source, &mut expected, &mut edits, delta.moves())?;
    let action = json!({"parameter":"bay_width","from_mm":q.expected_width_mm,"to_mm":q.target_width_mm,"scope":"all_building_bays_fixed_frame_stations","frame_station_policy":q.frame_station_policy});
    let meta = chain_metadata(&q.original, &q.stages);
    let review = json!({"schema":"tomoai.parametric-bay-width-review/1","state":"isolated_parameter_plan_review_required","request_sha256":digest(raw),"source_plan_sha256":digest(&encode(&h.plan)?),"source_checkpoint_sha256":digest(&h.doc_raw),"source_revision":h.doc["revision"],"next_plan_sha256":digest(&encode(delta.next())?),"selected_seed_plan_sha256":digest(&encode(delta.stage())?),"selected_seed_count":delta.selected().len(),"selected_body_ids":delta.selected(),"root_translation_mm":delta.moves(),"moved_root_count":delta.moves().len(),"native_edit_count":delta.selected().len()+edits.len(),"parameter_edit":action,"native_cli_sha256":pin,"fresh_output_path":out,"predecessor_chain":meta,"actual_native_successor_generated":false,"visual_preview_verified":false,"execution_authorized":false,"project_write_authorized":false,"model_calls":0});
    Ok((delta, action, meta, review))
}

fn checked(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<(
    EditHead,
    crate::parametric_building::WallSeedDelta,
    Value,
    Value,
    Value,
)> {
    let q = parse(raw)?;
    if !native.is_absolute()
        || !out.is_absolute()
        || out.to_str().is_none()
        || !matches!(fs::symlink_metadata(out),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("pinned native and fresh isolated output required"));
    }
    let dirs = verified_chain_dirs(&q.original, &q.stages)?;
    let parent = out.parent().ok_or_else(|| bad("output parent required"))?;
    if fs::canonicalize(parent).map_err(|_| bad("output parent unavailable"))? != parent
        || dirs.iter().any(|p| out.starts_with(p))
    {
        return Err(bad("output outside immutable predecessors required"));
    }
    let h = load_verified_chain(&q.original, &q.stages, native, pin, true)?;
    if h.doc["cursor"].as_u64() != h.doc["edits"].as_array().map(|a| a.len() as u64) {
        return Err(bad("source history must be at head"));
    }
    let (delta, action, meta, review) = review_record(raw, &h, &q, pin, out)?;
    verify_all_pins(&h.pins)?;
    Ok((h, delta, action, meta, review))
}
pub(crate) fn prepare_bay_width_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let (_, _, _, _, r) = checked(raw, native, pin, out)?;
    Ok(json!({"review_sha256":digest(&encode(&r)?),"review":r,"execution_authorized":false}))
}
pub(crate) fn confirm_bay_width_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    if !allow {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated bay width edit confirmation required",
        ));
    }
    let (h, delta, action, meta, review) = checked(raw, native, pin, out)?;
    if digest(&encode(&review)?) != review_pin {
        return Err(Fault::new(ErrorCode::Stale, "bay width review changed"));
    }
    execute_seed_delta(
        h,
        delta,
        Some(action),
        native,
        pin,
        out,
        Some((raw, meta)),
        Some(review),
    )
}

/// Recompute the exact numeric review and selected seed plan from the cold
/// predecessor. The ordinary shared history verifier still checks all archives.
pub(super) fn verify_prior_bay_width(
    h: &mut EditHead,
    s: &PinnedStage,
    r: &Value,
    a: &OriginalAnchor,
    prefix: &[PinnedStage],
    native_pin: &str,
) -> Result<crate::parametric_building::WallSeedDelta> {
    let request_pin = str_key(r, "advance_request_sha256")?;
    let raw = pin_read(
        &mut h.pins,
        s.dir.join("advance-request.json"),
        32768,
        Some(request_pin),
    )?;
    let q = parse(&raw)?;
    if &q.original != a || q.stages.as_slice() != prefix {
        return Err(bad("bay width predecessor request differs"));
    }
    let (delta, action, meta, review) = review_record(&raw, h, &q, native_pin, &s.dir)?;
    if r["parameter_edit"] != action
        || r["verified_predecessor_chain"] != meta
        || r["confirmed_review"] != review
        || r["confirmed_review_sha256"] != digest(&encode(&review)?)
    {
        return Err(bad("bay width predecessor review differs"));
    }
    Ok(delta)
}
