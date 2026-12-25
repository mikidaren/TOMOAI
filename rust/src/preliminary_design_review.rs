//! Advisory preliminary-design inventory from the existing component compiler.
//! Not a style score, a stronger geometry gate, or a survey/engineering claim.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const GUIDANCE: &str = "Aim for preliminary architectural design, not stacked masses: resolve proportions and actual floor/space/circulation organization where evidenced; separate primary supports/main beams, secondary framing, slabs, enclosure and roof. Use existing roles (other for unsupported beam labels, descriptive part keys/notes); never imply load capacity. Model relevant doors/windows as real openings with separate frames, glazing and recesses, not painted strips. Reuse local bay/unit Blocks, floor Groups and editable dimensions; preserve meaningful unique exceptions. Before finish, mentally check mass proportions, floor organization, structural hierarchy, openings/depth, facade rhythm and roof against sources/brief. If important components are missing, improve the recipe now or clearly limit the conceptual scope. Never invent unseen details as observed facts. Review final native geometry and front/side/iso views separately; prioritize the largest meaningful discrepancy for a later approved edit.";

pub(crate) fn inspect(plan: &Value) -> Option<Value> {
    let analytic = plan["schema"] == "tomoai.component-layout-analytic-plan/1";
    let defs = if analytic {
        plan["body_provenance"].as_array()?
    } else if plan["schema"] == "tomoai.component-layout-plan/1" {
        plan["assembly_plan"]["components"].as_array()?
    } else {
        return None;
    };
    let world = plan["world_components"].as_array()?;
    let voids = plan["world_protected_voids"].as_array()?;
    if defs.is_empty()
        || world.is_empty()
        || defs.len() > 1024
        || world.len() > 1024
        || voids.len() > 1024
    {
        return None;
    }
    let mut roles = BTreeMap::new();
    for d in defs {
        let id = d[if analytic { "body" } else { "id" }].as_str()?;
        let role = d["role"].as_str()?;
        if roles.insert(id, role).is_some() {
            return None;
        }
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut floor_bands = BTreeSet::new();
    let mut groups = BTreeSet::new();
    let mut instances = BTreeSet::new();
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for w in world {
        let role = *roles.get(w["definition_body"].as_str()?)?;
        *counts.entry(role).or_default() += 1;
        groups.insert(w["group"].as_str()?);
        instances.insert(w["instance"].as_str()?);
        let (origin, top): ([i64; 3], [i64; 3]) = if analytic {
            (
                serde_json::from_value(w["bounds_mm"]["min_mm"].clone()).ok()?,
                serde_json::from_value(w["bounds_mm"]["max_mm"].clone()).ok()?,
            )
        } else {
            let origin: [i64; 3] =
                serde_json::from_value(w["bounds_mm"]["origin_mm"].clone()).ok()?;
            let size: [i64; 3] = serde_json::from_value(w["bounds_mm"]["size_mm"].clone()).ok()?;
            let top = [
                origin[0].checked_add(size[0])?,
                origin[1].checked_add(size[1])?,
                origin[2].checked_add(size[2])?,
            ];
            (origin, top)
        };
        for k in 0..3 {
            if top[k] <= origin[k] {
                return None;
            }
            lo[k] = lo[k].min(origin[k]);
            hi[k] = hi[k].max(top[k]);
        }
        if role == "floor" {
            floor_bands.insert((origin[2], top[2]));
        }
    }
    let mut spans = [0; 3];
    for k in 0..3 {
        spans[k] = hi[k].checked_sub(lo[k])?;
    }
    let count = |k: &str| *counts.get(k).unwrap_or(&0);
    let mut priorities = Vec::new();
    if floor_bands.len() <= 1 {
        priorities.push("If multiple levels/spaces are requested, review distinct floor bands, circulation and voids rather than inferring storeys from massing.");
    }
    if count("glazing") == 0 && voids.is_empty() {
        priorities.push("If the brief/source includes openings, distinguish actual door/window voids, frames, glazing and recess depth from a solid facade.");
    }
    if count("roof") == 0 {
        priorities.push("If roof/enclosure belongs to the requested scope, review its genuine geometry and level, not a guessed cap.");
    }
    if priorities.len() < 3 {
        priorities.push("Review separately modeled primary/secondary supports and actual connections; role counts do not prove a structural hierarchy.");
    }
    priorities.truncate(3);
    let reused = plan["document_manifest_template"]["prototypes"]
        .as_array()
        .map(|v| {
            v.iter()
                .filter(|p| p["instances"].as_array().is_some_and(|i| i.len() > 1))
                .count()
        });
    Some(
        json!({"schema":"tomoai.preliminary-design-review/1","state":"advisory_compiled_inventory",
        "nominal_world_span_mm":spans,"declared_world_role_counts":counts,"definition_member_count":defs.len(),"placed_member_count":world.len(),
        "distinct_floor_band_count":floor_bands.len(),"distinct_floor_bands_mm":floor_bands.iter().take(16).collect::<Vec<_>>(),"floor_band_list_truncated":floor_bands.len()>16,"group_count":groups.len(),"instance_count":instances.len(),"reused_direct_definition_count":reused,
        "declared_protected_void_count":voids.len(),"priorities":priorities,
        "floor_bands_are_not_storey_count":true,"role_counts_are_not_component_quality":true,"architectural_scope_completion_verified":false,
        "survey_verified":false,"structural_verified":false,"visual_comparison_performed":false,"execution_authorized":false}),
    )
}
pub(crate) fn native_review(plan: &Value, result: &Value) -> Option<Value> {
    let mut review = inspect(plan)?;
    // Existing actual cold proof counts only; do not infer that the geometry
    // or source appearance is complete merely because all boxes are valid.
    review["state"] = json!("advisory_after_native_readback");
    review["actual_native_occurrence_bounds_checked"] =
        result["actual_occurrence_bounds_checked"].clone();
    review["actual_protected_voids_checked"] = result["protected_voids_checked"].clone();
    review["native_graph_verified"] = result["native_document"]["native_graph_verified"].clone();
    review["visual_review_next"]=json!("Compare native front/side/iso and relevant detail/section with the brief and admitted source views; prioritize missing meaningful components and relationships for a later confirmed edit.");
    Some(review)
}
