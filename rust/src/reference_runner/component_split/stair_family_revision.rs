//! Regenerate a selected native continuous stair family, retaining the original
//! definition, root placements, groups and every unrelated object. The model
//! may select parameters only; fresh native archives are never model data.
use super::*;
use crate::analytic_native_runner::{
    run_analytic_native, verify_analytic_occurrences, AnalyticBody,
};
use crate::component_layout_analytic::{
    prepare_analytic_component_layout, shapes_overlap, translate_shape, AnalyticShape,
};
use crate::reference_document_assembly::uid;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StairParameterChanges {
    pub total_rise_mm: Option<i64>,
    pub riser_counts: Option<[i64; 2]>,
    pub intermediate_rise_mm: Option<i64>,
    pub tread_depths_mm: Option<[i64; 2]>,
    pub clear_width_mm: Option<i64>,
    pub platform_length_mm: Option<i64>,
    pub slab_vertical_thickness_mm: Option<i64>,
    pub finish_thickness_mm: Option<i64>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StairRevisionRequest {
    pub schema: String,
    pub source_checkpoint_sha256: String,
    pub prototype: String,
    pub changes: StairParameterChanges,
}
fn encode(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("stair revision JSON"))
}
fn read_json(path: &Path, cap: usize) -> Result<Value> {
    serde_json::from_slice(&read_bounded(path, cap)?)
        .map_err(|_| bad("stair revision artifact JSON"))
}
fn find_named<'a>(v: &'a Value, k: &str, name: &str) -> Result<&'a Value> {
    let mut matches = rows(v)?.iter().filter(|r| r[k] == name);
    let item = matches
        .next()
        .ok_or_else(|| bad(format!("stair revision missing {k} {name}")))?;
    if matches.next().is_some() {
        return Err(bad("ambiguous stair revision name"));
    }
    Ok(item)
}
fn key<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .ok_or_else(|| bad(format!("stair revision missing {k}")))
}
fn shape(v: &Value) -> Result<AnalyticShape> {
    serde_json::from_value(v["shape"].clone()).map_err(|_| bad("stair revision shape"))
}
fn component_key(r: &Value) -> Result<(String, String)> {
    Ok((
        key(r, "instance")?.into(),
        key(r, "definition_body")?.into(),
    ))
}
fn seed_archives(cp: &Value) -> Result<BTreeMap<String, String>> {
    let snaps = rows(&cp["snapshots"])?;
    let mut out = BTreeMap::new();
    for i in rows(&cp["current"])? {
        let i = i
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| bad("stair seed index"))?;
        let raw = key(
            snaps.get(i).ok_or_else(|| bad("stair seed snapshot"))?,
            "archive",
        )?;
        let b: Value = serde_json::from_str(raw).map_err(|_| bad("stair seed archive"))?;
        if out.insert(key(&b, "id")?.into(), raw.into()).is_some() {
            return Err(bad("duplicate seed body"));
        }
    }
    Ok(out)
}
fn selected_family<'a>(plan: &'a Value, prototype: &str) -> Result<(&'a Value, &'a Value)> {
    let family = find_named(
        &plan["stair_plate_families"]["families"],
        "prototype",
        prototype,
    )?;
    if family["family_id"] != crate::stair_plate_family::FAMILY_ID {
        return Err(bad("continuous stair family required"));
    }
    let proto = find_named(
        &plan["document_manifest_template"]["prototypes"],
        "key",
        prototype,
    )?;
    Ok((family, proto))
}
fn revised_recipe(old: &Value, change: &StairParameterChanges) -> Result<Value> {
    let mut r = old.clone();
    let change = serde_json::to_value(change).map_err(|_| bad("stair parameters"))?;
    for (k, v) in change.as_object().ok_or_else(|| bad("stair changes"))? {
        if !v.is_null() {
            r[k] = v.clone()
        }
    }
    if r == *old {
        return Err(bad("no changed stair parameter"));
    }
    // Existing material inheritance is guaranteed by the original actual family
    // leaves. A new finish material on a previously uncoated flight needs a
    // separate explicit material-binding operation.
    if old["finish_thickness_mm"] == 0 && r["finish_thickness_mm"] != 0 {
        return Err(bad(
            "adding a new finish to an uncoated stair needs an explicit material binding",
        ));
    }
    Ok(r)
}
/// Read-only, actual native result-bound controls for a local current-floor
/// correction. Never offer source paths or native object IDs to the model.
pub fn inspect(draft: &Path) -> Result<Value> {
    let p = read_json(&draft.join("agent-candidate.json"), 8 * 1024 * 1024)?;
    let r = read_json(&draft.join("agent-draft-result.json"), 8 * 1024 * 1024)?;
    let raw = read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP)?;
    let seed = read_bounded(&draft.join("geometry/master.checkpoint.json"), MAX_CP)?;
    if r["candidate_sha256"] != digest(&encode(&p)?)
        || r["native_document"]["native_checkpoint_sha256"] != digest(&raw)
        || verify_analytic_occurrences(&raw, &seed, &p)? != r["analytic_occurrence_proof"]
    {
        return Err(bad("stair controls native draft does not match"));
    }
    let families = rows(&p["stair_plate_families"]["families"])?;
    Ok(
        json!({"schema":"tomoai.stair-family-revision-controls/1","source_checkpoint_sha256":digest(&raw),"checkpoint_sha256":digest(&raw),"revision":r["native_document"]["native_revision"],"verified_world_occurrence_count":r["actual_occurrence_bounds_checked"],"families":families.iter().map(|f|json!({"prototype":f["prototype"],"parameter_recipe":f["parameter_recipe"],"all_shared_occurrences_affected":true,"material_keys_unchanged":true})).collect::<Vec<_>>(),"project_write_authorized":false}),
    )
}
pub(super) fn frame(prompt: &str, controls: &Value) -> Result<Vec<u8>> {
    encode(
        &json!({"schema":"tomoai.stair-family-revision-turn/1","original":prompt,
        "current_controls":controls["families"],"offers":["regenerate_stair_family","stop"],
        "scope":"Regenerate only the selected current continuous stair family with revised integer-mm parameters. All shared instances of this selected family change together. Preserve original occurrence positions, other members and accepted floors. Omit unchanged parameters; no arbitrary face edits or new material bindings. A known concept geometry conflict is reported, not bypassed.",
        "reply_contract":{"exactly_one_json_object":[{"type":"regenerate_stair_family","prototype":"exact offered family prototype","changes":{"total_rise_mm":"optional integer","riser_counts":"optional two positive integers","intermediate_rise_mm":"optional integer","tread_depths_mm":"optional two integer mm","clear_width_mm":"optional integer mm","platform_length_mm":"optional integer mm","slab_vertical_thickness_mm":"optional integer mm","finish_thickness_mm":"optional integer mm"}},{"type":"stop","reason":"ambiguous_or_unsupported"}]}}),
    )
}
pub(super) fn bind(raw: &[u8], controls: &Value) -> Result<Option<Vec<u8>>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Choice {
        #[serde(rename = "type")]
        kind: String,
        prototype: String,
        changes: StairParameterChanges,
    }
    let v = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict stair family choice required"))?;
    if v == json!({"type":"stop","reason":"ambiguous_or_unsupported"}) {
        return Ok(None);
    }
    let c: Choice = serde_json::from_value(v).map_err(|_| bad("stair family choice shape"))?;
    if c.kind != "regenerate_stair_family" {
        return Err(bad("stair family action not offered"));
    }
    let f = find_named(&controls["families"], "prototype", &c.prototype)?;
    revised_recipe(&f["parameter_recipe"], &c.changes)?;
    let r = StairRevisionRequest {
        schema: "tomoai.stair-family-revision/1".into(),
        source_checkpoint_sha256: key(controls, "checkpoint_sha256")?.into(),
        prototype: c.prototype,
        changes: c.changes,
    };
    Ok(Some(
        serde_json::to_vec(&r).map_err(|_| bad("bound stair family choice"))?,
    ))
}
fn make_plan(candidate: &Value, request: &StairRevisionRequest) -> Result<Value> {
    let (old, _) = selected_family(candidate, &request.prototype)?;
    let recipe = revised_recipe(&old["parameter_recipe"], &request.changes)?;
    let manifest = &candidate["document_manifest_template"];
    let input = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":manifest["building_key"],"evidence":{"kind":"explicit_concept"},"materials":manifest["materials"],"prototypes":[],"instances":[],"stair_plate_families":[recipe]});
    prepare_analytic_component_layout(&encode(&input)?)
}
/// Execute one isolated native definition-transaction. The original candidate,
/// receipt, seed and source CP are re-verified. New family shapes are compiled
/// through the same standard family, then positioned in the OLD Block frame.
pub fn run(
    request: &StairRevisionRequest,
    draft: &Path,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    if request.schema != "tomoai.stair-family-revision/1"
        || !draft.is_absolute()
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("pinned isolated stair revision required"));
    }
    let candidate_path = draft.join("agent-candidate.json");
    let receipt_path = draft.join("agent-draft-result.json");
    let source = draft.join("document/master.checkpoint.json");
    let seed_path = draft.join("geometry/master.checkpoint.json");
    let candidate = read_json(&candidate_path, 8 * 1024 * 1024)?;
    let receipt = read_json(&receipt_path, 8 * 1024 * 1024)?;
    let source_raw = read_bounded(&source, MAX_CP)?;
    let seed_raw = read_bounded(&seed_path, MAX_CP)?;
    let source_sha = digest(&source_raw);
    if source_sha != request.source_checkpoint_sha256
        || receipt["candidate_sha256"] != digest(&encode(&candidate)?)
        || receipt["native_document"]["native_checkpoint_sha256"] != source_sha
        || receipt["state"] != "isolated_native_document_verified"
    {
        return Err(bad("stair revision source binding differs"));
    }
    let proof = verify_analytic_occurrences(&source_raw, &seed_raw, &candidate)?;
    if proof != receipt["analytic_occurrence_proof"] {
        return Err(bad("stair revision source native proof differs"));
    }
    let cp: Value =
        serde_json::from_slice(&source_raw).map_err(|_| bad("stair revision source history"))?;
    let g = graph(&cp)?;
    let (old, old_proto) = selected_family(&candidate, &request.prototype)?;
    let plan = make_plan(&candidate, request)?;
    let (new, new_proto) = selected_family(&plan, &request.prototype)?;
    let old_instances = rows(&old_proto["instances"])?;
    let new_instances = rows(&new_proto["instances"])?;
    if old_instances.len() != new_instances.len() || old_instances.is_empty() {
        return Err(bad("stair occurrence inventory changed"));
    }
    let mut frame_delta = None;
    let mut old_world_translations = BTreeMap::<String, [i64; 3]>::new();
    for r in old_instances {
        let name = key(r, "key")?;
        let v = find_named(&new_proto["instances"], "key", name)?;
        let a = mm(&r["translation_mm"])?;
        let b = mm(&v["translation_mm"])?;
        let delta = std::array::from_fn(|i| b[i] - a[i]);
        if frame_delta.is_some_and(|d| d != delta) {
            return Err(bad("inconsistent stair frame change"));
        }
        frame_delta = Some(delta);
        old_world_translations.insert(name.into(), a);
    }
    let delta = frame_delta.ok_or_else(|| bad("stair Block transform missing"))?;
    let before_members = rows(&old_proto["members"])?
        .iter()
        .map(|r| {
            r.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("stair member identity"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    let mut new_world = BTreeMap::new();
    for r in rows(&plan["world_components"])? {
        if new_world.insert(component_key(r)?, shape(r)?).is_some() {
            return Err(bad("duplicate revised stair occurrence"));
        }
    }
    // All proof-bound unselected native material and protected voids are used
    // for actual nominal shape/shape intersection; never AABB as a collision.
    let other = rows(&proof["actual_world_components"])?
        .iter()
        .filter(|r| {
            !r["definition_body"]
                .as_str()
                .is_some_and(|k| before_members.contains(k))
        })
        .map(shape)
        .collect::<Result<Vec<_>>>()?;
    let voids = rows(&candidate["world_protected_voids"])?
        .iter()
        .map(shape)
        .collect::<Result<Vec<_>>>()?;
    for current in new_world.values() {
        for prior in other.iter().chain(voids.iter()) {
            if shapes_overlap(*current, *prior)? {
                return Err(bad("revised stair intersects unchanged actual nominal material or protected clear volume"));
            }
        }
    }
    let req_value = serde_json::to_value(request).map_err(|_| bad("stair request JSON"))?;
    let nonce = digest(&encode(&req_value)?);
    let source_bodies: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone())
        .map_err(|_| bad("stair native body plan"))?;
    let mut bodies = Vec::new();
    let mut mapping = BTreeMap::<String, String>::new();
    for b in &source_bodies {
        let object_id = uid(
            &source_sha,
            "stair-family-regeneration",
            &format!("{nonce}:{}", b.id),
        );
        let id = format!("replace-{object_id}");
        let local = translate_shape(b.shape, delta)?;
        for (k, t) in &old_world_translations {
            if new_world.get(&(k.clone(), b.id.clone())) != Some(&translate_shape(local, *t)?) {
                return Err(bad("revised family failed old Block placement proof"));
            }
        }
        mapping.insert(b.id.clone(), id.clone());
        bodies.push(AnalyticBody { id, shape: local });
    }
    let def = find_named(&g["definitions"], "name", &request.prototype)?;
    let def_id = key(def, "id")?;
    let actual_instances = rows(&g["instances"])?
        .iter()
        .filter(|r| r["definition"] == def_id)
        .collect::<Vec<_>>();
    if actual_instances.len() != old_instances.len()
        || actual_instances.iter().any(|r| {
            r["owner"]["kind"] != "model"
                || !old_world_translations.contains_key(r["name"].as_str().unwrap_or(""))
        })
    {
        return Err(bad("stair definition contains an unoffered occurrence"));
    }
    let old_objects = rows(&def["members"])?
        .iter()
        .map(|i| find_named(&g["objects"], "id", i.as_str().unwrap_or("")))
        .collect::<Result<Vec<_>>>()?;
    if old_objects
        .iter()
        .map(|o| key(o, "name").map(str::to_owned))
        .collect::<Result<BTreeSet<_>>>()?
        != before_members
    {
        return Err(bad("stair old native member inventory differs"));
    }
    let category = |name: &str| name.ends_with("-continuous-plate-000-000-000");
    let old_primary = old_objects
        .iter()
        .copied()
        .filter(|o| category(o["name"].as_str().unwrap_or("")))
        .collect::<Vec<_>>();
    let old_finish = old_objects
        .iter()
        .copied()
        .filter(|o| !category(o["name"].as_str().unwrap_or("")))
        .collect::<Vec<_>>();
    if old_primary.len() != 1
        || (old["parameter_recipe"]["finish_thickness_mm"] != 0 && old_finish.is_empty())
    {
        return Err(bad("old stair material categories missing"));
    }
    if old_finish
        .iter()
        .any(|o| o["material"] != old_finish[0]["material"] || o["layer"] != old_finish[0]["layer"])
    {
        return Err(bad("stair finish has mixed existing bindings"));
    }
    fs::create_dir(out).map_err(|_| bad("fresh stair revision directory"))?;
    json_new(&out.join("request.json"), &req_value)?;
    json_new(&out.join("regenerated-family-plan.json"), &plan)?;
    let seeds = run_analytic_native(&bodies, native, pin, &out.join("seeds"))?;
    let seed_after = read_bounded(&out.join("seeds/master.checkpoint.json"), MAX_CP)?;
    let seed_json: Value =
        serde_json::from_slice(&seed_after).map_err(|_| bad("new stair native seeds"))?;
    if seeds["checkpoint_sha256"] != digest(&seed_after) {
        return Err(bad("stair seed pin changed"));
    }
    let archives = seed_archives(&seed_json)?;
    let mut expected = g.clone();
    let mut edit_rows = Vec::new();
    let mut all_ids = BTreeSet::new();
    let mut lineage = Vec::new();
    for o in &old_objects {
        let source_object = key(o, "id")?;
        let old_name = key(o, "name")?;
        let primary = category(old_name);
        // Original native material binding is inherited from that selected
        // leaf. One old structural leaf supplies the new structural leaf; one
        // old finish leaf supplies the variable number of new finish leaves.
        let selected = primary || old_finish.first().is_some_and(|r| r["id"] == o["id"]);
        let mut replacements = Vec::new();
        let mut new_rows = Vec::new();
        let mut ids = Vec::new();
        if selected {
            for (name, id) in &mapping {
                if category(name) != primary {
                    continue;
                }
                let a = archives
                    .get(id)
                    .ok_or_else(|| bad("stair replacement seed archive missing"))?;
                let entity = json!({"kind":"body","archive":a});
                let new_id = id
                    .strip_prefix("replace-")
                    .ok_or_else(|| bad("native replacement ID"))?
                    .to_owned();
                if !all_ids.insert(new_id.clone()) {
                    return Err(bad("duplicate regenerated object identity"));
                }
                let mut row = (*o).clone();
                row["id"] = json!(new_id);
                row["name"] = json!(name);
                row["geometry"]["entity"] = entity.clone();
                replacements.push(json!({"new_object":new_id,"name":name,"replacement":entity}));
                new_rows.push(row);
                ids.push(new_id.clone());
                lineage.push(json!({"source_object":source_object,"new_object":new_id,"logical_member":name,"native_seed_body":id,"archive_sha256":digest(a.as_bytes())}));
            }
        }
        let old_archive: Value = serde_json::from_str(key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("selected stair source body"))?;
        facade_pattern::merge_replacement_rows(
            &mut expected,
            source_object,
            def_id,
            &ids,
            new_rows,
        )?;
        edit_rows.push(json!({"definition":def_id,"source_object":source_object,"expected_entity":key(&old_archive,"id")?,"replacements":replacements}));
    }
    if all_ids.len() != bodies.len() {
        return Err(bad("stair replacement member coverage"));
    }
    let mut command = facade_pattern::atomic_command_rows(g, &edit_rows)?;
    command["edit"]["edit"]["operation"] = json!("revise_definition_members");
    let revision = cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("stair revision number"))?;
    let frozen = out.join("source.checkpoint.json");
    write_new(&frozen, &source_raw)?;
    let batch = out.join("atomic.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":[command]}),
    )?;
    let successor = out.join("successor.checkpoint.json");
    if digest_file(native, 256 * 1024 * 1024)? != pin
        || digest(&read_bounded(&source, MAX_CP)?) != source_sha
    {
        return Err(bad("stair source or carrier changed before transaction"));
    }
    let applied = execute_stage(native, out, &batch, Some(&frozen), &successor, 0)?;
    let after_raw = read_bounded(&successor, MAX_CP)?;
    let after: Value =
        serde_json::from_slice(&after_raw).map_err(|_| bad("stair successor history"))?;
    facade_pattern::verify_batch_successor(&cp, &expected, &all_ids, &after)?;
    if applied["ok"] != true
        || applied["revision"] != revision + 1
        || applied["command_count"] != 1
        || digest(&read_bounded(&source, MAX_CP)?) != source_sha
        || digest(&read_bounded(&seed_path, MAX_CP)?) != digest(&seed_raw)
    {
        return Err(bad(
            "stair native transaction receipt or source pin differs",
        ));
    }
    let result = json!({"schema":"tomoai.stair-family-regeneration-result/1","state":"isolated_same_history_stair_family_regenerated","new_full_document_generated":false,"source_checkpoint_sha256":source_sha,"successor_checkpoint_sha256":digest(&after_raw),"source_revision":revision,"successor_revision":revision+1,"source_candidate_sha256":digest(&encode(&candidate)?),"request_sha256":nonce,"prototype":request.prototype,"before_parameters":old["parameter_recipe"],"after_parameters":new["parameter_recipe"],"old_block_definition_id":def_id,"root_instances_preserved":actual_instances.len(),"groups_preserved":true,"unrelated_native_graph_preserved":true,"source_geometry_seed_unchanged":true,"native_history_undo_steps":1,"nominal_material_and_protected_void_intersections_checked":true,"old_member_count":old_objects.len(),"new_member_count":bodies.len(),"old_occurrences":proof["verified_world_component_count"],"world_occurrences_checked":other.len()+new_world.len(),"lineage":lineage,"native_seed_receipt":seeds,"native_apply_receipt":applied,"current_source_unchanged":true,"project_write_authorized":false,"source_consistency_verified":false,"structural_or_code_compliance_verified":false,"design_confirmation_notice":{"classification":"adjustable_assumption","confirmation_required":true,"notice":"Selected family parameters changed; review any drawing discrepancy before approval."}});
    json_new(&out.join("stair-family-revision-result.json"), &result)?;
    Ok(result)
}

