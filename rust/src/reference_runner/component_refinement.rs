//! Local edits to existing, accepted orthogonal component layout recipes. A
//! change updates existing definition members, never a new whole document.
use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    checkpoint_sha256: String,
    revision: u64,
    receipt_sha256: String,
    prototype: String,
    part: String,
    change: Change,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Size { size_mm: [i64; 3] },
    RepeatPitch { repeat_index: usize, pitch_mm: i64 },
    AtomicRepeatPitch { repeat_index: usize, pitch_mm: i64 },
}
struct Delta {
    next_recipe: Value,
    next: Value,
    selected: BTreeSet<String>,
    stage: Value,
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(|| bad("layout rows"))
}
fn delta(raw: &[u8], old: &Value, r: &Request) -> Result<Delta> {
    if crate::component_layout::prepare_component_layout(raw)? != *old
        || old["schema"] != "tomoai.component-layout-plan/1"
        || old["evidence"]["state"] != "explicit_concept"
        || old.get("declared_support").is_some()
        || old.get("fixed_window_families").is_some()
        || old["document_manifest_template"]["schema"] != "tomoai.reference-document-assembly/1"
    {
        return Err(bad("current flat rectangular concept without dependent family/support constraints required"));
    }
    let mut recipe: Value =
        crate::request::strict_json_bounded(raw, crate::component_layout::MAX_INPUT)
            .map_err(|_| bad("strict accepted layout JSON"))?;
    // Freeze independent explicit prototypes before editing: changing the
    // base or one variant must not mutate another definition by inheritance.
    crate::component_layout::expand_prototype_variants(&mut recipe)?;
    let proto = recipe["prototypes"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|p| p["key"] == r.prototype))
        .ok_or_else(|| bad("prototype key not found"))?;
    let part = proto["parts"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|p| p["key"] == r.part))
        .ok_or_else(|| bad("part key not found"))?;
    match r.change {
        Change::Size { size_mm } => part["rect"]["size_mm"] = json!(size_mm),
        Change::RepeatPitch {
            repeat_index,
            pitch_mm,
        }
        | Change::AtomicRepeatPitch {
            repeat_index,
            pitch_mm,
        } => {
            let rep = part["repeats"]
                .as_array_mut()
                .and_then(|a| a.get_mut(repeat_index))
                .ok_or_else(|| bad("repeat index not found"))?;
            rep["pitch_mm"] = json!(pitch_mm);
        }
    }
    let next = crate::component_layout::prepare_component_layout(&encode(&recipe)?)?;
    if old["document_manifest_template"] != next["document_manifest_template"]
        || old["world_protected_voids"] != next["world_protected_voids"]
        || old["evidence"] != next["evidence"]
    {
        return Err(bad(
            "refinement would alter ownership, evidence or protected void identities",
        ));
    }
    let pa = crate::parametric_building::delta_commands(&old["assembly_plan"])?;
    let pb = crate::parametric_building::delta_commands(&next["assembly_plan"])?;
    if pa.keys().ne(pb.keys()) {
        return Err(bad("refinement changes native member identities"));
    }
    let selected = pa
        .iter()
        .filter(|(k, v)| pb.get(*k) != Some(*v))
        .map(|(k, _)| k.clone())
        .collect::<BTreeSet<_>>();
    if !(1..=64).contains(&selected.len()) {
        return Err(bad("no changed members or more than 64 changed members"));
    }
    let owner = format!("p{}-{}-{}-", r.prototype.len(), r.prototype, r.part);
    if selected.iter().any(|k| !k.starts_with(&owner)) {
        return Err(bad("refinement changed unrelated part"));
    }
    let mut stage = next["assembly_plan"].clone();
    let components = rows(&stage["components"])?
        .iter()
        .filter(|v| v["id"].as_str().is_some_and(|id| selected.contains(id)))
        .cloned()
        .collect::<Vec<_>>();
    let mut claims = BTreeSet::new();
    for row in &components {
        for c in rows(&row["claims"])? {
            claims.insert(str_key_value(c)?.to_owned());
        }
    }
    let filtered = rows(&stage["claims"])?
        .iter()
        .filter(|v| v["id"].as_str().is_some_and(|id| claims.contains(id)))
        .cloned()
        .collect::<Vec<_>>();
    let commands = selected.iter().map(|id| pb[id].clone()).collect::<Vec<_>>();
    stage["components"] = json!(components);
    stage["claims"] = json!(filtered);
    stage["component_count"] = json!(selected.len());
    stage["protected_voids"] = json!([]);
    stage["batches"] =
        json!([{"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}]);
    stage["scope"] = json!("selected_component_seed_delta_not_a_document");
    Ok(Delta {
        next_recipe: recipe,
        next,
        selected,
        stage,
    })
}
fn str_key_value(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("claim key missing"))
}

/// The same-run Journal persists the exact accepted compiler arguments, not a
/// document command supplied by the model. The old receipt remains unchanged.
pub(crate) fn run_accepted_layout(
    raw: &[u8],
    plan: &Value,
    binding: &Value,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    if binding["arguments_sha256"] != digest(raw)
        || crate::component_layout::prepare_component_layout(raw)? != *plan
    {
        return Err(bad("accepted component recipe differs"));
    }
    let result = run_agent_draft(plan, binding, native, pin, out)?;
    write_new(&out.join("accepted-layout-recipe.json"), raw)?;
    Ok(result)
}

fn atomic_station_command(recipe: &[u8], r: &Request, graph: &Value) -> Result<Value> {
    let Change::AtomicRepeatPitch {
        repeat_index,
        pitch_mm,
    } = r.change
    else {
        return Err(bad("not atomic pitch"));
    };
    let mut input: Value = serde_json::from_slice(recipe).map_err(|_| bad("recipe JSON"))?;
    crate::component_layout::expand_prototype_variants(&mut input)?;
    let proto = rows(&input["prototypes"])?
        .iter()
        .find(|p| p["key"] == r.prototype)
        .ok_or_else(|| bad("prototype"))?;
    let part = rows(&proto["parts"])?
        .iter()
        .find(|p| p["key"] == r.part)
        .ok_or_else(|| bad("part"))?;
    let reps = rows(&part["repeats"])?;
    if reps.len() != 1 || repeat_index != 0 {
        return Err(bad("atomic station requires one actual repeat axis"));
    }
    let rep = &reps[0];
    let count = rep["count"]
        .as_u64()
        .filter(|n| (2..=64).contains(n))
        .ok_or_else(|| bad("station count"))?;
    let old_pitch = rep["pitch_mm"]
        .as_i64()
        .filter(|p| *p > 0 && *p % 125 == 0)
        .ok_or_else(|| bad("atomic original pitch must already be exact 125mm-grid"))?;
    if pitch_mm <= 0 || pitch_mm % 125 != 0 {
        return Err(bad(
            "atomic native station path requires exact 125mm pitch; no rounding",
        ));
    }
    let axis = match rep["axis"].as_u64() {
        Some(0) => "x",
        Some(1) => "y",
        Some(2) => "z",
        _ => return Err(bad("station axis")),
    };
    let prefix = format!("p{}-{}-{}-", r.prototype.len(), r.prototype, r.part);
    let mut ids = Vec::new();
    let mut definition = None;
    for ordinal in 0..count {
        let wanted = format!("{prefix}{ordinal:03}-000-000");
        let mut found = None;
        for obj in rows(&graph["objects"])? {
            let body: Value = serde_json::from_str(str_key(&obj["geometry"]["entity"], "archive")?)
                .map_err(|_| bad("station body"))?;
            if body["id"] == wanted {
                if found.is_some()
                    || definition
                        .as_ref()
                        .is_some_and(|d| d != &obj["owner"]["id"])
                {
                    return Err(bad("station identity differs"));
                }
                definition = Some(obj["owner"]["id"].clone());
                found = Some(str_key(obj, "id")?.to_owned());
            }
        }
        ids.push(found.ok_or_else(|| bad("station object absent"))?);
    }
    Ok(
        json!({"type":"document_edit","edit":{"kind":"block","edit":{"operation":"respace_body_stations","definition":definition.ok_or_else(||bad("definition absent"))?,"ordered_objects":ids,"axis":axis,"expected_pitch_mm":old_pitch,"new_pitch_mm":pitch_mm}}}),
    )
}
pub(super) fn verify_atomic_transition(old: &Value, new: &Value, expected: &Value) -> Result<()> {
    let (a, b) = (rows(&old["edits"])?, rows(&new["edits"])?);
    if old["cursor"] != a.len()
        || new["cursor"] != b.len()
        || b.len() != a.len() + 1
        || b.get(..a.len()) != Some(a.as_slice())
        || b.last()
            != Some(
                &json!({"records":[],"evolution":null,"document_mutation":true,"document":expected}),
            )
    {
        return Err(bad("atomic station history differs"));
    }
    let (mut x, mut y) = (old.clone(), new.clone());
    for k in ["revision", "cursor", "edits"] {
        x.as_object_mut()
            .ok_or_else(|| bad("history object"))?
            .remove(k);
        y.as_object_mut()
            .ok_or_else(|| bad("history object"))?
            .remove(k);
    }
    if x != y {
        return Err(bad("atomic station changed checkpoint metadata"));
    }
    Ok(())
}
/// Host-local discovery for an already reviewed isolated draft. Only compact
/// editable geometry parameters and native IDs are shown, never source text or paths.
pub fn inspect_local(draft: &Path, receipt_sha: &str, checkpoint_sha: &str) -> Result<Value> {
    let draft = fs::canonicalize(draft).map_err(|_| bad("source draft"))?;
    let mut pins = Vec::new();
    let recipe = pin_read(
        &mut pins,
        draft.join("accepted-layout-recipe.json"),
        crate::component_layout::MAX_INPUT,
        None,
    )?;
    let candidate_raw = pin_read(
        &mut pins,
        draft.join("agent-candidate.json"),
        8 * 1024 * 1024,
        None,
    )?;
    let receipt_raw = pin_read(
        &mut pins,
        draft.join("agent-draft-result.json"),
        4 * 1024 * 1024,
        Some(receipt_sha),
    )?;
    let receipt: Value = serde_json::from_slice(&receipt_raw).map_err(|_| bad("receipt JSON"))?;
    let old = crate::component_layout::prepare_component_layout(&recipe)?;
    if encode(&old)? != candidate_raw
        || receipt["candidate_sha256"] != digest(&candidate_raw)
        || receipt["binding"]["arguments_sha256"] != digest(&recipe)
        || receipt["native_document"]["native_checkpoint_sha256"] != checkpoint_sha
        || receipt["state"] != "isolated_native_document_verified"
        || receipt["project_write_authorized"] != false
        || old["evidence"]["state"] != "explicit_concept"
        || old.get("declared_support").is_some()
        || old.get("fixed_window_families").is_some()
        || old["document_manifest_template"]["schema"] != "tomoai.reference-document-assembly/1"
        || receipt["binding"]["source_evidence"]
            .get("reported_envelope")
            .is_some()
    {
        return Err(bad(
            "no editable component refinement controls for this receipt",
        ));
    }
    let seed = pin_read(
        &mut pins,
        draft.join("geometry/master.checkpoint.json"),
        MAX_CP,
        receipt["geometry"]["checkpoint_sha256"].as_str(),
    )?;
    let cp = pin_read(
        &mut pins,
        draft.join("document/master.checkpoint.json"),
        MAX_CP,
        Some(checkpoint_sha),
    )?;
    let mut manifest = old["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = json!(digest(&seed));
    let proof = crate::reference_document_assembly::verify(
        &crate::reference_document_assembly::prepare(&encode(&manifest)?, &seed)?,
        &seed,
        &cp,
    )?;
    if proof["native_graph_verified"] != true || proof["native_checkpoint_sha256"] != checkpoint_sha
    {
        return Err(bad("current native graph differs"));
    }
    let cp: Value = serde_json::from_slice(&cp).map_err(|_| bad("native checkpoint"))?;
    let g = graph(&cp)?;
    let mut ids = BTreeMap::new();
    for o in rows(&g["objects"])? {
        let body: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("native body archive"))?;
        ids.insert(
            str_key(&body, "id")?.to_owned(),
            json!({"body_id":body["id"],"object_id":o["id"],"definition_id":o["owner"]["id"]}),
        );
    }
    let mut r: Value = serde_json::from_slice(&recipe).map_err(|_| bad("layout recipe"))?;
    crate::component_layout::expand_prototype_variants(&mut r)?;
    let mut controls = Vec::new();
    for p in rows(&r["prototypes"])? {
        for part in rows(&p["parts"])? {
            let pk = str_key(p, "key")?;
            let key = str_key(part, "key")?;
            let prefix = format!("p{}-{}-{}-", pk.len(), pk, key);
            let members = ids
                .iter()
                .filter(|(id, _)| {
                    id.starts_with(&prefix)
                        && id[prefix.len()..]
                            .split('-')
                            .all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
                })
                .map(|(_, v)| v.clone())
                .collect::<Vec<_>>();
            if members.is_empty() {
                return Err(bad("control has no actual native member"));
            }
            controls.push(json!({"prototype":pk,"part":key,"role":part["role"],"size_mm":part["rect"]["size_mm"],"origin_mm":part["rect"]["origin_mm"],"repeats":part["repeats"],"members":members}));
        }
    }
    verify_all_pins(&pins)?;
    Ok(
        json!({"schema":"tomoai.component-refinement-controls/1","receipt_sha256":receipt_sha,"checkpoint_sha256":checkpoint_sha,"revision":cp["revision"],"controls":controls,"operations":[{"kind":"size","size_mm":"positive integer-mm triple"},{"kind":"repeat_pitch","repeat_index":"existing index","pitch_mm":"positive integer mm; multiple native undo steps"},{"kind":"atomic_repeat_pitch","repeat_index":0,"pitch_mm":"existing one-axis certified 125mm-grid; no rounding; native may refuse"}],"execution_authorized":false,"changes_existing_project":false,"native_members_verified":true}),
    )
}
/// Operator chose a public/synthetic isolated draft. Compute current pins locally;
/// the following inference projection never carries a path, file, digest or UUID.
pub(crate) fn inspect_current(draft: &Path) -> Result<Value> {
    if !draft.is_absolute() {
        return Err(bad("absolute isolated draft required"));
    }
    let draft = fs::canonicalize(draft).map_err(|_| bad("isolated draft path"))?;
    regular_canonical_artifact(&draft.join("agent-draft-result.json"))?;
    regular_canonical_artifact(&draft.join("document/master.checkpoint.json"))?;
    let r = digest_file(&draft.join("agent-draft-result.json"), 4 * 1024 * 1024)?;
    let c = digest_file(
        &draft.join("document/master.checkpoint.json"),
        MAX_CP as u64,
    )?;
    inspect_local(&draft, &r, &c)
}
pub(crate) fn refinement_frame(prompt: &str, controls: &Value) -> Result<Vec<u8>> {
    if prompt.trim().is_empty() || prompt.len() > 8192 {
        return Err(bad("bounded natural refinement request"));
    }
    let compact=rows(&controls["controls"])?.iter().map(|v|json!({"prototype":v["prototype"],"part":v["part"],"role":v["role"],"origin_mm":v["origin_mm"],"size_mm":v["size_mm"],"repeats":v["repeats"],"member_count":v["members"].as_array().map(Vec::len)})).collect::<Vec<_>>();
    encode(
        &json!({"schema":"tomoai.component-refinement-turn/1","original":prompt,"current_controls":compact,"offers":["refine_existing_component","stop"],"scope":"One existing public concept prototype part; change size or pitch only. All occurrences sharing its Block change. Keep other geometry, materials, groups and protected voids. Not a current project, no new members. Do not infer which part if ambiguous. Never round the requested millimetres. For an existing one-axis repeat choose atomic_repeat_pitch only if requested pitch and original pitch are exact multiples of 125mm; otherwise repeat_pitch. Native may refuse unsupported contact/geometry. No measurement or construction claim.","reply_contract":{"exactly_one_json_object":[{"type":"refine","prototype":"exact current key","part":"exact current key","change":{"kind":"size","size_mm":["X integer mm","Y integer mm","Z integer mm"]}},{"type":"refine","prototype":"exact current key","part":"exact current key","change":{"kind":"repeat_pitch or atomic_repeat_pitch","repeat_index":"existing integer index","pitch_mm":"positive integer mm"}},{"type":"stop","reason":"ambiguous_or_unsupported"}],"no_extra_fields":true}}),
    )
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum RefinementDecision {
    Refine {
        prototype: String,
        part: String,
        change: Value,
    },
    Stop {
        reason: StopReason,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum StopReason {
    AmbiguousOrUnsupported,
}
/// Host maps a model's one logical selection to the exact inspected receipt;
/// model never supplies selected native IDs, revisions, hashes, paths or commands.
pub(crate) fn bind_refinement_decision(raw: &[u8], controls: &Value) -> Result<Option<Vec<u8>>> {
    let decision: RefinementDecision = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 8192)
            .map_err(|_| bad("strict refinement decision JSON"))?,
    )
    .map_err(|_| bad("expected one refinement or stop decision"))?;
    let (prototype, part, change) = match decision {
        RefinementDecision::Stop {
            reason: StopReason::AmbiguousOrUnsupported,
        } => return Ok(None),
        RefinementDecision::Refine {
            prototype,
            part,
            change,
        } => (prototype, part, change),
    };
    if !rows(&controls["controls"])?
        .iter()
        .any(|v| v["prototype"] == prototype && v["part"] == part)
    {
        return Err(bad("chosen logical part absent from current controls"));
    }
    serde_json::from_value::<Change>(change.clone())
        .map_err(|_| bad("typed positive integer-mm component change"))?;
    let v = json!({"schema":"tomoai.component-refinement/1","checkpoint_sha256":controls["checkpoint_sha256"],"receipt_sha256":controls["receipt_sha256"],"revision":controls["revision"],"prototype":prototype,"part":part,"change":change});
    Ok(Some(encode(&v)?))
}
/// Trusted local host only; never advertised as a model tool. One explicit
/// edit to the selected original draft, output always a new isolated folder.
pub fn run_local(
    raw: &[u8],
    draft: &Path,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed
        || !draft.is_absolute()
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "local approval, pinned native and fresh destination required",
        ));
    }
    let request: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 16384)
            .map_err(|_| bad("strict refinement JSON"))?,
    )
    .map_err(|_| bad("component refinement request"))?;
    if request.schema != "tomoai.component-refinement/1" {
        return Err(bad("component refinement schema"));
    }
    let draft = fs::canonicalize(draft).map_err(|_| bad("source draft path"))?;
    let mut pins = Vec::new();
    let recipe = pin_read(
        &mut pins,
        draft.join("accepted-layout-recipe.json"),
        crate::component_layout::MAX_INPUT,
        None,
    )?;
    let candidate_raw = pin_read(
        &mut pins,
        draft.join("agent-candidate.json"),
        8 * 1024 * 1024,
        None,
    )?;
    let binding_raw = pin_read(
        &mut pins,
        draft.join("agent-binding.json"),
        1024 * 1024,
        None,
    )?;
    let receipt_raw = pin_read(
        &mut pins,
        draft.join("agent-draft-result.json"),
        4 * 1024 * 1024,
        Some(&request.receipt_sha256),
    )?;
    let old: Value = serde_json::from_slice(&candidate_raw).map_err(|_| bad("candidate JSON"))?;
    let binding: Value = serde_json::from_slice(&binding_raw).map_err(|_| bad("binding JSON"))?;
    let receipt: Value = serde_json::from_slice(&receipt_raw).map_err(|_| bad("receipt JSON"))?;
    if receipt["state"] != "isolated_native_document_verified"
        || receipt["binding"] != binding
        || receipt["candidate_sha256"] != digest(&candidate_raw)
        || binding["plan_sha256"] != digest(&candidate_raw)
        || binding["arguments_sha256"] != digest(&recipe)
        || binding["source_evidence"]
            .get("reported_envelope")
            .is_some()
        || receipt["native_document"]["native_checkpoint_sha256"] != request.checkpoint_sha256
        || receipt["project_write_authorized"] != false
    {
        return Err(bad(
            "original accepted plan, receipt or source constraints changed",
        ));
    }
    let d = delta(&recipe, &old, &request)?;
    let seed_path = draft.join("geometry/master.checkpoint.json");
    let seed_raw = pin_read(
        &mut pins,
        seed_path.clone(),
        MAX_CP,
        receipt["geometry"]["checkpoint_sha256"].as_str(),
    )?;
    let cp_raw = pin_read(
        &mut pins,
        draft.join("document/master.checkpoint.json"),
        MAX_CP,
        Some(&request.checkpoint_sha256),
    )?;
    let cp: Value = serde_json::from_slice(&cp_raw).map_err(|_| bad("source checkpoint JSON"))?;
    if cp["revision"] != request.revision {
        return Err(bad("source revision differs"));
    }
    let seed_rev = receipt["geometry"]["native_revision"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("source seed revision"))?;
    let (seed_sha, old_bodies, mut bounds) = archive(&seed_path, seed_rev)?;
    let cmds = crate::parametric_building::delta_commands(&old["assembly_plan"])?;
    if old_bodies.keys().ne(cmds.keys()) || seed_sha != digest(&seed_raw) {
        return Err(bad("source seed identity differs"));
    }
    for (id, c) in &cmds {
        let expected = command_bbox(c)?;
        let actual = bounds[id];
        if (0..3).any(|i| {
            (expected.0[i] - actual.0[i]).abs() > 1e-9 || (expected.1[i] - actual.1[i]).abs() > 1e-9
        }) {
            return Err(bad("source seed bounds changed"));
        }
    }
    let mut manifest = old["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = json!(seed_sha);
    let doc_plan = crate::reference_document_assembly::prepare(&encode(&manifest)?, &seed_raw)?;
    let proof = crate::reference_document_assembly::verify(&doc_plan, &seed_raw, &cp_raw)?;
    if proof["native_graph_verified"] != true
        || proof["source_body_archives_byte_identical"] != old_bodies.len()
        || proof["native_checkpoint_sha256"] != request.checkpoint_sha256
    {
        return Err(bad("source document graph differs from accepted seed"));
    }
    verify_all_pins(&pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh refinement destination"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("refinement destination"))?;
    json_new(&dir.join("next-layout-recipe.json"), &d.next_recipe)?;
    json_new(&dir.join("next-layout-plan.json"), &d.next)?;
    let result =
        run_compiled_reference_plan(d.stage, native, pin, &dir.join("selected-seeds"), true)?;
    let n = d.selected.len();
    let partial = dir.join("selected-seeds/master.checkpoint.json");
    let (sha, actual, new_bounds) = archive(&partial, n)?;
    if result["checkpoint_sha256"] != sha || actual.keys().ne(d.selected.iter()) {
        return Err(bad("selected seed readback differs"));
    }
    let partial_raw = read_bounded(&partial, MAX_CP)?;
    if digest(&partial_raw) != sha {
        return Err(bad("selected seeds changed"));
    }
    let seed_cp: Value =
        serde_json::from_slice(&partial_raw).map_err(|_| bad("selected checkpoint JSON"))?;
    bounds.extend(new_bounds);
    let (world, voids) = verify_world(&d.next, &bounds)?;
    let (expected, replacements) =
        replacement_edits(graph(&cp)?, &raw_archives(&seed_cp)?, &d.selected)?;
    let atomic = matches!(request.change, Change::AtomicRepeatPitch { .. });
    let commands = if atomic {
        vec![atomic_station_command(&recipe, &request, graph(&cp)?)?]
    } else {
        replacements
    };
    let edits = commands.len();
    verify_all_pins(&pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native binary changed"));
    }
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &cp_raw)?;
    let batch = dir.join("successor.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":request.revision,"commands":commands}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    let response = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 0)?;
    let next_raw = read_bounded(&successor, MAX_CP)?;
    let next: Value =
        serde_json::from_slice(&next_raw).map_err(|_| bad("successor checkpoint JSON"))?;
    let rev = request
        .revision
        .checked_add(edits as u64)
        .ok_or_else(|| bad("revision overflow"))?;
    if response["ok"] != true
        || response["base_revision"] != request.revision
        || response["revision"] != rev
        || next["revision"] != rev
        || graph(&next)? != &expected
    {
        return Err(bad("successor native graph differs"));
    }
    if atomic {
        verify_atomic_transition(&cp, &next, &expected)?;
    } else {
        verify_transition(&cp, &next, &commands)?;
    }
    verify_all_pins(&pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native binary changed"));
    }
    let report = json!({"schema":"tomoai.component-refinement-result/1","state":"isolated_same_history_component_successor_verified","source_checkpoint_sha256":request.checkpoint_sha256,"source_revision":request.revision,"successor_revision":rev,"successor_checkpoint_sha256":digest(&next_raw),"source_receipt_sha256":request.receipt_sha256,"selected_body_ids":d.selected,"selected_seed_count":n,"retained_seed_count":old_bodies.len()-n,"native_undo_steps":edits,"single_undo":edits==1,"world_occurrences_checked":world,"protected_voids_checked":voids,"binding":binding,"new_full_document_generated":false,"project_write_authorized":false});
    json_new(&dir.join("result.json"), &report)?;
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let part = |key: &str, role: &str, rect: Value, repeats: Value| json!({"key":key,"role":role,"rect":rect,"repeats":repeats,"material":"red","basis":"explicit_concept_assumption","photo_region_note":"concept dimensions"});
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"panel","evidence":{"kind":"explicit_concept"},"materials":[{"key":"red","rgb":[150,50,50]}],"prototypes":[{"key":"screen","extent_mm":[3000,500,3000],"parts":[part("base","floor",json!({"origin_mm":[0,0,0],"size_mm":[3000,500,250]}),json!([])),part("fin","facade_frame",json!({"origin_mm":[250,0,250],"size_mm":[250,250,2500]}),json!([{"axis":0,"count":3,"pitch_mm":750}]))],"protected_voids":[{"origin_mm":[0,250,250],"size_mm":[3000,250,2500]}]}],"instances":[{"key":"screen-a","prototype":"screen","group":"floor-a","origin_mm":[0,0,0]},{"key":"screen-b","prototype":"screen","group":"floor-b","origin_mm":[0,0,3500]}]})
    }
    fn request(pitch: i64) -> Request {
        Request {
            schema: "tomoai.component-refinement/1".into(),
            checkpoint_sha256: String::new(),
            revision: 0,
            receipt_sha256: String::new(),
            prototype: "screen".into(),
            part: "fin".into(),
            change: Change::RepeatPitch {
                repeat_index: 0,
                pitch_mm: pitch,
            },
        }
    }
    #[test]
    fn refinement_model_frame_only_contains_public_logical_controls_and_binds_one_decision() {
        let controls = json!({"receipt_sha256":"receipt-secret","checkpoint_sha256":"checkpoint-secret","revision":12,"controls":[{"prototype":"screen","part":"fin","role":"facade_frame","origin_mm":[250,0,250],"size_mm":[250,250,2500],"repeats":[{"axis":0,"count":3,"pitch_mm":750}],"members":[{"object_id":"private-native-id"}]}]});
        let prompt = "把三根立面竖向构件的间距改为1米，不改底座。";
        let frame = refinement_frame(prompt, &controls).unwrap();
        let v: Value = serde_json::from_slice(&frame).unwrap();
        assert_eq!(v["original"], prompt);
        let text = String::from_utf8(frame).unwrap();
        for secret in ["receipt-secret", "checkpoint-secret", "private-native-id"] {
            assert!(!text.contains(secret));
        }
        let choice = json!({"type":"refine","prototype":"screen","part":"fin","change":{"kind":"atomic_repeat_pitch","repeat_index":0,"pitch_mm":1000}});
        let bound = bind_refinement_decision(&encode(&choice).unwrap(), &controls)
            .unwrap()
            .unwrap();
        let req: Value = serde_json::from_slice(&bound).unwrap();
        assert_eq!(req["revision"], 12);
        assert_eq!(req["checkpoint_sha256"], "checkpoint-secret");
        assert_eq!(req["change"]["pitch_mm"], 1000);
        let mut invalid = choice.clone();
        invalid["checkpoint_sha256"] = json!("fake");
        assert!(bind_refinement_decision(&encode(&invalid).unwrap(), &controls).is_err());
        invalid = choice;
        invalid["part"] = json!("other");
        assert!(bind_refinement_decision(&encode(&invalid).unwrap(), &controls).is_err());
        assert!(bind_refinement_decision(
            br#"{"type":"stop","reason":"ambiguous_or_unsupported"}"#,
            &controls
        )
        .unwrap()
        .is_none());
    }
    #[test]
    fn selected_repeat_pitch_keeps_manifest_and_voids() {
        let raw = encode(&fixture()).unwrap();
        let old = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let d = delta(&raw, &old, &request(1000)).unwrap();
        assert_eq!(d.selected.len(), 2);
        assert_eq!(d.next["world_components"].as_array().unwrap().len(), 8);
        assert_eq!(
            d.next["world_protected_voids"],
            old["world_protected_voids"]
        );
        assert_eq!(
            d.next["document_manifest_template"],
            old["document_manifest_template"]
        );
        assert!(delta(&raw, &old, &request(100)).is_err());
        assert!(delta(&raw, &old, &request(750)).is_err());
    }
    fn variant_fixture() -> Value {
        let mut v = fixture();
        v["prototype_variants"] = json!([{"key":"screen-upper","base":"screen","extent_mm":[3250,500,3000],"part_overrides":[{"key":"base","size_mm":[3250,500,250]}],"protected_voids":[{"origin_mm":[0,250,250],"size_mm":[3250,250,2500]}]}]);
        v["instances"][1]["prototype"] = json!("screen-upper");
        v
    }
    #[test]
    fn variant_refinement_materializes_only_successor_and_protects_other_block() {
        let original = variant_fixture();
        let raw = encode(&original).unwrap();
        let old = crate::component_layout::prepare_component_layout(&raw).unwrap();
        for owner in ["screen", "screen-upper"] {
            let mut edit = request(1000);
            edit.prototype = owner.into();
            let d = delta(&raw, &old, &edit).unwrap();
            assert_eq!(d.selected.len(), 2);
            assert!(d.selected.iter().all(|id| id.starts_with(&format!(
                "p{}-{}-fin-",
                owner.len(),
                owner
            ))));
            assert!(d.next_recipe.get("prototype_variants").is_none());
            assert_eq!(d.next_recipe["prototypes"].as_array().unwrap().len(), 2);
            assert_eq!(
                d.next["document_manifest_template"],
                old["document_manifest_template"]
            );
            assert_eq!(
                d.next["world_protected_voids"],
                old["world_protected_voids"]
            );
        }
        assert_eq!(encode(&original).unwrap(), raw);
    }
    #[test]
    #[ignore = "requires an explicitly pinned native CLI, new isolated variant artifact paths"]
    fn actual_variant_refinement_preserves_independent_native_members() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_COMPONENT_REFINEMENT_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&variant_fixture()).unwrap();
        let old = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&old).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        let report = run_accepted_layout(&raw, &old, &binding, &native, &pin, &draft).unwrap();
        let receipt_sha = digest(&fs::read(draft.join("agent-draft-result.json")).unwrap());
        let cp = report["native_document"]["native_checkpoint_sha256"]
            .as_str()
            .unwrap();
        let controls = inspect_local(&draft, &receipt_sha, cp).unwrap();
        assert!(controls["controls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["prototype"] == "screen-upper"
                && c["part"] == "fin"
                && c["members"].as_array().unwrap().len() == 3));
        let req = json!({"schema":"tomoai.component-refinement/1","checkpoint_sha256":cp,"revision":report["native_document"]["native_revision"],"receipt_sha256":receipt_sha,"prototype":"screen-upper","part":"fin","change":{"kind":"atomic_repeat_pitch","repeat_index":0,"pitch_mm":1000}});
        let changed = run_local(
            &encode(&req).unwrap(),
            &draft,
            &native,
            &pin,
            &root.join("edited"),
            true,
        )
        .unwrap();
        assert_eq!(changed["selected_seed_count"], 2);
        assert_eq!(changed["world_occurrences_checked"], 8);
        assert_eq!(changed["protected_voids_checked"], 2);
        assert_eq!(changed["native_undo_steps"], 1);
        let original: Value = serde_json::from_slice(
            &fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
        )
        .unwrap();
        let successor = root.join("edited/successor.checkpoint.json");
        let next: Value = serde_json::from_slice(&fs::read(&successor).unwrap()).unwrap();
        let history = root.join("history-proof");
        fs::create_dir(&history).unwrap();
        let undo_batch = history.join("undo.batch.json");
        let undo_cp = history.join("undo.checkpoint.json");
        json_new(&undo_batch,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":next["revision"],"commands":[{"type":"undo"}]})).unwrap();
        assert_eq!(
            execute_stage(
                &native,
                &history,
                &undo_batch,
                Some(&successor),
                &undo_cp,
                0
            )
            .unwrap()["ok"],
            true
        );
        let undone: Value = serde_json::from_slice(&fs::read(&undo_cp).unwrap()).unwrap();
        assert_eq!(graph(&undone).unwrap(), graph(&original).unwrap());
        let redo_batch = history.join("redo.batch.json");
        let redo_cp = history.join("redo.checkpoint.json");
        json_new(&redo_batch,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":undone["revision"],"commands":[{"type":"redo"}]})).unwrap();
        assert_eq!(
            execute_stage(&native, &history, &redo_batch, Some(&undo_cp), &redo_cp, 1).unwrap()
                ["ok"],
            true
        );
        let redone: Value = serde_json::from_slice(&fs::read(&redo_cp).unwrap()).unwrap();
        assert_eq!(graph(&redone).unwrap(), graph(&next).unwrap());

        assert_eq!(
            fs::read(draft.join("accepted-layout-recipe.json")).unwrap(),
            raw
        );
    }
    #[test]
    #[ignore = "requires an explicitly pinned native CLI, new isolated artifact paths"]
    fn actual_component_layout_refinement_preserves_native_history() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_COMPONENT_REFINEMENT_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&fixture()).unwrap();
        let old = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&old).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        let report = run_accepted_layout(&raw, &old, &binding, &native, &pin, &draft).unwrap();
        let request = json!({"schema":"tomoai.component-refinement/1","checkpoint_sha256":report["native_document"]["native_checkpoint_sha256"],"revision":report["native_document"]["native_revision"],"receipt_sha256":digest(&fs::read(draft.join("agent-draft-result.json")).unwrap()),"prototype":"screen","part":"fin","change":{"kind":"repeat_pitch","repeat_index":0,"pitch_mm":1000}});
        let result = run_local(
            &encode(&request).unwrap(),
            &draft,
            &native,
            &pin,
            &root.join("edited"),
            true,
        )
        .unwrap();
        assert_eq!(result["selected_seed_count"], 2);
        assert_eq!(result["retained_seed_count"], 2);
        assert_eq!(result["world_occurrences_checked"], 8);
        assert_eq!(result["protected_voids_checked"], 2);
        assert_eq!(result["native_undo_steps"], 2);
    }
}
