//! Explicit source-selected conceptual variant. The host selects observations,
//! not numeric replacement values. Rebuild dependent geometry, retain original
//! data and refuse inconsistent station/plane constraints. No survey claims.
use crate::{
    reference_numeric_ledger::review_numeric_ledger,
    reference_session::plan_reference_session,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub const MAX_SOURCE_VARIANT_BYTES: usize = 12 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selector {
    source_id: String,
    source_sha256: String,
    number_byte_span: [usize; 2],
    role: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    base_session_json: String,
    base_session_sha256: String,
    ledger_json: String,
    ledger_sha256: String,
    envelope_length: Selector,
    envelope_width: Selector,
    portal_pitch: Selector,
    portal_count: Selector,
    column_count: Selector,
    envelope_mapping: String,
    station_mapping: String,
    anchor_policy: String,
}
fn observation<'a>(ledger: &'a Value, s: &Selector, role: &str) -> Result<&'a Value> {
    if s.role != role {
        return Err(bad("numeric selector role mismatch"));
    }
    let matches = ledger["observations"]
        .as_array()
        .ok_or_else(|| bad("ledger observations absent"))?
        .iter()
        .filter(|r| {
            r["source_id"] == s.source_id
                && r["source_sha256"] == s.source_sha256
                && r["number_byte_span"] == json!(s.number_byte_span)
                && r["role"] == s.role
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(bad("missing or ambiguous frozen observation"));
    }
    Ok(matches[0])
}
fn integer(v: &Value) -> Result<i64> {
    v.as_i64()
        .filter(|x| x.unsigned_abs() <= 100_000_000)
        .ok_or_else(|| bad("expected bounded integer"))
}
fn positive(v: &Value) -> Result<i64> {
    integer(v).and_then(|x| {
        if x > 0 && x <= 1_000_000 {
            Ok(x)
        } else {
            Err(bad("positive dimension required"))
        }
    })
}
fn report_value(v: &Value) -> Result<i64> {
    positive(&v["normalized_value"])
}
pub fn prepare_source_variant(bytes: &[u8]) -> Result<Value> {
    let q = strict_json_bounded(bytes, MAX_SOURCE_VARIANT_BYTES)
        .map_err(|_| bad("strict source variant request"))?;
    if !q.is_object() {
        return Err(bad("named source variant required"));
    }
    let r: Request = serde_json::from_value(q).map_err(|_| bad("invalid source variant"))?;
    if r.schema != "tomoai.reference-source-selected-variant/1"
        || r.base_session_sha256 != sha(r.base_session_json.as_bytes())
        || r.ledger_sha256 != sha(r.ledger_json.as_bytes())
        || r.envelope_mapping != "adjacent_dimension_pair_same_source_host_reviewed"
        || r.station_mapping != "portal_frames_as_x_stations_and_column_count_as_xy_grid_concept"
        || r.anchor_policy != "keep_left_station_fixed"
    {
        return Err(bad(
            "frozen inputs and explicit conceptual mappings required",
        ));
    }
    let base = plan_reference_session(r.base_session_json.as_bytes())?;
    if base["state"] != "partial_isolated_plan" {
        return Err(bad("valid original reference plan required"));
    }
    let ledger = review_numeric_ledger(r.ledger_json.as_bytes())?;
    let mut session = strict_json_bounded(
        r.base_session_json.as_bytes(),
        crate::reference_session::MAX_REFERENCE_SESSION_BYTES,
    )
    .map_err(|_| bad("invalid original session"))?;
    if session["evidence"]["subject"] != ledger["subject"] {
        return Err(bad("declared subject mismatch"));
    }
    let l = observation(&ledger, &r.envelope_length, "length")?;
    let w = observation(&ledger, &r.envelope_width, "width")?;
    let pitch = observation(&ledger, &r.portal_pitch, "portal_frame_pitch")?;
    let portals = observation(&ledger, &r.portal_count, "portal_frame_count")?;
    let columns = observation(&ledger, &r.column_count, "column_count")?;
    // Both envelope values must be in the adjacent same-source dimension pair.
    if l["source_id"] != w["source_id"]
        || l["source_sha256"] != w["source_sha256"]
        || l["epoch"] != w["epoch"]
        || l["datum"] != w["datum"]
        || r.envelope_length.number_byte_span[1] > r.envelope_width.number_byte_span[0]
        || r.envelope_width.number_byte_span[0] - r.envelope_length.number_byte_span[1] > 128
        || [l, w].iter().any(|v| {
            !matches!(
                v["entity_scope_hint"].as_str(),
                Some("scope_unresolved" | "building_envelope_lexical_context")
            )
        })
    {
        return Err(bad(
            "envelope pair not adjacent in same source or not building scope",
        ));
    }
    if pitch["source_id"] != portals["source_id"]
        || pitch["source_sha256"] != portals["source_sha256"]
        || pitch["epoch"] != portals["epoch"]
        || pitch["datum"] != portals["datum"]
    {
        return Err(bad(
            "portal spacing and count must reference same source scope",
        ));
    }
    let (length, depth, pitch_mm) = (report_value(l)?, report_value(w)?, report_value(pitch)?);
    let f = &session["evidence"]["frame"];
    let (old_length, old_depth, old_pitch) = (
        positive(&f["length_mm"])?,
        positive(&f["depth_mm"])?,
        positive(&f["supports"]["pitch_x_mm"])?,
    );
    let ox = integer(&f["origin_mm"][0])?;
    let oy = integer(&f["origin_mm"][1])?;
    let nx = positive(&f["supports"]["count_x"])?;
    let ny = positive(&f["supports"]["count_y"])?;
    if report_value(portals)? != nx
        || report_value(columns)?
            != nx
                .checked_mul(ny)
                .ok_or_else(|| bad("support grid overflow"))?
    {
        return Err(bad("reported counts do not match declared support mapping"));
    }
    let end = integer(&f["supports"]["first_origin_mm"][0])?
        .checked_add(
            (nx - 1)
                .checked_mul(pitch_mm)
                .ok_or_else(|| bad("station overflow"))?,
        )
        .and_then(|x| x.checked_add(positive(&f["supports"]["top_width_mm"]).ok()?))
        .ok_or_else(|| bad("station overflow"))?;
    if end > ox + length {
        return Err(bad(
            "source station footprint exceeds selected envelope; no anchor change",
        ));
    }
    let (old_roof, old_alignment) = (
        session["evidence"].get("roof_grid").cloned(),
        session["evidence"].get("roof_alignment").cloned(),
    );
    session["evidence"]["frame"]["length_mm"] = json!(length);
    session["evidence"]["frame"]["depth_mm"] = json!(depth);
    session["evidence"]["frame"]["supports"]["pitch_x_mm"] = json!(pitch_mm);
    let mut changed_faces = Vec::new();
    for face in session["evidence"]["facades"]
        .as_array_mut()
        .ok_or_else(|| bad("facades missing"))?
    {
        let p = &mut face["facade"];
        match p["orientation"].as_str() {
            Some("negative_y") => {
                if integer(&p["origin_mm"][0])? != ox || positive(&p["width_mm"])? != old_length {
                    return Err(bad("front plane does not span original envelope"));
                }
                p["width_mm"] = json!(length);
                changed_faces.push("front_width");
            }
            Some("positive_x") => {
                let y = integer(&p["origin_mm"][1])?;
                let offset = y - oy;
                if integer(&p["origin_mm"][0])? != ox + old_length
                    || offset < 0
                    || positive(&p["width_mm"])? != old_depth - offset
                    || depth <= offset
                {
                    return Err(bad(
                        "end plane does not match original envelope and retained return",
                    ));
                }
                p["origin_mm"][0] = json!(ox + length);
                p["width_mm"] = json!(depth - offset);
                changed_faces.push("end_origin_and_width");
            }
            _ => return Err(bad("unsupported source-variant plane")),
        }
    }
    if session["evidence"].get("roof_grid").cloned() != old_roof
        || session["evidence"].get("roof_alignment").cloned() != old_alignment
    {
        return Err(bad("roof source or alignment changed"));
    }
    let frame = &mut session["evidence"]["frame"];
    let claims = frame["claims"]
        .as_array_mut()
        .ok_or_else(|| bad("frame claims missing"))?;
    let refs = vec![
        ("variant-envelope-length", l),
        ("variant-envelope-width", w),
        ("variant-portal-pitch", pitch),
        ("variant-portal-count", portals),
        ("variant-column-count", columns),
    ];
    for (id, o) in &refs {
        if claims.iter().any(|c| c["id"] == *id) {
            return Err(bad("variant claim already used"));
        }
        claims.push(json!({"id":id,"basis":"reported","reference":format!("{} SHA {} number span {}",o["source_id"].as_str().unwrap(),o["source_sha256"].as_str().unwrap(),o["number_byte_span"]),"statement":format!("Reported lexical {} {} {}; no survey or scope certification.",o["role"].as_str().unwrap(),o["normalized_value"],o["normalized_unit"].as_str().unwrap())}));
    }
    claims.push(json!({"id":"variant-cross-source-mapping","basis":"explicit_concept_assumption","reference":"Explicit host selection of adjacent reported envelope and portal station role","statement":"Cross-source concept variant; anchor fixed, no verified common datum, structural layout or facade identity; preserves all other assumptions."}));
    let claim_refs = frame["claim_refs"]
        .as_array_mut()
        .ok_or_else(|| bad("claim refs missing"))?;
    for (id, _) in refs {
        claim_refs.push(json!(id));
    }
    claim_refs.push(json!("variant-cross-source-mapping"));
    let effective = session.to_string();
    let plan = plan_reference_session(effective.as_bytes())?;
    if plan["state"] != "partial_isolated_plan" {
        return Err(bad("source-selected variant plan not admitted"));
    }
    Ok(
        json!({"schema":"tomoai.reference-source-selected-variant-report/1","state":"source_selected_concept_candidate","base_session_sha256":r.base_session_sha256,"ledger_sha256":r.ledger_sha256,
 "changes":{"length_mm":[old_length,length],"depth_mm":[old_depth,depth],"portal_pitch_mm":[old_pitch,pitch_mm],"right_station_clearance_mm":ox+length-end,"facade_rederived":changed_faces},"selected_observations":[l,w,pitch,portals,columns],"base_component_count":base["component_count"],"component_count":plan["component_count"],"candidate_recesses":plan["protected_voids"].as_array().unwrap().len(),"effective_session_sha256":sha(effective.as_bytes()),"effective_session_json":effective,"local_only_contains_private_evidence":true,"original_geometry_unchanged":true,"roof_source_and_alignment_unchanged":true,"source_decisions_are_cross_source_concept_assumptions":true,"native_run_required":true,"execution_authorized":false}),
    )
}
