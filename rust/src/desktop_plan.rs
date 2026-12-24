//! Thin AI-side contract. Correlation identifiers are for transport only;
//! no project, CAD entity, selection, revision, preview lease or approval
//! is accepted or emitted as a trusted authority by TOMOAI.
use crate::{
    ask::{ask, AskOutcome, LocalIntent},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
pub const MAX_INPUT: usize = 16 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Req {
    schema: String,
    request_id: String,
    input: String,
}
pub fn review(bytes: &[u8]) -> Result<Value> {
    let bad = || {
        Fault::new(
            ErrorCode::InvalidIntent,
            "strict desktop plan packet required",
        )
    };
    let v = strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad())?;
    if !v.is_object() {
        return Err(bad());
    }
    let r: Req = serde_json::from_value(v).map_err(|_| bad())?;
    if r.schema != "tomoai.desktop-plan/1"
        || r.request_id.is_empty()
        || r.request_id.len() > 80
        || !r
            .request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || r.input.is_empty()
        || r.input.len() > 4096
    {
        return Err(bad());
    }
    let a = ask(&r.input);
    let handoff = match &a.outcome {
        AskOutcome::LocalProposal {
            intent: LocalIntent::SimpleBox { .. },
            ..
        } => "single_box_requires_native_host_admission",
        AskOutcome::LocalProposal {
            intent: LocalIntent::BuildingParameter { .. },
            ..
        } => "isolated_parameter_requires_selected_draft_review",
        AskOutcome::LocalProposal { .. } => "other_local_intent_host_binding_not_this_contract",
        AskOutcome::GoalIntake { .. } => "goal_workflow_planning_only",
        _ => "review_or_clarification_only",
    };
    Ok(
        json!({"schema":"tomoai.desktop-plan-result/1","request_id":r.request_id,"ask":a,"handoff":handoff,
 "correlation_only_not_authority":true,"host_binding_present":false,"native_preview_present":false,"execution_authorized":false,"actual_geometry_generated":false}),
    )
}
pub fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["schema","request_id","input"],"properties":{"schema":{"const":"tomoai.desktop-plan/1"},"request_id":{"type":"string","minLength":1,"maxLength":80,"pattern":"^[A-Za-z0-9_-]+$"},"input":{"type":"string","minLength":1,"maxLength":4096}}})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_packet_has_only_typed_box_and_no_binding() {
        let r = review(
            br#"{"schema":"tomoai.desktop-plan/1","request_id":"local-123","input":"box 4x2x3m"}"#,
        )
        .unwrap();
        assert_eq!(r["request_id"], "local-123");
        assert_eq!(r["handoff"], "single_box_requires_native_host_admission");
        assert_eq!(
            r["ask"]["outcome"]["intent"],
            json!({"operation":"simple_box","width_m":4.0,"depth_m":2.0,"height_m":3.0})
        );
        for k in [
            "host_binding_present",
            "native_preview_present",
            "execution_authorized",
            "actual_geometry_generated",
        ] {
            assert_eq!(r[k], false);
        }
    }
    #[test]
    fn stale_or_malformed_authority_is_not_admitted_and_compound_has_no_box() {
        for extra in [
            json!({"project_revision":3}),
            json!({"body_id":"x"}),
            json!({"confirmation":true}),
            json!({"model_output":"Box 4 2 3"}),
        ] {
            let mut r =
                json!({"schema":"tomoai.desktop-plan/1","request_id":"x","input":"box 4x2x3m"});
            r.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(review(r.to_string().as_bytes()).is_err());
        }
        let r=review(br#"{"schema":"tomoai.desktop-plan/1","request_id":"x","input":"box 4x2x3m then move it"}"#).unwrap();
        assert_ne!(r["handoff"], "single_box_requires_native_host_admission");
    }
}
