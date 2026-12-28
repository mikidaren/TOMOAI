//! Host-only selection of actual prior editable Block definitions. New floor
//! recipes are compiled normally; the native append verifies exact reuse.
use super::*;
use crate::reference_document_assembly::uid;

pub(crate) fn expand_selected_reuse(
    scope: &Value,
    ids: &[String],
    layout: &mut Value,
) -> Result<Value> {
    let catalog = rows(&scope["reuse_catalog"], "reuse catalog")?;
    let mut seen = BTreeSet::new();
    if ids.is_empty() || ids.len() > 16 || ids.iter().any(|i| !seen.insert(i.clone())) {
        return Err(bad("explicit distinct prior definition IDs required"));
    }
    let mut selected = Vec::new();
    for id in ids {
        selected.push(
            catalog
                .iter()
                .find(|r| r["definition_id"] == *id)
                .ok_or_else(|| bad("selected Block is not an accepted prior-floor definition"))?,
        );
    }
    let ns = selected[0]["building_key"]
        .as_str()
        .ok_or_else(|| bad("prior definition namespace"))?;
    if selected.iter().any(|r| r["building_key"] != ns) {
        return Err(bad(
            "one stage may reuse definitions from one prior building namespace",
        ));
    }
    if layout["schema"] != "tomoai.component-layout/1" {
        return Err(bad(
            "explicit Block reuse currently requires orthogonal component_layout",
        ));
    }
    // A supplied recipe may add independent new prototypes; it cannot override
    // the selected canonical one or change its material/geometry by guessing.
    let prototypes = layout["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("floor prototype list"))?;
    for row in &selected {
        let p = &row["prototype"];
        if prototypes.iter().any(|q| q["key"] == p["key"]) {
            return Err(bad(
                "omit the selected reused prototype recipe; host supplies it exactly",
            ));
        }
        prototypes.push(p.clone());
    }
    let materials = layout["materials"]
        .as_array_mut()
        .ok_or_else(|| bad("floor material list"))?;
    for row in &selected {
        for m in rows(&row["materials"], "prior materials")? {
            if let Some(existing) = materials.iter().find(|r| r["key"] == m["key"]) {
                if existing != m {
                    return Err(bad("reused prototype material differs"));
                }
            } else {
                materials.push(m.clone());
            }
        }
    }
    let instances = rows(&layout["instances"], "floor instances")?;
    if selected.iter().any(|r| {
        !instances
            .iter()
            .any(|i| i["prototype"] == r["prototype_key"])
    }) {
        return Err(bad(
            "each selected reused Block must have a new floor occurrence",
        ));
    }
    layout["building_key"] = json!(ns);
    Ok(
        json!({"definition_ids":ids,"building_key":ns,"prototype_keys":selected.iter().map(|r|r["prototype_key"].clone()).collect::<Vec<_>>() }),
    )
}

/// The recipe is the same-run accepted input, not reverse engineering native
/// geometry. Only definitions whose exact canonical UUID appears in the verified
/// authored source graph can become catalog rows. No recipe on non-orthogonal
/// or grouped-revised stages means no newly offered reuse candidates.
pub(super) fn catalog_rows(
    draft: &Path,
    candidate: &Value,
    result: &Value,
    graph: &Value,
) -> Result<Vec<Value>> {
    let path = draft.join("accepted-layout-recipe.json");
    if !path.exists() {
        return Ok(vec![]);
    }
    let raw = read_bounded(&path, crate::component_layout::MAX_INPUT)?;
    if result["binding"]["arguments_sha256"] != digest(&raw)
        || crate::component_layout::prepare_component_layout(&raw)? != *candidate
    {
        return Err(bad("accepted floor reuse recipe differs"));
    }
    let mut recipe: Value =
        serde_json::from_slice(&raw).map_err(|_| bad("accepted reuse recipe"))?;
    if recipe["module_repeat"].is_object()
        || recipe["hosted_door_families"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
        || recipe["curtain_wall_families"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
        || recipe["railing_families"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
        || recipe["hosted_window_families"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
    {
        return Ok(vec![]);
    }
    crate::component_layout::expand_prototype_variants(&mut recipe)?;
    let ns = recipe["building_key"]
        .as_str()
        .ok_or_else(|| bad("recipe namespace"))?;
    let definitions = row_map(graph, "definitions")?;
    let mats = rows(&recipe["materials"], "recipe materials")?;
    let mut catalog = Vec::new();
    for p in rows(&recipe["prototypes"], "recipe prototypes")? {
        let key = p["key"]
            .as_str()
            .ok_or_else(|| bad("recipe prototype key"))?;
        let definition_id = uid(ns, "definition", key);
        if !definitions.contains_key(&definition_id) {
            continue;
        }
        let used = rows(&p["parts"], "prototype parts")?
            .iter()
            .filter_map(|r| r["material"].as_str())
            .collect::<BTreeSet<_>>();
        let materials = mats
            .iter()
            .filter(|r| r["key"].as_str().is_some_and(|k| used.contains(k)))
            .cloned()
            .collect::<Vec<_>>();
        if materials.len() != used.len() {
            continue;
        }
        catalog.push(json!({"definition_id":definition_id,"building_key":ns,"prototype_key":key,"prototype":p,"materials":materials,"source_world_instances":recipe["instances"].as_array().into_iter().flatten().filter(|i|i["prototype"]==key).map(|i|json!({"key":i["key"],"origin_mm":i["origin_mm"]})).collect::<Vec<_>>()}));
    }
    Ok(catalog)
}

pub(super) fn selected(result: &Value, old: Option<&FloorHead>) -> Result<BTreeSet<String>> {
    let v = &result["binding"]["source_evidence"]["floor_reuse_definition_ids"];
    if v.is_null() {
        return Ok(BTreeSet::new());
    }
    let mut ids = BTreeSet::new();
    let old = old.ok_or_else(|| bad("cannot reuse definitions before an approved first floor"))?;
    if !old.accepted {
        return Err(bad("prior floor not accepted for reuse"));
    }
    for id in rows(v, "explicit reuse IDs")? {
        let id = id.as_str().ok_or_else(|| bad("reused definition ID"))?;
        if !ids.insert(id.to_owned()) || !old.reuse_catalog.iter().any(|r| r["definition_id"] == id)
        {
            return Err(bad("reuse ID is not an accepted prior definition"));
        }
    }
    Ok(ids)
}
pub(super) fn reused_row(key: &str, row: &Value, reuse: &BTreeSet<String>) -> bool {
    let selected = |v: &Value| v.as_str().is_some_and(|s| reuse.contains(s));
    match key {
        "definitions" => selected(&row["id"]),
        "objects" | "instances" => {
            row["owner"]["kind"] == "definition" && selected(&row["owner"]["id"])
        }
        _ => false,
    }
}
/// Rebuild a new current-floor Block from the accepted prior exact recipe.
/// The existing variant lowering validates named overrides; added/removed
/// members are explicit, and the ordinary layout compiler checks all geometry.
pub(crate) fn derive_selected_variants(
    scope: &Value,
    variants: &[Value],
    layout: &mut Value,
) -> Result<Value> {
    if layout["schema"] != "tomoai.component-layout/1" || variants.is_empty() {
        return Err(bad("prior Block variants require component_layout"));
    }
    let catalog = rows(&scope["reuse_catalog"], "reuse catalog")?;
    let mut ns: Option<String> = None;
    let mut derived = Vec::new();
    for variant in variants {
        let definition_id = variant["definition_id"]
            .as_str()
            .ok_or_else(|| bad("actual prior Block definition ID required"))?;
        let base = catalog
            .iter()
            .find(|r| r["definition_id"] == definition_id)
            .ok_or_else(|| bad("prior variant definition not offered"))?;
        let base_ns = base["building_key"]
            .as_str()
            .ok_or_else(|| bad("prior variant namespace"))?;
        if ns.as_ref().is_some_and(|n| n != base_ns) {
            return Err(bad("derive from a single offered prior namespace"));
        }
        ns = Some(base_ns.to_owned());
        let mut change = variant["variant"].clone();
        let key = change["key"]
            .as_str()
            .ok_or_else(|| bad("new independent prototype key required"))?
            .to_owned();
        if catalog
            .iter()
            .any(|r| r["building_key"] == base_ns && r["prototype_key"] == key)
            || rows(&layout["prototypes"], "floor prototypes")?
                .iter()
                .any(|r| r["key"] == key)
        {
            return Err(bad(
                "new derived prototype must not overwrite a prior Block or another prototype",
            ));
        }
        if !rows(&layout["instances"], "floor instances")?
            .iter()
            .any(|i| i["prototype"] == key)
        {
            return Err(bad(
                "new derived prototype needs a current floor occurrence",
            ));
        }
        // Reuse the existing syntax lowering, without placing its original base
        // in the target floor. No native shared definition is claimed.
        if !change.is_object() {
            return Err(bad("variant override object required"));
        }
        change["base"] = base["prototype_key"].clone();
        let mut temporary = json!({"evidence":{"kind":"explicit_concept"},"prototypes":[base["prototype"].clone()],"prototype_variants":[change]});
        crate::component_layout::expand_prototype_variants(&mut temporary)?;
        let mut prototype = temporary["prototypes"]
            .as_array_mut()
            .and_then(Vec::pop)
            .ok_or_else(|| bad("derived prototype lowering failed"))?;
        let removed = variant
            .get("remove_part_keys")
            .map(|x| rows(x, "removed part keys"))
            .transpose()?
            .map(Vec::as_slice)
            .unwrap_or_default();
        let parts = prototype["parts"]
            .as_array_mut()
            .ok_or_else(|| bad("derived prototype parts"))?;
        let mut removed_keys = BTreeSet::new();
        for item in removed {
            let k = item.as_str().ok_or_else(|| bad("removed part key"))?;
            if !removed_keys.insert(k.to_owned()) || !parts.iter().any(|p| p["key"] == k) {
                return Err(bad("remove only a distinct actual prior member key"));
            }
        }
        parts.retain(|p| !p["key"].as_str().is_some_and(|k| removed_keys.contains(k)));
        if let Some(add) = variant.get("additional_parts") {
            parts.extend(rows(add, "additional part recipes")?.iter().cloned());
        }
        let materials = layout["materials"]
            .as_array_mut()
            .ok_or_else(|| bad("floor materials"))?;
        for m in rows(&base["materials"], "prior materials")? {
            if let Some(existing) = materials.iter().find(|r| r["key"] == m["key"]) {
                if existing != m {
                    return Err(bad("derived prior material definition differs"));
                }
            } else {
                materials.push(m.clone());
            }
        }
        layout["prototypes"]
            .as_array_mut()
            .ok_or_else(|| bad("floor prototypes"))?
            .push(prototype);
        derived.push(json!({"source_definition_id":definition_id,"source_level_id":base["source_level_id"],"source_prototype_key":base["prototype_key"],"derived_prototype_key":key,"derived_definition_id":uid(base_ns,"definition",&key),"source_plan_similarity_verified":false,"source_registration_verified":false,"selection_basis":"model_selected_adjustable_concept","model_similarity_note":variant["source_similarity_note"],"source_plan_candidate":if base["source_level_id"]==scope["previous_stage_summary"]["last_level_id"] {scope["previous_stage_summary"]["last_plan_reference"].clone()}else{Value::Null},"target_plan_candidate":scope["plan_reference"],"native_definition_reused":false,"source_definition_modified":false,"explicit_variant":variant}));
    }
    layout["building_key"] = json!(ns.unwrap());
    Ok(
        json!({"schema":"tomoai.prior-floor-block-variants/1","derived":derived,"previous_floor_geometry_modified":false,"physical_registration_verified":false}),
    )
}