pub(crate) fn cold_world_components(
    draft: &Path,
    revision_dir: &Path,
    successor_sha: &str,
) -> Result<(Value, Vec<Value>)> {
    use crate::analytic_native_runner::verify_analytic_checkpoint;
    let candidate = read_json(&draft.join("agent-candidate.json"), 8 * 1024 * 1024)?;
    let receipt = read_json(&draft.join("agent-draft-result.json"), 8 * 1024 * 1024)?;
    let source = read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP)?;
    let seed = read_bounded(&draft.join("geometry/master.checkpoint.json"), MAX_CP)?;
    let source_sha = digest(&source);
    let prior = verify_analytic_occurrences(&source, &seed, &candidate)?;
    if prior != receipt["analytic_occurrence_proof"]
        || receipt["candidate_sha256"] != digest(&encode(&candidate)?)
        || receipt["native_document"]["native_checkpoint_sha256"] != source_sha
    {
        return Err(bad("stair source cold proof differs"));
    }
    let req: StairRevisionRequest =
        serde_json::from_value(read_json(&revision_dir.join("request.json"), 32768)?)
            .map_err(|_| bad("stair revision request"))?;
    let result = read_json(
        &revision_dir.join("stair-family-revision-result.json"),
        8 * 1024 * 1024,
    )?;
    let req_value = serde_json::to_value(&req).map_err(|_| bad("stair request encoding"))?;
    let nonce = digest(&encode(&req_value)?);
    if req.schema != "tomoai.stair-family-revision/1"
        || req.source_checkpoint_sha256 != source_sha
        || result["source_checkpoint_sha256"] != source_sha
        || result["request_sha256"] != nonce
        || result["successor_checkpoint_sha256"] != successor_sha
    {
        return Err(bad("stair successor provenance differs"));
    }
    let plan = make_plan(&candidate, &req)?;
    if plan
        != read_json(
            &revision_dir.join("regenerated-family-plan.json"),
            8 * 1024 * 1024,
        )?
    {
        return Err(bad("stair regenerated recipe differs"));
    }
    let (_, old) = selected_family(&candidate, &req.prototype)?;
    let (_, new) = selected_family(&plan, &req.prototype)?;
    let old_instances = rows(&old["instances"])?;
    let first = old_instances
        .first()
        .ok_or_else(|| bad("stair prior instance missing"))?;
    let t0 = mm(&first["translation_mm"])?;
    let t1 = mm(&find_named(&new["instances"], "key", key(first, "key")?)?["translation_mm"])?;
    let delta = std::array::from_fn(|i| t1[i] - t0[i]);
    let body_rows: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone())
        .map_err(|_| bad("regenerated native shapes"))?;
    let mut new_ids = BTreeMap::new();
    let mut bodies = Vec::new();
    for b in body_rows {
        let object = uid(
            &source_sha,
            "stair-family-regeneration",
            &format!("{nonce}:{}", b.id),
        );
        let id = format!("replace-{object}");
        let local = translate_shape(b.shape, delta)?;
        new_ids.insert(b.id.clone(), (object, id.clone(), local));
        bodies.push(AnalyticBody { id, shape: local });
    }
    let new_seed = read_bounded(&revision_dir.join("seeds/master.checkpoint.json"), MAX_CP)?;
    let seed_proof = verify_analytic_checkpoint(&new_seed, &bodies)?;
    if result["native_seed_receipt"]["checkpoint_sha256"] != digest(&new_seed)
        || result["native_seed_receipt"]["actual_solids"] != json!(seed_proof)
    {
        return Err(bad("regenerated native seed proof differs"));
    }
    let seed_cp: Value =
        serde_json::from_slice(&new_seed).map_err(|_| bad("regenerated seed JSON"))?;
    let archives = seed_archives(&seed_cp)?;
    let cp: Value = serde_json::from_slice(&source).map_err(|_| bad("old stair history"))?;
    let after_raw = read_bounded(&revision_dir.join("successor.checkpoint.json"), MAX_CP)?;
    if digest(&after_raw) != successor_sha {
        return Err(bad("stair successor pin differs"));
    }
    let after: Value = serde_json::from_slice(&after_raw).map_err(|_| bad("new stair history"))?;
    let g = graph(&cp)?;
    let actual = graph(&after)?;
    let def = find_named(&g["definitions"], "name", &req.prototype)?;
    let def_id = key(def, "id")?;
    let selected = rows(&def["members"])?;
    let old_names = rows(&old["members"])?
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let mut expected = g.clone();
    let mut allocated = BTreeSet::new();
    let lineage = rows(&result["lineage"])?;
    for source_object in selected {
        let source_object = source_object
            .as_str()
            .ok_or_else(|| bad("stair source object"))?;
        let o = find_named(&g["objects"], "id", source_object)?;
        let mut ids = Vec::new();
        let mut replacements = Vec::new();
        for l in lineage
            .iter()
            .filter(|l| l["source_object"] == source_object)
        {
            let name = key(l, "logical_member")?;
            let (id, seed_id, _) = new_ids
                .get(name)
                .ok_or_else(|| bad("unknown regenerated member"))?;
            let a = archives
                .get(seed_id)
                .ok_or_else(|| bad("regenerated seed absent"))?;
            if l["new_object"] != *id
                || l["native_seed_body"] != *seed_id
                || l["archive_sha256"] != digest(a.as_bytes())
                || !allocated.insert(id.clone())
            {
                return Err(bad("stair replacement lineage differs"));
            }
            let mut r = o.clone();
            r["id"] = json!(id);
            r["name"] = json!(name);
            r["geometry"]["entity"] = json!({"kind":"body","archive":a});
            ids.push(id.clone());
            replacements.push(r);
        }
        facade_pattern::merge_replacement_rows(
            &mut expected,
            source_object,
            def_id,
            &ids,
            replacements,
        )?;
    }
    if allocated.len() != new_ids.len() {
        return Err(bad("stair replacement coverage differs"));
    }
    facade_pattern::verify_batch_successor(&cp, &expected, &allocated, &after)?;
    let mut world = rows(&prior["actual_world_components"])?
        .iter()
        .filter(|r| {
            !r["definition_body"]
                .as_str()
                .is_some_and(|n| old_names.contains(n))
        })
        .cloned()
        .collect::<Vec<_>>();
    for r in rows(&plan["world_components"])? {
        let (instance, member) = component_key(r)?;
        let (id, _, local) = new_ids
            .get(&member)
            .ok_or_else(|| bad("new family member missing"))?;
        let root = find_named(&actual["instances"], "name", &instance)?;
        let t = mm(&find_named(&old["instances"], "key", &instance)?["translation_mm"])?;
        let native_t = std::array::from_fn::<_, 3, _>(|i| root["metre_transform"][i][3].as_f64());
        if (0..3).any(|i| native_t[i] != Some(t[i] as f64 / 1000.))
            || shape(r)? != translate_shape(*local, t)?
            || find_named(&actual["objects"], "id", id)?["name"] != member
        {
            return Err(bad("stair native occurrence placement differs"));
        }
        world.push(r.clone());
    }
    let shapes = world.iter().map(shape).collect::<Result<Vec<_>>>()?;
    let voids = rows(&candidate["world_protected_voids"])?
        .iter()
        .map(shape)
        .collect::<Result<Vec<_>>>()?;
    for (i, a) in shapes.iter().enumerate() {
        for b in shapes[..i].iter().chain(voids.iter()) {
            if shapes_overlap(*a, *b)? {
                return Err(bad(
                    "regenerated native shape obstructs material or a protected void",
                ));
            }
        }
    }
    if result["world_occurrences_checked"] != world.len() {
        return Err(bad("stair native count differs"));
    }
    Ok((result, world))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual retained generic native mixed stair floor; no provider"]
    fn actual_same_history_stair_family_regeneration() {
        let draft = PathBuf::from(std::env::var_os("TOMOAI_STAIR_REVISION_DRAFT").unwrap());
        let carrier = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_STAIR_REVISION_OUT").unwrap());
        let controls = inspect(&draft).unwrap();
        let r:StairRevisionRequest=serde_json::from_value(json!({"schema":"tomoai.stair-family-revision/1","source_checkpoint_sha256":controls["source_checkpoint_sha256"],"prototype":"stair-plate","changes":{"riser_counts":[5,6],"tread_depths_mm":[360,300],"clear_width_mm":1000}})).unwrap();
        let result = run(&r, &draft, &carrier, &pin, &out).unwrap();
        assert_eq!(result["source_revision"], 40);
        assert_eq!(result["successor_revision"], 41);
        assert_eq!(result["old_member_count"], 14);
        assert_eq!(result["new_member_count"], 13);
        assert_eq!(result["world_occurrences_checked"], 15);
        assert_eq!(result["unrelated_native_graph_preserved"], true);
        assert_eq!(result["native_history_undo_steps"], 1);
        assert_eq!(result["after_parameters"]["total_rise_mm"], 3000);
        assert_eq!(result["after_parameters"]["clear_width_mm"], 1000);
        assert_eq!(result["after_parameters"]["riser_counts"], json!([5, 6]));
        assert_eq!(result["project_write_authorized"], false);
        assert_eq!(
            digest(&read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP).unwrap()),
            controls["source_checkpoint_sha256"].as_str().unwrap()
        );
    }
}
