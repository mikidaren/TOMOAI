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
