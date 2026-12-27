//! Host-only stage visual selection from the source-bound schedule. No model
//! paths and no unobserved / unoffered query image can enter a new stage.
use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
pub(crate) struct SelectedStageViews {
    pub images: Vec<(PathBuf, String)>,
    pub context: Value,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn pinned(row: &Value, path_key: &str, hash_key: &str, root: &Path) -> Result<(PathBuf, String)> {
    let p = PathBuf::from(
        row[path_key]
            .as_str()
            .ok_or_else(|| bad("retained visual path absent"))?,
    );
    let pin = row[hash_key]
        .as_str()
        .ok_or_else(|| bad("retained visual pin absent"))?
        .to_owned();
    let actual = fs::canonicalize(&p).map_err(|_| bad("retained visual unavailable"))?;
    if !actual.starts_with(root) || digest_file(&p, 4 * 1024 * 1024)? != pin {
        return Err(bad("retained visual bytes or owner differ"));
    }
    Ok((p, pin))
}
pub(crate) fn select_stage_views(
    level: &Value,
    scheduled: &Value,
    initial: &[(PathBuf, String)],
    context: &Value,
    schedule_root: &Path,
    reference_set: Option<&crate::cad_reference_set_reader::BoundReferenceSet>,
) -> Result<SelectedStageViews> {
    let root =
        fs::canonicalize(schedule_root).map_err(|_| bad("source schedule root unavailable"))?;
    let original = context["images"]
        .as_array()
        .ok_or_else(|| bad("initial source images absent"))?;
    if initial.is_empty()
        || original.len() != initial.len()
        || original
            .iter()
            .zip(initial)
            .any(|(o, (_, pin))| o["sha256"] != *pin)
    {
        return Err(bad("initial source context differs"));
    }
    let source_sha = context["source_sha256"]
        .as_str()
        .ok_or_else(|| bad("source pin absent"))?;
    let mut requested = vec![("plan", &level["plan_reference"])];
    for e in level["elevation_references"]
        .as_array()
        .into_iter()
        .flatten()
    {
        requested.push(("elevation_or_section", e));
    }
    let mut choices = Vec::<((PathBuf, String), Value)>::new();
    let mut chosen = BTreeSet::<String>::new();
    let mut unavailable = Vec::<Value>::new();
    let mut selected_crops = 0usize;
    let mut omitted = 0usize;
    let mut overview = original[0].clone();
    overview["original_image_index"] = json!(1);
    chosen.insert(initial[0].1.clone());
    choices.push((initial[0].clone(), overview));
    for (role, r) in requested {
        if r["kind"] == "initial_image" {
            if let Some(i) = r["image_index"]
                .as_u64()
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| usize::try_from(n).ok())
            {
                if let (Some((path, pin)), Some(meta)) = (initial.get(i), original.get(i)) {
                    if r["encoded_sha256"] == *pin && chosen.insert(pin.clone()) {
                        if choices.len() >= 6 {
                            omitted += 1;
                            continue;
                        }
                        let mut row = meta.clone();
                        row["original_image_index"] = json!(i + 1);
                        row["selected_schedule_role"] = json!(role);
                        row["source_view_role_verified"] = false.into();
                        choices.push(((path.clone(), pin.clone()), row));
                    }
                }
            }
            continue;
        }
        if r["kind"] == "reference_set_candidate" {
            let actual = reference_set.and_then(|set| {
                r["sheet_id"]
                    .as_str()
                    .and_then(|id| set.verified_sheet_image(id).ok())
            });
            if let Some((path, pin, mut meta)) = actual {
                if r["source_sha256"] == source_sha
                    && meta["source_sha256"] == source_sha
                    && meta["manifest_sha256"] == r["manifest_sha256"]
                    && meta["region_xy"] == r["region_xy"]
                    && pin == r["native_png_sha256"].as_str().unwrap_or("")
                {
                    if choices.len() >= 6 {
                        omitted += 1;
                        continue;
                    }
                    if chosen.insert(pin.clone()) {
                        meta["sha256"] = json!(pin);
                        meta["kind"] = json!("catalog_selected_native_crop");
                        meta["source_reference_receipt_id"] = r["receipt_id"].clone();
                        meta["source_catalog_row_index"] = r["row_index"].clone();
                        meta["source_observation_sha256"] = r["observation_sha256"].clone();
                        meta["selected_schedule_role"] = json!(role);
                        meta["visual_delivery_verified"] = false.into();
                        choices.push(((path, pin), meta));
                        selected_crops += 1;
                    }
                    continue;
                }
            }
            unavailable.push(json!({"sheet_id":r["sheet_id"],"reason":"selected_catalog_native_crop_unavailable"}));
            continue;
        }
        if r["kind"] != "cad_region" || r["observation_kind"] != "visual" {
            continue;
        }
        let found = scheduled["local_query_images"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| {
                v["source_sha256"] == source_sha
                    && r["source_sha256"] == source_sha
                    && v["native_png_sha256"] == r["native_png_sha256"]
                    && v["metadata"]["region_xy"] == r["region_xy"]
                    && v["provider_request_sha256"].is_string()
            });
        let Some(v) = found else {
            unavailable.push(json!({"receipt_id":r["receipt_id"],"native_png_sha256":r["native_png_sha256"],"reason":"selected_visual_not_retained_as_offered_bytes"}));
            continue;
        };
        // Both original native pixels and exact provider transport are pinned.
        let _native = pinned(v, "native_path", "native_png_sha256", &root)?;
        let (path, pin) = pinned(v, "transport_path", "transport_sha256", &root)?;
        if choices.len() >= 6 {
            omitted += 1;
            continue;
        }
        if chosen.insert(pin.clone()) {
            let mut meta = v["metadata"].clone();
            meta["sha256"] = json!(pin);
            meta["source_sha256"] = json!(source_sha);
            meta["source_reference_receipt_id"] = r["receipt_id"].clone();
            meta["source_observation_sha256"] = r["observation_sha256"].clone();
            meta["selected_schedule_role"] = json!(role);
            meta["source_view_role_verified"] = false.into();
            choices.push(((path, pin), meta));
            selected_crops += 1;
        }
    }
    if selected_crops == 0 {
        // No proven selected tight crop: keep existing broad source context.
        choices = initial
            .iter()
            .cloned()
            .zip(original.iter().enumerate().map(|(i, v)| {
                let mut v = v.clone();
                v["original_image_index"] = json!(i + 1);
                v
            }))
            .collect();
    }
    let mut stage_context = context.clone();
    stage_context["images"] = json!(choices
        .iter()
        .enumerate()
        .map(|(i, (_, v))| {
            let mut v = v.clone();
            v["image_index"] = json!(i + 1);
            v
        })
        .collect::<Vec<_>>());
    stage_context["selected_visual_scope"] = json!({"source_sha256":source_sha,"actual_image_count":choices.len(),"selected_tight_crop_count":selected_crops,"unavailable_selected_visuals":unavailable,"omitted_due_to_source_image_limit":omitted,"source_view_roles_verified":false,"measurement_verified":false});
    Ok(SelectedStageViews {
        images: choices.into_iter().map(|(p, _)| p).collect(),
        context: stage_context,
    })
}

