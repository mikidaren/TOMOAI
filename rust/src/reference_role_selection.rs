//! Source-role candidates for an architectural reference. Separate choosing
//! evidence from trusting its meaning or authorizing a geometry operation.
use crate::{
    ask::{ask, AskOutcome},
    evidence_reference_concept::{pair, same_scope, unique},
    goal::{GoalKind, GoalSource},
    public_source_acquisition::prepare_acquired_ledger,
    reference_numeric_ledger::{review_numeric_ledger, MAX_NUMERIC_LEDGER_BYTES},
    request::strict_json_bounded,
    source_receipt::parse_source_receipt,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

const ROLE_SPECS: [(&str, &[&str], &str); 4] = [
    (
        "envelope",
        &["length", "width"],
        "整体长宽采用哪份公开资料？",
    ),
    (
        "station",
        &["column_count", "portal_frame_count", "portal_frame_pitch"],
        "门架数量、柱数和间距采用哪份资料？",
    ),
    ("support", &["support_height"], "架空支撑高度采用哪份资料？"),
    (
        "terrace",
        &["slab_level_count", "roof_terrace_elevation"],
        "板层数量和露台标高采用哪份资料？",
    ),
];
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn span(v: &Value) -> Option<[u64; 2]> {
    serde_json::from_value(v["number_byte_span"].clone()).ok()
}
fn localized(rows: &[&Value]) -> bool {
    if rows.is_empty() {
        return false;
    }
    let spans = rows.iter().map(|v| span(v)).collect::<Option<Vec<_>>>();
    let Some(spans) = spans else { return false };
    let lo = spans.iter().map(|s| s[0]).min().unwrap();
    let hi = spans.iter().map(|s| s[1]).max().unwrap();
    hi >= lo && hi - lo <= 256 && rows.iter().all(|v| same_scope(rows[0], v))
}
fn role_supported(v: &Value, role: &str) -> bool {
    v["role"] == role
        && v["normalized_value"]
            .as_i64()
            .is_some_and(|n| n > 0 && n <= 1_000_000)
        && v["normalized_unit"]
            == if role.ends_with("_count") {
                "count"
            } else {
                "mm"
            }
        && match role {
            "length" | "width" => matches!(
                v["entity_scope_hint"].as_str(),
                Some("building_envelope_lexical_context" | "scope_unresolved")
            ),
            _ => v["entity_scope_hint"] == "named_component_or_structural_lexical_role",
        }
}
/// Input is original ledger, never a caller-authored report. Source labels and
/// positions come from the rechecked original receipt/text pairs.
pub fn review_reference_roles(prompt: &str, ledger_bytes: &[u8]) -> Result<Value> {
    if !matches!(ask(prompt).outcome,AskOutcome::GoalIntake{goal,..} if goal.goal_kind==GoalKind::ReferenceReconstruction&&goal.source==GoalSource::PublicResearch)
    {
        return Err(bad("public reference reconstruction goal required"));
    }
    let ledger = review_numeric_ledger(ledger_bytes)?;
    let raw = strict_json_bounded(ledger_bytes, MAX_NUMERIC_LEDGER_BYTES)
        .map_err(|_| bad("original ledger required"))?;
    let mut labels = BTreeMap::new();
    for s in raw["sources"]
        .as_array()
        .ok_or_else(|| bad("ledger sources"))?
    {
        let r = parse_source_receipt(
            s["receipt_json"]
                .as_str()
                .ok_or_else(|| bad("source receipt"))?,
        )?;
        labels.insert(
            r.source_id,
            json!({"publisher":r.publisher,"title":r.title,"source":r.source}),
        );
    }
    let rows = ledger["observations"]
        .as_array()
        .ok_or_else(|| bad("ledger observations"))?;
    let mut reports = Vec::new();
    let mut selectable = serde_json::Map::new();
    let mut question = None;
    for (group, roles, q) in ROLE_SPECS {
        let mut options = Vec::new();
        let mut incomplete = Vec::new();
        for (id, label) in &labels {
            let related = rows
                .iter()
                .filter(|o| o["source_id"] == *id && roles.iter().any(|r| role_supported(o, r)))
                .collect::<Vec<_>>();
            if related.is_empty() {
                continue;
            }
            let selected: Option<Vec<&Value>> = if group == "envelope" {
                pair(&ledger, id).ok().map(|(l, w)| vec![l, w])
            } else {
                roles.iter().map(|r| unique(&ledger, id, r).ok()).collect()
            };
            let selected = selected.filter(|s| {
                s.len() == roles.len()
                    && s.iter().all(|o| roles.iter().any(|r| role_supported(o, r)))
                    && localized(s)
            });
            if let Some(s) = selected {
                let scope_clear = group != "envelope"
                    || s.iter()
                        .all(|o| o["entity_scope_hint"] == "building_envelope_lexical_context");
                options.push(json!({"source_id":id,"label":label,"selected_observations":s,"all_eligible_observations":related,"scope_lexically_explicit":scope_clear,"meaning_not_verified":true}));
            } else {
                incomplete.push(json!({"source_id":id,"label":label,"observations":related,"reason":"incomplete_conflicting_or_nonlocal_role_group"}));
            }
        }
        // A partial source can still contradict an otherwise complete candidate.
        // Preserve the question, rather than treating missing companion roles as
        // permission to discard its contrary reported value.
        let partial_conflict = options.len() == 1
            && incomplete.iter().any(|src| {
                src["observations"].as_array().is_some_and(|obs| {
                    obs.iter().any(|o| {
                        options[0]["selected_observations"]
                            .as_array()
                            .is_some_and(|chosen| {
                                chosen.iter().any(|c| {
                                    c["role"] == o["role"]
                                        && c["normalized_value"] != o["normalized_value"]
                                })
                            })
                    })
                })
            });
        let state = match options.as_slice() {
            [] => "needs_evidence",
            [one] if one["scope_lexically_explicit"] == true && !partial_conflict => {
                selectable.insert(format!("{group}_source_id"), one["source_id"].clone());
                "unique_lexical_candidate"
            }
            _ => "needs_source_choice",
        };
        if state != "unique_lexical_candidate" && question.is_none() {
            question = Some(q);
        }
        reports.push(json!({"role_group":group,"required_roles":roles,"state":state,"options":options,"incomplete_or_conflicting_source_groups":incomplete,"partial_source_conflict":partial_conflict}));
    }
    // Preserve related, unbound lexical values instead of treating e.g.
    // building_depth as width or apartment/feature dimensions as whole.
    let excluded = rows
        .iter()
        .filter(|v| {
            matches!(
                v["role"].as_str(),
                Some(
                    "length"
                        | "width"
                        | "building_depth"
                        | "height"
                        | "floor_count"
                        | "level_count"
                )
            ) && (!role_supported(v, "length") && !role_supported(v, "width")
                || v["role"] == "building_depth")
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.reference-role-candidate-review/1","subject":ledger["subject"],"ledger_sha256":digest(ledger_bytes),
        "groups":reports,"proposed_unique_source_ids":selectable,"all_four_unique":question.is_none(),"next_question":question,
        "related_non_binding_observations":excluded,"source_truth_verified":false,"cross_source_common_datum_verified":false,
        "selection_is_not_execution_approval":true,"execution_authorized":false,"actual_model_calls":0,"actual_network_calls":0}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactRequest {
    schema: String,
    prompt: String,
    artifact_ledger: Value,
}
pub fn review_acquired_reference_roles(bytes: &[u8], root: &Path) -> Result<Value> {
    let r: ArtifactRequest = serde_json::from_value(
        strict_json_bounded(bytes, 256 * 1024).map_err(|_| bad("strict acquired role review"))?,
    )
    .map_err(|_| bad("invalid acquired role review"))?;
    if r.schema != "tomoai.acquired-reference-role-review/1" {
        return Err(bad("acquired role review schema"));
    }
    let ledger = prepare_acquired_ledger(r.artifact_ledger.to_string().as_bytes(), root)?;
    let raw = ledger["ledger_input_json"]
        .as_str()
        .ok_or_else(|| bad("artifact ledger raw missing"))?;
    let mut report = review_reference_roles(&r.prompt, raw.as_bytes())?;
    report["original_and_derived_bytes_rechecked"] = json!(true);
    Ok(report)
}
