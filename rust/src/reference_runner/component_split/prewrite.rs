//! Known local split geometry review. No native process, directory creation,
//! host IDs, or authority. Non-split decisions stay on their existing routes.
use super::*;
use crate::types::Fault;

pub(crate) struct SplitGeometryReview {
    pub(crate) public: Value,
    pub(crate) fault: Option<Fault>,
}
/// A strict provider decision and an actual selected logical control are required
/// before a geometry failure can be considered correctable.
pub(crate) fn review(raw: &[u8], controls: &Value) -> Result<Option<SplitGeometryReview>> {
    let d: Decision = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict split decision JSON"))?,
    )
    .map_err(|_| bad("one split decision or stop required"))?;
    let Decision::SplitRectMember {
        prototype,
        part,
        parts,
    } = d
    else {
        return Ok(None);
    };
    let c = rows(&controls["controls"])?
        .iter()
        .find(|c| c["prototype"] == prototype && c["part"] == part)
        .ok_or_else(|| bad("selected logical part absent"))?;
    let actual_size = mm(&c["size_mm"])?;
    let fault = boxes(&parts, actual_size).err();
    // The first reply remains exact in the local receipt; the corrective
    // model frame needs only the selected public dimensions and bounded rows.
    let shown = parts.iter().take(64).collect::<Vec<_>>();
    let public = json!({"prototype":prototype,"part":part,"current_size_mm":actual_size,"references_relative_to_selected_box_minimum":true,"affected_occurrences":c["occurrence_count"],"submitted_part_count":parts.len(),"submitted_parts":shown,"submitted_parts_truncated":parts.len()>64,"geometry_error":fault,"native_started":false,"source_write_performed":false});
    Ok(Some(SplitGeometryReview { public, fault }))
}

/// Bounded immutable local receipt of the accepted typed profile. The sibling
/// belongs to this caller-selected isolated attempt, not the source document.
/// This is intentionally before the native output directory is reserved.
pub(crate) fn retain_profile_attempt(out: &Path, round: usize, request: &Value) -> Result<Value> {
    let mut leaf = out
        .file_name()
        .ok_or_else(|| bad("isolated profile output leaf required"))?
        .to_os_string();
    leaf.push(format!(".profile-attempt-{round:02}.json"));
    let path = out.with_file_name(leaf);
    let request_bytes = encode(request)?;
    let receipt = json!({"schema":"tomoai.bound-world-profile-attempt/1","attempt":round,
        "request":request,"request_sha256":digest(&request_bytes),
        "native_started_at_binding":false,"project_write_authorized":false});
    let bytes = encode(&receipt)?;
    write_new(&path, &bytes)?;
    Ok(json!({"state":"profile_request_bound","request":request,
        "attempt_artifact":path,"attempt_sha256":digest(&bytes),"native_started_at_binding":false}))
}

/// Only the exact, known all-identity nominal station proposal is correctable.
/// Individual unchanged tiers are legitimate anchors, not a rejection.
pub(crate) fn profile_all_noop(request: &Value, controls: &Value) -> Result<bool> {
    let ins = rows(&request["instances"])?;
    let stations = rows(&request["stations"])?;
    if stations.len() != ins.len() + 1 {
        return Err(bad("bound profile stations missing"));
    }
    let available = rows(&controls["tier_nominal_controls"])?;
    for (i, name) in ins.iter().enumerate() {
        let tier = available
            .iter()
            .find(|c| c["instance"] == *name)
            .ok_or_else(|| bad("bound profile tier absent"))?;
        let lo = mm(&tier["world_nominal_bounds_mm"]["min_mm"])?;
        let size = mm(&tier["source_extent_mm"])?;
        for s in [&stations[i], &stations[i + 1]] {
            if s["origin_xy_mm"] != json!([lo[0], lo[1]])
                || s["size_xy_mm"] != json!([size[0], size[1]])
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