/// Independent review sees the actual current builder crop only if a valid
/// provider delivery and the same-source native tool result both exist.
/// Keep this separate from the initial/reference inputs of later builder edits.
pub(crate) fn append_builder_review_visuals(
    references: &mut Vec<(PathBuf, String)>,
    context: &mut Value,
    result: &Value,
    source_root: &Path,
) {
    let Some(source) = context["source_sha256"].as_str().map(str::to_owned) else {
        return;
    };
    let Ok(root) = fs::canonicalize(source_root) else {
        return;
    };
    let Some(progress) =
        crate::desktop_reference_progress::read_dwg_reference_progress(source_root, &source)
    else {
        return;
    };
    let Some(queries) = progress["source_queries"].as_array() else {
        return;
    };
    let Some(images) = context["images"].as_array_mut() else {
        return;
    };
    if images.len() != references.len() {
        return;
    }
    for v in result["local_query_images"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if v["source_sha256"] != source || !v["provider_request_sha256"].is_string() {
            continue;
        }
        let Some(q) = queries.iter().find(|q| {
            q["native_png_sha256"] == v["native_png_sha256"]
                && q["region_xy"] == v["metadata"]["region_xy"]
                && q["receipt_id"].is_number()
        }) else {
            continue;
        };
        let Ok(_) = pinned(v, "native_path", "native_png_sha256", &root) else {
            continue;
        };
        let Ok((path, pin)) = pinned(v, "transport_path", "transport_sha256", &root) else {
            continue;
        };
        if references.iter().any(|(_, p)| p == &pin) {
            continue;
        }
        let mut meta = v["metadata"].clone();
        meta["sha256"] = json!(pin);
        meta["image_index"] = json!(references.len() + 1);
        meta["source_sha256"] = json!(source);
        meta["source_reference_receipt_id"] = q["receipt_id"].clone();
        meta["provider_request_sha256"] = v["provider_request_sha256"].clone();
        meta["source_view_role_verified"] = false.into();
        references.push((path, pin));
        images.push(meta);
    }
}

