//! Produce explicit per-source-plan envelope stages using actual architectural
//! finished levels and next structural datum. No guessed storey heights.
use crate::{
    dxf_sheet_registration::InventoryPin,
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    registration: PathBuf,
    registration_sha256: String,
    source_datums: PathBuf,
    source_datums_sha256: String,
    structural_level_table: PathBuf,
    structural_level_table_sha256: String,
    inventories: Vec<InventoryPin>,
    out: PathBuf,
    #[serde(default)]
    include_levels: BTreeSet<String>,
    #[serde(default)]
    support_component_receipts: Vec<Value>,
    #[serde(default)]
    adjustable_window_sill_concept_mm: Option<i64>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, pin: &str) -> Result<Value> {
    if !p.is_absolute() || digest_file(p, u64::MAX)? != pin {
        return Err(bad("envelope source receipt pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("envelope source receipt read"))?)
        .map_err(|_| bad("envelope source JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("envelope plan encoding"))?,
    )
    .map_err(|_| bad("envelope plan write"))
}
fn main_plan_title(text: &str, key: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if text.contains("楼梯") || lower.contains("stair") {
        return false;
    }
    if key.starts_with("floor_")
        && (text.contains("负") || text.contains("地下") || lower.contains("basement"))
    {
        return false;
    }
    crate::dxf_case_input::actual_plan_title_matches(text, key)
}
pub fn run_envelope_plan_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("envelope plan JSON"))?,
    )
    .map_err(|_| bad("envelope plan fields"))?;
    if req.schema != "tomoai.dxf-case-envelope-plan-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(bad("fresh envelope plan output required"));
    }
    let reg = read(&req.registration, &req.registration_sha256)?;
    let datum = read(&req.source_datums, &req.source_datums_sha256)?;
    let table = read(
        &req.structural_level_table,
        &req.structural_level_table_sha256,
    )?;
    let arch = req
        .inventories
        .iter()
        .find(|i| i.source_id == "architectural")
        .ok_or_else(|| bad("architectural source inventory required"))?;
    if reg["schema"] != "tomoai.dxf-sheet-registration/1"
        || datum["schema"] != "tomoai.local-source-vertical-datum-reconciliation/1"
        || datum["actual_structural_table_sha256"] != req.structural_level_table_sha256
        || datum["architectural_inventory_sha256"] != arch.inventory_sha256
        || datum["architectural_source_sha256"] != arch.source_sha256
        || table["source_sha256"] != datum["structural_source_sha256"]
        || table["inventory_sha256"] != datum["structural_inventory_sha256"]
    {
        return Err(bad(
            "same actual source datum and registration evidence required",
        ));
    }
    fs::create_dir(&req.out).map_err(|_| bad("new envelope plan directory"))?;
    let mut decisions = Vec::new();
    let mut count = 0usize;
    for z in datum["paired_architectural_structural_datums"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(key) = z["level_key"].as_str() else {
            continue;
        };
        if !req.include_levels.is_empty() && !req.include_levels.contains(key) {
            continue;
        }
        let mut decision =
            json!({"level_key":key,"actual_architectural_datum":z,"state":"unresolved"});
        if z["state"] != "nominal_source_datum_pair" {
            decisions.push(decision);
            continue;
        }
        let Some(ffl) = z["architectural_elevation_mm"].as_i64() else {
            decisions.push(decision);
            continue;
        };
        let scopes = reg["source_sheet_comparisons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| {
                s["source_id"] == arch.source_id
                    && s["source_sha256"] == arch.source_sha256
                    && s["inventory_sha256"] == arch.inventory_sha256
                    && s["comparison"]["nominal_mapping"].is_object()
                    && s["title_candidates"]
                        .as_array()
                        .and_then(|t| t.first())
                        .is_some_and(|t| {
                            let text = t["raw_text"].as_str().unwrap_or("");
                            main_plan_title(text, key)
                        })
            })
            .collect::<Vec<_>>();
        let intervals = table["consensus_interval_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                r["interval_key"] == key && r["state"] == "consistent_source_structural_interval"
            })
            .collect::<Vec<_>>();
        decision["candidate_scope_count"] = json!(scopes.len());
        decision["actual_structural_interval_count"] = json!(intervals.len());
        let ([scope], [iv]) = (scopes.as_slice(), intervals.as_slice()) else {
            decisions.push(decision);
            continue;
        };
        if iv["upper_elevation_m"]
            .as_f64()
            .is_none_or(|v| v * 1000. <= ffl as f64)
        {
            decisions.push(decision);
            continue;
        }
        let sel = json!({"source_id":arch.source_id,"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"owner_nominal_level_m":ffl as f64*0.001,
        "nominal_level_basis":"source_architectural_finished_floor_candidate","architectural_level_key":key,"logical_level_instance":format!("architectural_{key}"),
        "allowed_classes":["wall","door","window","curtain_wall"],"vertical_level_binding":{"mode":"owner_bottom_to_structure_top","lower_level_key":iv["lower_level_key"],"upper_level_key":iv["upper_level_key"]}});
        let draft = json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,"native_sha256":req.native_sha256,
        "out":req.out.join(format!("{key}-draft")),"sources":[],"vertical_rules":{},"allow_isolated_draft":true,"allow_nominal_band_end_closure":true,"join_overlapping_material":true,
        "native_append_stage":true,"nominal_quantization_max_residual_mm":0.5,
        "scoped_registration":{"registration":req.registration,"registration_sha256":req.registration_sha256,"inventories":req.inventories,
        "level_table_receipt":{"path":req.structural_level_table,"sha256":req.structural_level_table_sha256},
        "architectural_datum_receipt":{"path":req.source_datums,"sha256":req.source_datums_sha256},
        "support_component_receipts":req.support_component_receipts,"trim_new_walls_against_verified_rectangular_supports":!req.support_component_receipts.is_empty(),"selections":[sel]}});
        // Canonical level keys are numbers or a declared roof. Never use source text
        // as a file path.
        let safe = key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !safe {
            decisions.push(decision);
            continue;
        }
        let leaf = format!("{key}-request.json");
        save(&req.out.join(&leaf), &draft)?;
        decision["state"] = json!("source_envelope_selection_ready");
        decision["actual_scope"] = (*scope).clone();
        decision["actual_structural_interval"] = (*iv).clone();
        decision["request_leaf"] = json!(leaf);
        if let Some(sill) = req.adjustable_window_sill_concept_mm {
            if sill < 0 {
                return Err(bad("adjustable sill must be nonnegative"));
            }
            let mut proposal = draft;
            proposal["out"] = json!(req.out.join(format!("{key}-window-proposal-draft")));
            proposal["adjustable_window_sill_concept_mm"] = json!(sill);
            proposal["scoped_registration"]["selections"][0]["allowed_classes"] =
                json!(["window", "curtain_wall"]);
            let f = format!("{key}-window-proposal-request.json");
            save(&req.out.join(&f), &proposal)?;
            decision["separate_adjustable_window_proposal_request_leaf"] = json!(f);
        }
        count += 1;
        decisions.push(decision);
    }
    let result = json!({"schema":"tomoai.dxf-case-envelope-plan/1","state":if count>0{"source_envelope_selections_ready"}else{"unresolved"},"ready_stage_count":count,"source_datum_receipt_sha256":req.source_datums_sha256,
  "registration_sha256":req.registration_sha256,"actual_source_level_selections":decisions,"native_geometry_written":false,"provider_calls":0,"physical_registration_verified":false});
    save(&req.out.join("envelope-plan.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basement_and_stair_do_not_compete_with_main_floor() {
        assert!(main_plan_title("首层建筑平面图", "floor_1"));
        assert!(!main_plan_title("负一层平面图", "floor_1"));
        assert!(!main_plan_title("地下二层平面图", "floor_2"));
        assert!(!main_plan_title("楼梯二层平面图", "floor_2"));
    }
}
