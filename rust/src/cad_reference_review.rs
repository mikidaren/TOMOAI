//! Advisory source-only review of actual local sheet/ROI observations.
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn current<'a>(results: &'a [(u32, Value)], id: u32, source: &Value) -> Option<&'a Value> {
    results
        .iter()
        .find(|(i, v)| *i == id && &v["source_sha256"] == source)
        .map(|(_, v)| v)
}
fn overlap(a: &Value, b: &Value) -> bool {
    let Some(a) = a.as_array().filter(|a| a.len() == 4) else {
        return false;
    };
    let Some(b) = b.as_array().filter(|b| b.len() == 4) else {
        return false;
    };
    let a = a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>();
    let b = b.iter().map(Value::as_f64).collect::<Option<Vec<_>>>();
    match (a, b) {
        (Some(a), Some(b)) => a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1],
        _ => false,
    }
}
fn observed_sheet(results: &[(u32, Value)], source: &Value, id: &str) -> Option<Value> {
    for (receipt, v) in results {
        if &v["source_sha256"] != source {
            continue;
        }
        if v["schema"] == "tomoai.dwg-reference-set-catalog/1" {
            if let Some(row) = v["sheets"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(std::iter::once(&v["overview"]))
                .find(|r| r["sheet_id"] == id)
            {
                return Some(
                    json!({"sheet_id":id,"catalog_receipt_id":receipt,"region_xy":row["region_xy"],"native_png_sha256":row["native_png_sha256"]}),
                );
            }
        }
        if v["kind"] == "visual" && v["reference_set"]["sheet_id"] == id {
            return Some(
                json!({"sheet_id":id,"visual_receipt_id":receipt,"region_xy":v["region_xy"],"native_png_sha256":v["image"]["native_png_sha256"]}),
            );
        }
    }
    None
}
pub(crate) fn action() -> Value {
    json!({"type":"reference_review","views":[{"sheet_id":"optional exact reference_set_catalog ID","visual_receipt_id":"optional actual visual cad_region receipt ID for that same sheet/ROI","role":"plan, elevation, section, detail, site_plan, drawing_context or unknown","level_labels":["optional nominal or lexical level labels; no measured claim"],"source_receipt_ids":["optional actual same-source regional evidence IDs"],"note":"optional uncertainty"}],"axis_receipt_ids":["optional actual compare_axis_candidates receipt IDs"],"unresolved":["remaining unknowns"]})
}
pub(crate) fn build(
    views: &[Value],
    axes: &[u32],
    unresolved: &[String],
    binding: &Value,
    results: &[(u32, Value)],
) -> Value {
    let source = &binding["cad_drawing"]["source_sha256"];
    let overview_id = binding["cad_drawing"]["reference_set"]["overview_sheet_id"].as_str();
    let mut reviewed = Vec::new();
    let mut matched_ids = BTreeSet::new();
    for v in views {
        let id = v["sheet_id"].as_str();
        let sheet = id.and_then(|id| observed_sheet(results, source, id));
        let visual_id = v["visual_receipt_id"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok());
        let candidate_visual = visual_id
            .and_then(|n| current(results, n, source))
            .filter(|r| r["kind"] == "visual" && r["image"]["native_png_sha256"].is_string());
        let visual =
            candidate_visual.filter(|r| id.is_none_or(|id| r["reference_set"]["sheet_id"] == id));
        let visual_sheet = visual.and_then(|v| v["reference_set"]["sheet_id"].as_str());
        let bound_id = sheet
            .as_ref()
            .and_then(|v| v["sheet_id"].as_str())
            .or(visual_sheet);
        if let Some(id) = bound_id {
            if Some(id) != overview_id {
                matched_ids.insert(id.to_owned());
            }
        }
        let region = sheet
            .as_ref()
            .map(|v| v["region_xy"].clone())
            .or_else(|| visual.map(|v| v["region_xy"].clone()))
            .unwrap_or(Value::Null);
        let mut source_refs = Vec::new();
        let mut unresolved_refs = Vec::new();
        let mut seen = BTreeSet::new();
        for n in v["source_receipt_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .filter_map(|n| u32::try_from(n).ok())
            .filter(|n| seen.insert(*n))
        {
            if let Some(r) = current(results, n, source).filter(|r| {
                r["schema"] == "tomoai.cad-region-evidence/1"
                    && r["kind"] != "visual"
                    && overlap(&r["region_xy"], &region)
            }) {
                source_refs.push(json!({"receipt_id":n,"kind":r["kind"],"evidence_kind":r["evidence_kind"],"source_region_xy":r["region_xy"],"spatial_relation":"raw_region_intersects_candidate_not_verified_correspondence"}))
            } else {
                unresolved_refs.push(n);
            }
        }
        let role = v["role"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "plan"
                        | "elevation"
                        | "section"
                        | "detail"
                        | "site_plan"
                        | "drawing_context"
                        | "unknown"
                )
            })
            .unwrap_or("unknown");
        let bound = sheet.is_some() || visual.is_some();
        let role = if bound { role } else { "unknown" };
        let levels = v["level_labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>();
        reviewed.push(json!({
            "sheet_id":bound_id,"declared_sheet_id":id,"sheet_identity":sheet,"visual_receipt_id":visual.map(|_|visual_id).flatten(),
            "visual_native_png_sha256":visual.map(|r|r["image"]["native_png_sha256"].clone()),"visual_provider_delivery_verified":false,
            "visual_reference_unresolved":visual_id.is_some() && visual.is_none(),
            "raw_region_xy":region,"role_candidate":role,"level_label_candidates":levels,"model_note":v["note"].as_str(),
            "source_references":source_refs,"unresolved_source_receipt_ids":unresolved_refs,
            "identity_bound":bound,"semantic_role_verified":false,"measurement_verified":false,"registration_verified":false
        }));
    }
    let mut axes_seen = BTreeSet::new();
    let mut axis_candidates = Vec::new();
    let mut unresolved_axes = Vec::new();
    for id in axes.iter().copied().filter(|id| axes_seen.insert(*id)) {
        if let Some(r) = current(results, id, source)
            .filter(|r| r["schema"] == "tomoai.cad-axis-registration-candidates/1")
        {
            axis_candidates.push(json!({"receipt_id":id,"state":r["state"],"source_curve_receipt_ids":r["source_receipt_ids"],"candidate_count":r["candidates"].as_array().map_or(0,Vec::len),"axis_family_match_count":r["axis_grid_fingerprint"]["family_match_count"],"physical_registration_verified":false,"measurement_verified":false}));
        } else {
            unresolved_axes.push(id)
        }
    }
    let mut groups = serde_json::Map::new();
    for (i, v) in reviewed
        .iter()
        .enumerate()
        .filter(|(_, v)| v["identity_bound"] == true)
    {
        for label in v["level_label_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let list = groups.entry(label.to_owned()).or_insert_with(|| json!([]));
            list.as_array_mut().expect("group list").push(json!(i + 1));
        }
    }
    let level_groups=groups.into_iter().map(|(label,view_indexes)|json!({"level_label_candidate":label,"view_indexes":view_indexes,"association_verified":false})).collect::<Vec<_>>();
    let bound_view_rows = reviewed
        .iter()
        .filter(|v| v["identity_bound"] == true)
        .count();
    let candidate_count = binding["cad_drawing"]["reference_set"]["candidate_count"].as_u64();
    json!({"schema":"tomoai.source-reference-review/1","source_sha256":source,"views":reviewed,"axis_candidates":axis_candidates,
        "unresolved_axis_receipt_ids":unresolved_axes,"level_groups":level_groups,"unresolved":unresolved,
        "actual_catalog_candidate_count":candidate_count,"catalog_candidate_ids_referenced":matched_ids.len(),"identity_bound_view_rows":bound_view_rows,
        "unreferenced_catalog_candidate_count":candidate_count.map(|n|n.saturating_sub(matched_ids.len() as u64)),
        "partial_result_allowed":true,"drawing_recognition_complete":false,"measurement_verified":false,"registration_verified":false,
        "actual_geometry_generated":false,"project_write_authorized":false})
}