#[cfg(test)]
mod actual_catalog_plan_binding {
    use super::*;
    #[test]
    #[ignore = "actual retained owner source schedule/catalog, no provider or writes"]
    fn actual_retained_catalog_schedule_plan_selection() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_CATALOG_REPLAY_PROFESSIONAL").unwrap());
        let read = |p: &Path| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
        let schedule = read(&root.join("schedule.json"));
        let ctx = &schedule["source_observation"];
        let source = ctx["source_sha256"].as_str().unwrap();
        let contract = read(&root.join("resume-contract.json"));
        let source_root = root.join("schedule/cad-source");
        let set = crate::cad_reference_set_reader::BoundReferenceSet::load(
            &source_root.join("reference-set"),
            ctx["reference_set"]["manifest_sha256"].as_str().unwrap(),
            source,
            contract["native_sha256"].as_str().unwrap(),
        )
        .unwrap();
        let initial: Vec<_> = schedule["local_source_images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                (
                    PathBuf::from(v["path"].as_str().unwrap()),
                    v["sha256"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        let binding = json!({"cad_drawing":ctx,"images":ctx["images"].as_array().unwrap().iter().map(|x|json!({"image_index":x["image_index"],"encoded_sha256":x["sha256"]})).collect::<Vec<_>>()});
        let mut paths = fs::read_dir(source_root.join("turn-progress"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s == "json"))
            .collect::<Vec<_>>();
        paths.sort();
        let mut obs = Vec::<(u32, Value)>::new();
        let mut results = Vec::new();
        for p in paths {
            let v = read(&p);
            if v["event"] == "tool_finished" {
                if let Some(raw) = v["data"]["response"].as_str() {
                    if let Ok(reply) = serde_json::from_str::<Value>(raw) {
                        if let Some(id) = reply["id"].as_u64() {
                            let row = &reply["result"]["structuredContent"];
                            if row["source_sha256"] == source {
                                obs.push((id as u32, row.clone()));
                            }
                        }
                    }
                }
            }
            if v["event"] == "provider_finished" {
                if let Some(raw) = v["data"]["reply"].as_str() {
                    if let Ok(reply) = serde_json::from_str::<Value>(raw) {
                        if reply["type"] == "level_schedule" {
                            let reviewed = crate::architectural_intent::build_level_schedule(
                                &reply["levels"],
                                &binding,
                                &obs,
                                None,
                            );
                            let mut selected = Vec::new();
                            for l in reviewed["levels"].as_array().unwrap() {
                                let p = &l["plan_reference"];
                                if p["kind"] != "reference_set_candidate" {
                                    continue;
                                }
                                assert_eq!(p["visual_delivery_verified"], false);
                                assert!(l["registration"]["source_anchor_xy"].is_null());
                                assert_eq!(l["source_confirmation_required"], true);
                                let views = select_stage_views(
                                    l,
                                    &schedule,
                                    &initial,
                                    ctx,
                                    &root.join("schedule"),
                                    Some(&set),
                                )
                                .unwrap();
                                let crop = views.context["images"]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .find(|x| x["sheet_id"] == p["sheet_id"])
                                    .unwrap();
                                assert_eq!(crop["sha256"], p["native_png_sha256"]);
                                assert_eq!(crop["visual_delivery_verified"], false);
                                assert!(views.images.iter().any(|(path, sha)| *sha
                                    == p["native_png_sha256"].as_str().unwrap()
                                    && digest_file(path, 4 * 1024 * 1024).ok().as_ref()
                                        == Some(sha)));
                                selected.push(json!({"level_id":l["level_id"],"sheet_id":p["sheet_id"],"native_png_sha256":p["native_png_sha256"],"source_anchor_xy":l["registration"]["source_anchor_xy"],"builder_delivery_verified":false}));
                            }
                            assert_eq!(reviewed["ready_for_progressive_floor_stages"], false);
                            results.push(json!({"schedule_event_sequence":v["sequence"],"level_count":reviewed["levels"].as_array().unwrap().len(),"selected":selected}));
                        }
                    }
                }
            }
        }
        assert!(!results.is_empty());
        let expected = std::env::var("TOMOAI_CATALOG_REPLAY_EXPECTED_LEVELS")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(results
            .iter()
            .all(|r| r["selected"].as_array().unwrap().len() == expected));
        let out = PathBuf::from(std::env::var_os("TOMOAI_CATALOG_REPLAY_PROOF").unwrap());
        fs::write(out,serde_json::to_vec(&json!({"source_sha256":source,"actual_schedule_replay":results,"provider_calls":0,"geometry_written":false})).unwrap()).unwrap();
    }
}
