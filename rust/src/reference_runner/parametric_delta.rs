//! Narrow local first-transition parameter editing. Partial native scratch
//! seeds and verified successor in the existing document history; no project overwrite.
use super::*;
fn graph(cp: &Value) -> Result<&Value> {
    if cp["schema"] != "tomo.session-history/4"
        || cp["current"].as_array().is_none_or(|a| !a.is_empty())
    {
        return Err(bad("complete definition-only document required"));
    }
    let edits = cp["edits"]
        .as_array()
        .ok_or_else(|| bad("document history"))?;
    let cursor = cp["cursor"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n <= edits.len())
        .ok_or_else(|| bad("document cursor"))?;
    edits[..cursor]
        .iter()
        .rev()
        .find_map(|e| {
            e.get("document")
                .filter(|g| g["schema"] == "tomo.document-graph/1")
        })
        .ok_or_else(|| bad("document graph missing"))
}
fn str_key<'a>(v: &'a Value, name: &str) -> Result<&'a str> {
    v[name]
        .as_str()
        .ok_or_else(|| bad("native literal ID missing"))
}
fn raw_archives(cp: &Value) -> Result<BTreeMap<String, String>> {
    let rows = cp["current"]
        .as_array()
        .ok_or_else(|| bad("partial seed manifest"))?;
    let snapshots = cp["snapshots"]
        .as_array()
        .ok_or_else(|| bad("partial seed snapshots"))?;
    let mut m = BTreeMap::new();
    for row in rows {
        let i = row
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| bad("partial seed index"))?;
        let raw = str_key(
            snapshots.get(i).ok_or_else(|| bad("partial seed index"))?,
            "archive",
        )?;
        let v: Value = serde_json::from_str(raw).map_err(|_| bad("partial seed archive"))?;
        if m.insert(str_key(&v, "id")?.to_owned(), raw.to_owned())
            .is_some()
        {
            return Err(bad("duplicate partial seed"));
        }
    }
    Ok(m)
}
fn incidence(v: &Value) -> Result<Value> {
    let mut out = json!({"id":v["id"]});
    for (table, fields) in [
        ("shells", vec!["id", "kind", "faces"]),
        (
            "faces",
            vec!["id", "orientation", "outer_loop", "inner_loops"],
        ),
        ("loops", vec!["id", "coedges"]),
        ("coedges", vec!["id", "edge", "twin", "orientation"]),
        ("edges", vec!["id", "start", "end"]),
        ("vertices", vec!["id"]),
    ] {
        let rows = v[table]
            .as_array()
            .ok_or_else(|| bad("topology incidence table"))?;
        let mut result = Vec::new();
        for row in rows {
            let mut map = serde_json::Map::new();
            for key in &fields {
                map.insert(
                    (*key).to_owned(),
                    row.get(*key)
                        .ok_or_else(|| bad("topology incidence field"))?
                        .clone(),
                );
            }
            result.push(Value::Object(map));
        }
        out[table] = json!(result);
    }
    Ok(out)
}
fn visible_layer(g: &Value, id: &Value) -> Result<()> {
    let mut id = id.clone();
    let mut seen = BTreeSet::new();
    while !id.is_null() {
        let k = id.as_str().ok_or_else(|| bad("layer identity"))?;
        if !seen.insert(k.to_owned()) {
            return Err(bad("layer cycle"));
        }
        let l = g["layers"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["id"] == id))
            .ok_or_else(|| bad("layer missing"))?;
        if l["visible"] != true || l["locked"] != false {
            return Err(bad("affected layer hidden or locked"));
        }
        id = l["parent"].clone();
    }
    Ok(())
}
fn verify_world(
    layout: &Value,
    bounds: &BTreeMap<String, ([f64; 3], [f64; 3])>,
) -> Result<(usize, usize)> {
    let mut translations = BTreeMap::new();
    for p in layout["document_manifest_template"]["prototypes"]
        .as_array()
        .ok_or_else(|| bad("prototype plan"))?
    {
        for i in p["instances"].as_array().ok_or_else(|| bad("instances"))? {
            if translations
                .insert(
                    str_key(i, "key")?,
                    triple(&i["translation_mm"])?.map(|v| v / 1000.),
                )
                .is_some()
            {
                return Err(bad("duplicate instance"));
            }
        }
    }
    let mut placed: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for w in layout["world_components"]
        .as_array()
        .ok_or_else(|| bad("world plan"))?
    {
        let (lo, hi) = bounds
            .get(str_key(w, "definition_body")?)
            .ok_or_else(|| bad("missing selected or retained bounds"))?;
        let tr = translations
            .get(str_key(w, "instance")?)
            .ok_or_else(|| bad("missing instance"))?;
        let origin = triple(&w["bounds_mm"]["origin_mm"])?.map(|v| v / 1000.);
        let size = triple(&w["bounds_mm"]["size_mm"])?.map(|v| v / 1000.);
        let a = std::array::from_fn(|k| lo[k] + tr[k]);
        let b = std::array::from_fn(|k| hi[k] + tr[k]);
        if (0..3)
            .any(|k| (a[k] - origin[k]).abs() > 1e-9 || (b[k] - origin[k] - size[k]).abs() > 1e-9)
            || placed
                .iter()
                .any(|(l, h)| (0..3).all(|k| b[k].min(h[k]) - a[k].max(l[k]) > 1e-8))
        {
            return Err(bad("actual planned world differs or overlaps"));
        }
        placed.push((a, b));
    }
    let voids = layout["world_protected_voids"]
        .as_array()
        .ok_or_else(|| bad("void plan"))?;
    for z in voids {
        let origin = triple(&z["bounds_mm"]["origin_mm"])?.map(|v| v / 1000.);
        let size = triple(&z["bounds_mm"]["size_mm"])?.map(|v| v / 1000.);
        if size.iter().any(|v| *v <= 0.)
            || placed.iter().any(|(l, h)| {
                (0..3).all(|k| h[k].min(origin[k] + size[k]) - l[k].max(origin[k]) > 1e-8)
            })
        {
            return Err(bad("protected world void intruded"));
        }
    }
    Ok((placed.len(), voids.len()))
}
/// First transition from exact original isolated native building; host pins
/// source plan and checkpoint. New output contains successor, never original overwrite.
pub(crate) fn run(
    draft: &Path,
    expected_plan_sha: &str,
    expected_checkpoint_sha: &str,
    expected_revision: u64,
    thickness_mm: i64,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    if !draft.is_absolute()
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("trusted pinned native and fresh output required"));
    }
    let recipe_path = draft.join("recipe.json");
    let plan_path = draft.join("building-plan.json");
    let receipt_path = draft.join("result.json");
    let seed_path = draft.join("native/geometry/master.checkpoint.json");
    let doc_path = draft.join("native/document/master.checkpoint.json");
    let recipe = read_bounded(&recipe_path, crate::parametric_building::MAX_INPUT)?;
    let old_plan_raw = read_bounded(&plan_path, 2 * 1024 * 1024)?;
    let old_receipt_raw = read_bounded(&receipt_path, 1024 * 1024)?;
    let seed_raw = read_bounded(&seed_path, MAX_CP)?;
    let doc_raw = read_bounded(&doc_path, MAX_CP)?;
    let old_plan: Value =
        serde_json::from_slice(&old_plan_raw).map_err(|_| bad("old building plan JSON"))?;
    let prior: Value =
        serde_json::from_slice(&old_receipt_raw).map_err(|_| bad("old building receipt JSON"))?;
    let old_doc: Value =
        serde_json::from_slice(&doc_raw).map_err(|_| bad("old building checkpoint"))?;
    if digest(&old_plan_raw) != expected_plan_sha
        || serde_json::to_vec(&old_plan).map_err(|_| bad("old plan encoding"))? != old_plan_raw
        || digest(&doc_raw) != expected_checkpoint_sha
        || old_doc["revision"].as_u64() != Some(expected_revision)
        || prior["schema"] != "tomoai.parametric-building-isolated-result/1"
        || prior["state"] != "isolated_native_document_verified"
        || prior["native_cli_sha256"] != pin
        || prior["recipe_sha256"] != digest(&recipe)
        || prior["building_plan_sha256"] != expected_plan_sha
        || prior["native_result"]["native_document"]["native_checkpoint_sha256"]
            != expected_checkpoint_sha
        || prior["native_result"]["native_document"]["native_graph_verified"] != true
        || prior["project_write_authorized"] != false
        || prior["native_result"]["binding"].get("source_evidence") != Some(&Value::Null)
    {
        return Err(bad("old draft receipt, plan or revision pin differs"));
    }
    let delta =
        crate::parametric_building::prepare_wall_seed_delta(&recipe, &old_plan, thickness_mm)?;
    let old_layout = &old_plan["component_layout_plan"];
    let old_commands = crate::parametric_building::delta_commands(&old_layout["assembly_plan"])?;
    let geom = &prior["native_result"]["geometry"];
    let seed_rev = geom["native_revision"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| bad("old geometry revision"))?;
    let (seed_sha, old_bodies, mut bounds) = archive(&seed_path, seed_rev)?;
    if seed_sha != digest(&seed_raw)
        || geom["checkpoint_sha256"] != seed_sha
        || old_bodies.keys().ne(old_commands.keys())
    {
        return Err(bad("old source geometry ID or byte pin mismatch"));
    }
    for (id, cmd) in &old_commands {
        let expect = command_bbox(cmd)?;
        let (lo, hi) = bounds[id];
        if (0..3).any(|i| (lo[i] - expect.0[i]).abs() > 1e-9 || (hi[i] - expect.1[i]).abs() > 1e-9)
        {
            return Err(bad("old source geometry differs from recipe"));
        }
    }
    let mut manifest = old_layout["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = json!(seed_sha);
    let doc_plan = crate::reference_document_assembly::prepare(
        &serde_json::to_vec(&manifest).map_err(|_| bad("manifest encoding"))?,
        &seed_raw,
    )?;
    let proof = crate::reference_document_assembly::verify(&doc_plan, &seed_raw, &doc_raw)?;
    let prototypes = manifest["prototypes"]
        .as_array()
        .ok_or_else(|| bad("prototype manifest"))?;
    let instances = prototypes.iter().try_fold(0usize, |n, p| {
        p["instances"]
            .as_array()
            .and_then(|a| n.checked_add(a.len()))
            .ok_or_else(|| bad("instance count"))
    })?;
    let groups = manifest["groups"]
        .as_array()
        .ok_or_else(|| bad("group count"))?
        .len();
    let materials = manifest["materials"]
        .as_array()
        .ok_or_else(|| bad("material count"))?
        .len();
    if proof["native_graph_verified"] != true
        || proof["source_body_archives_byte_identical"] != old_bodies.len()
        || proof["native_checkpoint_sha256"] != expected_checkpoint_sha
        || proof["native_definition_count"] != prototypes.len()
        || proof["native_instance_count"] != instances
        || proof["native_group_count"] != groups
        || proof["native_material_count"] != materials
        || proof["persisted_material_bindings"] != old_bodies.len()
        || proof["live_root_body_count"] != 0
    {
        return Err(bad("source graph does not match compiler"));
    }
    let old_graph = graph(&old_doc)?;
    if old_graph["unit_system"].as_u64() != Some(4)
        || old_graph["metres_per_unit"].as_f64() != Some(1.0)
        || old_graph["objects"]
            .as_array()
            .is_none_or(|v| v.len() != old_bodies.len())
        || old_graph["source_omissions"]
            .as_array()
            .is_none_or(|v| !v.is_empty())
    {
        return Err(bad("source graph not complete metric"));
    }
    let pins = [
        (
            &recipe_path,
            digest(&recipe),
            crate::parametric_building::MAX_INPUT,
        ),
        (&plan_path, digest(&old_plan_raw), 2 * 1024 * 1024),
        (&receipt_path, digest(&old_receipt_raw), 1024 * 1024),
        (&seed_path, digest(&seed_raw), MAX_CP),
        (&doc_path, digest(&doc_raw), MAX_CP),
    ];
    let verify_pins = || -> Result<()> {
        for (p, h, cap) in &pins {
            if digest(&read_bounded(p, *cap)?).as_str() != h.as_str() {
                return Err(bad("source changed during parameter edit"));
            }
        }
        Ok(())
    };
    verify_pins()?;
    fs::create_dir(out).map_err(|_| bad("fresh parameter output required"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("parameter output path"))?;
    json_new(&dir.join("next-building-plan.json"), delta.next())?;
    json_new(&dir.join("selected-seed-plan.json"), delta.stage())?;
    let seed_run = run_compiled_reference_plan(
        delta.stage().clone(),
        native,
        pin,
        &dir.join("selected-seeds"),
        true,
    )?;
    verify_pins()?;
    let n = delta.selected().len();
    let partial = dir.join("selected-seeds/master.checkpoint.json");
    let (partial_sha, actual, new_bounds) = archive(&partial, n)?;
    if &actual.keys().cloned().collect::<BTreeSet<_>>() != delta.selected()
        || seed_run["checkpoint_sha256"] != partial_sha
        || seed_run["native_revision"] != n
    {
        return Err(bad("selected seed readback mismatch"));
    }
    bounds.extend(new_bounds);
    let partial_raw = read_bounded(&partial, MAX_CP)?;
    if digest(&partial_raw) != partial_sha {
        return Err(bad("partial seed changed after verification"));
    }
    let raw = raw_archives(
        &serde_json::from_slice(&partial_raw).map_err(|_| bad("partial native archive"))?,
    )?;
    let mut expected = old_graph.clone();
    let mut edits = Vec::new();
    let mut touched = BTreeSet::new();
    for o in expected["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("source object table"))?
    {
        let geo = &o["geometry"];
        if geo["kind"] != "definition_entity" || geo["entity"]["kind"] != "body" {
            return Err(bad("source object not exact definition leaf"));
        }
        let old_raw = str_key(&geo["entity"], "archive")?;
        let body: Value = serde_json::from_str(old_raw).map_err(|_| bad("old body archive"))?;
        let bid = str_key(&body, "id")?;
        let Some(replacement) = raw.get(bid) else {
            continue;
        };
        let newer: Value =
            serde_json::from_str(replacement).map_err(|_| bad("replacement body archive"))?;
        if incidence(&body)? != incidence(&newer)?
            || o["owner"]["kind"] != "definition"
            || o["mode"] != "definition_member"
            || !touched.insert(bid.to_owned())
        {
            return Err(bad("replacement topology or owner differs"));
        }
        let definition = str_key(&o["owner"], "id")?;
        visible_layer(old_graph, &o["layer"])?;
        let def = old_graph["definitions"]
            .as_array()
            .and_then(|a| a.iter().find(|d| d["id"] == definition))
            .ok_or_else(|| bad("definition missing"))?;
        if !def["members"]
            .as_array()
            .is_some_and(|a| a.contains(&o["id"]))
        {
            return Err(bad("definition leaf membership"));
        }
        for i in old_graph["instances"]
            .as_array()
            .ok_or_else(|| bad("instances missing"))?
            .iter()
            .filter(|i| i["definition"] == definition)
        {
            visible_layer(old_graph, &i["layer"])?;
            if i["owner"]["kind"] != "model"
                || i["mode"] != "normal"
                || i["material_source"] == "parent"
                || i["native_transform"] != i["metre_transform"]
            {
                return Err(bad("unsupported affected occurrence"));
            }
        }
        let entity = json!({"kind":"body","archive":replacement});
        edits.push(json!({"type":"document_edit","edit":{"kind":"block","edit":{"operation":"edit_geometry","definition":definition,"object":o["id"],"replacement":entity}}}));
        o["geometry"]["entity"] = entity;
    }
    if &touched != delta.selected() || edits.len() != n {
        return Err(bad("incomplete selected edit set"));
    }
    let (world, voids) = verify_world(&delta.next()["component_layout_plan"], &bounds)?;
    let batch = dir.join("successor.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":expected_revision,"commands":edits}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    verify_pins()?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let frozen_source = dir.join("source.checkpoint.json");
    write_new(&frozen_source, &doc_raw)?;
    let response = execute_stage(native, &dir, &batch, Some(&frozen_source), &successor, 0)?;
    let final_raw = read_bounded(&successor, MAX_CP)?;
    let final_cp: Value =
        serde_json::from_slice(&final_raw).map_err(|_| bad("successor archive"))?;
    let rev = expected_revision
        .checked_add(n as u64)
        .ok_or_else(|| bad("revision overflow"))?;
    let old_cursor = old_doc["cursor"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| bad("old cursor"))?;
    let old_edits = old_doc["edits"]
        .as_array()
        .ok_or_else(|| bad("old edits"))?;
    let new_edits = final_cp["edits"]
        .as_array()
        .ok_or_else(|| bad("successor edits"))?;
    if response["ok"] != true
        || response["base_revision"] != expected_revision
        || response["revision"] != rev
        || response["command_count"] != n
        || final_cp["revision"] != rev
        || final_cp["cursor"] != old_cursor + n
        || graph(&final_cp)? != &expected
        || old_edits.get(..old_cursor) != new_edits.get(..old_cursor)
    {
        return Err(bad("successor graph or history mismatch"));
    }
    verify_pins()?;
    let report = json!({"schema":"tomoai.parametric-wall-edit/1","state":"isolated_same_history_parameter_successor_verified","source_plan_sha256":expected_plan_sha,"source_checkpoint_sha256":expected_checkpoint_sha,"source_revision":expected_revision,"successor_revision":rev,"successor_checkpoint_sha256":digest(&final_raw),"next_plan_sha256":digest(&serde_json::to_vec(delta.next()).map_err(|_|bad("next plan encoding"))?),"selected_native_seed_count":n,"retained_seed_count":old_bodies.len()-n,"native_edit_count":n,"native_undo_steps":n,"single_undo":false,"new_full_document_generated":false,"world_occurrences_checked":world,"protected_voids_checked":voids,"world_bounds_tolerance_m":1e-9,"world_overlap_void_tolerance_m":1e-8,"selected_body_ids":delta.selected(),"selected_seed_checkpoint_sha256":partial_sha,"original_source_unchanged":true,"project_write_authorized":false,"structural_verified":false,"native_result":response});
    json_new(&dir.join("result.json"), &report)?;
    Ok(report)
}
