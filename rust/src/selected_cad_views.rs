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
