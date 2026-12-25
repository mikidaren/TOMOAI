//! Verified multi-member facade seed preparation. All selected members are
//! bound to the SAME cold head. Native scratch work creates only replacement
//! seeds; no edit to the head is performed until an atomic batch is available.
use super::*;
#[path = "facade_pattern_tapered.rs"]
pub mod tapered;

struct PlannedTarget {
    prep: PreparedSplit,
    parts: Vec<Part>,
    logical: Value,
}
struct Prepared {
    head: Head,
    expected: Value,
    edit_rows: Vec<Value>,
    all_ids: BTreeSet<String>,
    report: Value,
}
fn select(head: &Head, raw: &[u8]) -> Result<(Value, Vec<PlannedTarget>, BTreeSet<String>)> {
    let current = json!({"controls":head.controls,"receipt_sha256":head.receipt_sha,"checkpoint_sha256":head.cp_sha,"revision":head.cp["revision"]});
    let nominal = crate::facade_pattern::prepare_facade_pattern(raw, &current, head.placed)?;
    let mut targets = Vec::new();
    let mut all_ids = BTreeSet::new();
    for t in rows(&nominal["targets"])? {
        let c = head
            .controls
            .iter()
            .find(|c| c["prototype"] == t["prototype"] && c["part"] == t["part"])
            .ok_or_else(|| bad("facade selected control absent"))?;
        let parts: Vec<Part> = serde_json::from_value(t["parts"].clone())
            .map_err(|_| bad("facade replacement part list"))?;
        let prep = prepare_split(head, c, &parts)?;
        if prep.ids.iter().any(|id| !all_ids.insert(id.clone())) {
            return Err(bad("facade batch replacement identity collision"));
        }
        targets.push(PlannedTarget {
            prep,
            parts,
            logical: json!({"prototype":t["prototype"],"part":t["part"],"role":t["role"]}),
        });
    }
    Ok((nominal, targets, all_ids))
}

// Reuse the proved single-member graph delta, but apply it to one combined
// expectation. Every single proof was computed from the original graph, not a
// partially edited predecessor. This retains exact ordering of all member lists.
fn merge_proved(expected: &mut Value, single: &Value, p: &PreparedSplit) -> Result<()> {
    let new_rows = p
        .ids
        .iter()
        .map(|id| {
            rows(&single["objects"])?
                .iter()
                .find(|v| v["id"] == id.as_str())
                .cloned()
                .ok_or_else(|| bad("proved replacement missing"))
        })
        .collect::<Result<Vec<_>>>()?;
    merge_replacement_rows(expected, &p.source, &p.def, &p.ids, new_rows)
}
pub(super) fn merge_replacement_rows(
    expected: &mut Value,
    source: &str,
    definition: &str,
    ids: &[String],
    new_rows: Vec<Value>,
) -> Result<()> {
    let objects = expected["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("objects"))?;
    let i = objects
        .iter()
        .position(|o| o["id"] == source)
        .ok_or_else(|| bad("combined source object missing"))?;
    objects.splice(i..=i, new_rows);
    let d = expected["definitions"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|d| d["id"] == definition))
        .ok_or_else(|| bad("combined source definition missing"))?;
    let m = d["members"]
        .as_array_mut()
        .ok_or_else(|| bad("definition members"))?;
    let i = m
        .iter()
        .position(|v| v.as_str() == Some(source))
        .ok_or_else(|| bad("combined definition membership missing"))?;
    m.splice(i..=i, ids.iter().map(|id| json!(id)));
    for group in expected["groups"]
        .as_array_mut()
        .ok_or_else(|| bad("groups"))?
    {
        let m = group["members"]
            .as_array_mut()
            .ok_or_else(|| bad("group members"))?;
        if let Some(i) = m.iter().position(|v| v.as_str() == Some(source)) {
            m.splice(i..=i, ids.iter().map(|id| json!(id)));
        }
    }
    Ok(())
}

fn seed_report(
    head: &Head,
    raw: &[u8],
    nominal: &Value,
    target_count: usize,
    replacement_count: usize,
    expected: &Value,
    edit_rows: &[Value],
    receipts: &[Value],
) -> Result<Value> {
    Ok(
        json!({"schema":"tomoai.facade-pattern-seed-proof/1","state":"native_replacement_seeds_verified_source_document_unchanged","source_checkpoint_sha256":head.cp_sha,"source_receipt_sha256":head.receipt_sha,"source_revision":head.cp["revision"],"request_sha256":digest(raw),"nominal_result_occurrences":nominal["nominal_result_occurrences"],"target_count":target_count,"new_parts":replacement_count,"expected_graph_sha256":digest(&encode(&expected)?),"prepared_native_rows_sha256":digest(&encode(&json!(edit_rows))?),"member_seed_proofs":receipts,"native_replacement_seeds_verified":true,"successor_document_written":false,"project_write_authorized":false,"visibility_verified":false}),
    )
}

fn prepare_and_prove(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    expected_receipt: &str,
    expected_checkpoint: &str,
    expected_revision: Option<u64>,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Prepared> {
    if !allowed
        || !out.is_absolute()
        || out.exists()
        || !native.is_absolute()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "explicit fresh isolated facade seed preparation and pinned CLI required",
        ));
    }
    let head = load_chain(draft, previous)?;
    if head.receipt_sha != expected_receipt
        || head.cp_sha != expected_checkpoint
        || expected_revision.is_some_and(|r| head.cp["revision"] != r)
    {
        return Err(bad("facade displayed head changed"));
    }
    let (nominal, targets, all_ids) = select(&head, raw)?;
    verify_all_pins(&head.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh facade seed directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("facade seed directory"))?;
    write_new(&dir.join("request.json"), raw)?;
    let mut expected = graph(&head.cp)?.clone();
    let mut edit_rows = Vec::new();
    let mut receipts = Vec::new();
    for (ordinal, t) in targets.iter().enumerate() {
        verify_all_pins(&head.pins)?;
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("native carrier changed before facade seeds"));
        }
        let subdir = dir.join(format!("member-{ordinal:03}"));
        fs::create_dir(&subdir).map_err(|_| bad("fresh per-member seed directory"))?;
        let batch = subdir.join("subparts.batch.json");
        json_new(
            &batch,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":t.prep.commands}),
        )?;
        let seed = subdir.join("subparts.checkpoint.json");
        let result = execute_stage(native, &subdir, &batch, None, &seed, 0)?;
        if result["ok"] != true || result["revision"] != t.prep.commands.len() {
            return Err(bad("native facade member seeds incomplete"));
        }
        let seed_raw = read_bounded(&seed, MAX_CP)?;
        let (single, command) = prove_split(&head, &t.prep, &t.parts, &seed, &seed_raw)?;
        merge_proved(&mut expected, &single, &t.prep)?;
        // Exactly the native single-edit DTO obtained from prove_split, minus
        // the operation tag. Only the future atomic native carrier consumes it.
        let mut row = command["edit"]["edit"].clone();
        row.as_object_mut()
            .ok_or_else(|| bad("proved native edit row"))?
            .remove("operation");
        edit_rows.push(row);
        receipts.push(json!({"target":t.logical,"seed_checkpoint_sha256":digest(&seed_raw),"replacement_count":t.prep.ids.len(),"seed_command_count":t.prep.commands.len(),"source_chart_inherited":t.prep.chart.is_some()}));
    }
    verify_all_pins(&head.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed after facade seeds"));
    }
    let report = seed_report(
        &head,
        raw,
        &nominal,
        targets.len(),
        all_ids.len(),
        &expected,
        &edit_rows,
        &receipts,
    )?;
    json_new(&dir.join("seed-proof.json"), &report)?;
    Ok(Prepared {
        head,
        expected,
        edit_rows,
        all_ids,
        report,
    })
}

// Model offers are generated only from the host's current verified actual
// rectangular body inventory. Non-rectangular/tapered members stay unoffered.
pub(super) fn eligible(head: &Head) -> Result<Vec<Value>> {
    let g = graph(&head.cp)?;
    let mut out = Vec::new();
    for c in &head.controls {
        if !matches!(c["role"].as_str(), Some("facade_frame" | "glazing")) {
            continue;
        }
        let Some(o) = rows(&g["objects"])?
            .iter()
            .find(|o| o["id"] == c["object_id"])
        else {
            continue;
        };
        let Ok(body) = serde_json::from_str::<Value>(str_key(&o["geometry"]["entity"], "archive")?)
        else {
            continue;
        };
        if o["owner"]["id"] != c["definition_id"]
            || body["id"] != c["body_id"]
            || old_bounds(&body).is_err()
        {
            continue;
        }
        out.push(c.clone());
    }
    Ok(out)
}
pub(super) fn model_frame(packet: &mut Value, controls: &Value) -> Result<()> {
    let Some(c) = controls.get("facade_pattern_controls") else {
        return Ok(());
    };
    let c = rows(c)?;
    if c.is_empty() {
        return Ok(());
    }
    let public = c
        .iter()
        .map(|v| json!({"prototype":v["prototype"],"part":v["part"],"role":v["role"]}))
        .collect::<Vec<_>>();
    packet["facade_pattern_targets"] = json!(public);
    packet["facade_pattern_remaining_world_occurrences"] = json!(
        1024 - controls["facade_world_occurrences"]
            .as_u64()
            .ok_or_else(|| bad("facade current count"))?
            .min(1024)
    );
    packet["offers"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!("refine_facade_pattern"));
    packet["facade_pattern_scope"]=json!("For a consistent facade refinement across multiple listed rectangular members, explicitly select every intended prototype/part/role from facade_pattern_targets. Each pattern shares the same box-relative integer-mm series across its targets; use different patterns for opposite orientations or sizes. Axis repeats count includes the first, with positive step_mm and distinct axes. Empty repeat is one part. All expanded parts must fit inside each original box without positive overlap; keep requested gaps. Use repeated ribs/rails instead of enumerating identical translated parts. All shared Block instances of each replaced definition member change together; the entire selected batch is one native edit. Only material subsets are supported, not added exterior material, taper, relocation or structural certification. Do not claim whole-building visibility or fidelity. If only a local subset can be changed, do not imply the entire facade was refined.");
    packet["reply_contract"]["exactly_one_json_object"].as_array_mut().unwrap().insert(0,json!({"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":"listed prototype","part":"listed part","role":"listed role"}],"series":[{"key_prefix":"short lowercase key","origin_mm":[0,0,0],"size_mm":["positive X mm","positive Y mm","positive Z mm"],"repeat":[{"axis":"x|y|z","count":"integer 2..64 including first","step_mm":"positive integer mm"}]}]}]}));
    Ok(())
}
pub(super) fn bind_model(raw: &[u8], controls: &Value) -> Result<Vec<u8>> {
    let c = controls
        .get("facade_pattern_controls")
        .ok_or_else(|| bad("facade pattern capability not offered"))?;
    let n = controls["facade_world_occurrences"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("facade current count"))?;
    let current = json!({"controls":c,"receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"]});
    crate::facade_pattern::prepare_facade_pattern(raw, &current, n)?;
    let decision = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict facade pattern decision"))?;
    encode(
        &json!({"schema":"tomoai.component-facade-pattern/1","receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"decision":decision}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bound {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    decision: Value,
}
pub(super) fn run_bound(
    value: Value,
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    let b: Bound = serde_json::from_value(value).map_err(|_| bad("strict bound facade pattern"))?;
    if b.schema != "tomoai.component-facade-pattern/1" {
        return Err(bad("bound facade pattern schema"));
    }
    let raw = encode(&b.decision)?;
    let p = prepare_and_prove(
        &raw,
        draft,
        previous,
        &b.receipt_sha256,
        &b.checkpoint_sha256,
        Some(b.revision),
        native,
        pin,
        out,
        allowed,
    )?;
    finish_atomic(p, native, pin, out)
}

// Group proven single member substitutions by their actual native definition,
// preserving original ordered member coverage and every direct instance ID.
// The existing verified flat-layout reader is the scope boundary: no guessed
// nested root ownership or implicit fork is introduced here.
fn atomic_command(p: &Prepared) -> Result<Value> {
    atomic_command_rows(graph(&p.head.cp)?, &p.edit_rows)
}
pub(super) fn atomic_command_rows(g: &Value, edit_rows: &[Value]) -> Result<Value> {
    let mut definitions = Vec::new();
    for d in rows(&g["definitions"])? {
        let id = str_key(d, "id")?;
        let mut edits = Vec::new();
        for e in edit_rows {
            if e["definition"] != id {
                continue;
            }
            let mut e = e.clone();
            e.as_object_mut()
                .ok_or_else(|| bad("proved facade edit"))?
                .remove("definition");
            edits.push(e);
        }
        if edits.is_empty() {
            continue;
        }
        let expected_instances = rows(&g["instances"])?
            .iter()
            .filter(|i| i["definition"] == id)
            .map(|i| {
                if i["owner"]["kind"] != "model" {
                    return Err(bad(
                        "facade pattern requires verified flat direct instances",
                    ));
                }
                Ok(json!(str_key(i, "id")?))
            })
            .collect::<Result<Vec<_>>>()?;
        if expected_instances.is_empty() {
            return Err(bad("facade definition has no actual instances"));
        }
        definitions.push(json!({"definition":id,"expected_members":rows(&d["members"])?,"expected_instances":expected_instances,"edits":edits}));
    }
    let count = definitions
        .iter()
        .map(|d| rows(&d["edits"]).map(Vec::len))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .sum::<usize>();
    if count != edit_rows.len() || count == 0 {
        return Err(bad("facade atomic definition inventory differs"));
    }
    Ok(
        json!({"type":"document_edit","edit":{"kind":"block","edit":{"operation":"replace_definition_members_batch","definitions":definitions}}}),
    )
}

fn verify_successor(p: &Prepared, after: &Value) -> Result<()> {
    verify_batch_successor(&p.head.cp, &p.expected, &p.all_ids, after)
}
pub(super) fn verify_batch_successor(
    old: &Value,
    expected: &Value,
    all_ids: &BTreeSet<String>,
    after: &Value,
) -> Result<()> {
    let rev = old["revision"]
        .as_u64()
        .and_then(|n| n.checked_add(1))
        .ok_or_else(|| bad("facade revision overflow"))?;
    if after["revision"] != rev || graph(after)? != expected {
        return Err(bad("atomic facade successor graph differs"));
    }
    let mut expected_history = old.clone();
    let old_allocated = rows(&old["allocated_document"])?;
    let mut allocated = old_allocated
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("allocated identity"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if allocated.len() != old_allocated.len()
        || all_ids.iter().any(|id| !allocated.insert(id.clone()))
    {
        return Err(bad("facade allocated identity differs"));
    }
    expected_history["allocated_document"] = json!(allocated);
    super::super::component_refinement::verify_atomic_transition(&expected_history, after, expected)
}
fn result_report(
    p: &Prepared,
    after: &Value,
    successor_sha: &str,
    seed_proof_sha: &str,
) -> Result<Value> {
    let rev = p.head.cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("facade revision"))?;
    Ok(
        json!({"schema":"tomoai.facade-pattern-result/1","state":"isolated_same_history_facade_pattern_verified","source_checkpoint_sha256":p.head.cp_sha,"source_receipt_sha256":p.head.receipt_sha,"source_revision":rev,"successor_revision":after["revision"],"successor_checkpoint_sha256":successor_sha,"request_sha256":p.report["request_sha256"],"seed_proof_sha256":seed_proof_sha,"target_count":p.report["target_count"],"replacement_count":p.all_ids.len(),"old_occurrences":p.head.placed,"world_occurrences_checked":p.report["nominal_result_occurrences"],"world_count_basis":"verified_flat_graph_and_exact_material_subset_of_original_definition_bounds","protected_voids_preserved_by_subset":rows(&p.head.candidate["world_protected_voids"])?.len(),"source_binding":p.head.binding,"native_undo_steps":1,"single_undo":true,"new_full_document_generated":false,"project_write_authorized":false,"visibility_verified":false,"structural_verified":false,"source_fidelity_verified":false}),
    )
}

fn finish_atomic(p: Prepared, native: &Path, pin: &str, out: &Path) -> Result<Value> {
    let dir = fs::canonicalize(out).map_err(|_| bad("facade output directory"))?;
    let command = atomic_command(&p)?;
    let rev = p.head.cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("facade revision"))?;
    verify_all_pins(&p.head.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed before facade edit"));
    }
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &p.head.cp_raw)?;
    let batch = dir.join("atomic.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[command]}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    let native_report = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 0)?;
    let raw = read_bounded(&successor, MAX_CP)?;
    let after: Value = serde_json::from_slice(&raw).map_err(|_| bad("facade successor archive"))?;
    if native_report["ok"] != true
        || native_report["base_revision"] != rev
        || native_report["command_count"] != 1
        || native_report["revision"] != after["revision"]
    {
        return Err(bad("atomic facade native receipt differs"));
    }
    verify_successor(&p, &after)?;
    verify_all_pins(&p.head.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed after facade edit"));
    }
    let result = result_report(
        &p,
        &after,
        &digest(&raw),
        &digest(&read_bounded(&dir.join("seed-proof.json"), 1024 * 1024)?),
    )?;
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}

pub(super) fn replay(mut head: Head, dir: &Path, result_raw: &[u8], prior: &Value) -> Result<Head> {
    let request_sha = str_key(prior, "request_sha256")?;
    let raw = pin_read(
        &mut head.pins,
        dir.join("request.json"),
        32768,
        Some(request_sha),
    )?;
    if prior["source_receipt_sha256"] != head.receipt_sha
        || prior["source_checkpoint_sha256"] != head.cp_sha
        || prior["source_revision"] != head.cp["revision"]
    {
        return Err(bad(
            "prior facade pattern does not name verified current head",
        ));
    }
    let frozen = pin_read(
        &mut head.pins,
        dir.join("source.checkpoint.json"),
        MAX_CP,
        Some(&head.cp_sha),
    )?;
    if frozen != head.cp_raw {
        return Err(bad("prior facade frozen source differs"));
    }
    let (nominal, targets, all_ids) = select(&head, &raw)?;
    let mut expected = graph(&head.cp)?.clone();
    let mut edit_rows = Vec::new();
    let mut receipts = Vec::new();
    for (ordinal, t) in targets.iter().enumerate() {
        let subdir = dir.join(format!("member-{ordinal:03}"));
        let seed_batch = pin_read(
            &mut head.pins,
            subdir.join("subparts.batch.json"),
            4 * 1024 * 1024,
            None,
        )?;
        if serde_json::from_slice::<Value>(&seed_batch)
            .map_err(|_| bad("prior facade seed batch"))?
            != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":t.prep.commands})
        {
            return Err(bad("prior facade seed batch differs"));
        }
        let seed_path = subdir.join("subparts.checkpoint.json");
        let seed = pin_read(&mut head.pins, seed_path.clone(), MAX_CP, None)?;
        let (single, command) = prove_split(&head, &t.prep, &t.parts, &seed_path, &seed)?;
        merge_proved(&mut expected, &single, &t.prep)?;
        let mut row = command["edit"]["edit"].clone();
        row.as_object_mut()
            .ok_or_else(|| bad("proved replay row"))?
            .remove("operation");
        edit_rows.push(row);
        receipts.push(json!({"target":t.logical,"seed_checkpoint_sha256":digest(&seed),"replacement_count":t.prep.ids.len(),"seed_command_count":t.prep.commands.len(),"source_chart_inherited":t.prep.chart.is_some()}));
    }
    let report = seed_report(
        &head,
        &raw,
        &nominal,
        targets.len(),
        all_ids.len(),
        &expected,
        &edit_rows,
        &receipts,
    )?;
    let proof = pin_read(
        &mut head.pins,
        dir.join("seed-proof.json"),
        1024 * 1024,
        Some(str_key(prior, "seed_proof_sha256")?),
    )?;
    if serde_json::from_slice::<Value>(&proof).map_err(|_| bad("prior facade seed proof"))?
        != report
    {
        return Err(bad("prior facade seed proof differs"));
    }
    let batch = pin_read(
        &mut head.pins,
        dir.join("atomic.batch.json"),
        16 * 1024 * 1024,
        None,
    )?;
    let after_raw = pin_read(
        &mut head.pins,
        dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(str_key(prior, "successor_checkpoint_sha256")?),
    )?;
    let after: Value =
        serde_json::from_slice(&after_raw).map_err(|_| bad("prior facade successor"))?;
    let mut p = Prepared {
        head,
        expected,
        edit_rows,
        all_ids,
        report,
    };
    if serde_json::from_slice::<Value>(&batch).map_err(|_| bad("prior facade edit batch"))?
        != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":p.head.cp["revision"],"commands":[atomic_command(&p)?]})
    {
        return Err(bad("prior atomic facade batch differs"));
    }
    verify_successor(&p, &after)?;
    let after_sha = digest(&after_raw);
    if result_report(&p, &after, &after_sha, &digest(&proof))? != *prior {
        return Err(bad("prior atomic facade receipt differs"));
    }
    for t in &targets {
        let index = p
            .head
            .controls
            .iter()
            .position(|c| c["object_id"] == t.prep.source)
            .ok_or_else(|| bad("prior facade control absent"))?;
        let c = p.head.controls[index].clone();
        let parent = str_key(&c, "part")?;
        let world = mm(&c["first_world_origin_mm"])?;
        let stage = mm(&c["staged_origin_mm"])?;
        let mut children = Vec::new();
        for (id, part) in t.prep.ids.iter().zip(&t.parts) {
            let key = format!("{parent}/{}", part.key);
            if p.head
                .controls
                .iter()
                .any(|o| o["prototype"] == c["prototype"] && o["part"] == key)
            {
                return Err(bad("facade logical child key collision"));
            }
            let mut v = c.clone();
            v["part"] = json!(key);
            v["object_id"] = json!(id);
            v["body_id"] = json!(format!("replace-{id}"));
            v["first_world_origin_mm"] = json!(add(world, part.origin_mm)?);
            v["staged_origin_mm"] = json!(add(stage, part.origin_mm)?);
            v["size_mm"] = json!(part.size_mm);
            children.push(v);
        }
        p.head.controls.splice(index..=index, children);
    }
    p.head.placed = nominal["nominal_result_occurrences"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| bad("facade occurrence count"))?;
    p.head.previous_split_count += 1;
    p.head.cp = after;
    p.head.cp_raw = after_raw;
    p.head.cp_sha = after_sha;
    p.head.receipt_sha = digest(result_raw);
    Ok(p.head)
}

/// Explicit local isolated operation, requiring the actual atomic native
/// carrier. No model offer is registered until the native proof is complete.
pub fn run_atomic_local(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    expected_receipt: &str,
    expected_checkpoint: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    let p = prepare_and_prove(
        raw,
        draft,
        previous,
        expected_receipt,
        expected_checkpoint,
        None,
        native,
        pin,
        out,
        allowed,
    )?;
    finish_atomic(p, native, pin, out)
}

/// Host-only scratch seed preparation. Does not emit a successor document or
/// authorize a subsequent edit. All native identifiers remain in local process
/// state; the returned proof contains only the selected logical member keys.
/// The complete atomic edit is a distinct future entry point.
pub fn prepare_seeds_local(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    expected_receipt: &str,
    expected_checkpoint: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    let p = prepare_and_prove(
        raw,
        draft,
        previous,
        expected_receipt,
        expected_checkpoint,
        None,
        native,
        pin,
        out,
        allowed,
    )?;
    // Private state is retained by the atomic path when it becomes available;
    // this review-only entry deliberately drops all geometry/authority.
    debug_assert_eq!(p.report["source_revision"], p.head.cp["revision"]);
    debug_assert_eq!(p.report["new_parts"], p.all_ids.len());
    debug_assert_eq!(p.report["target_count"], p.edit_rows.len());
    debug_assert_eq!(
        p.report["expected_graph_sha256"],
        digest(&encode(&p.expected)?)
    );
    Ok(p.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let part = |key: &str, origin: Mm, size: Mm| json!({"key":key,"role":"facade_frame","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"material":"grey","basis":"explicit_concept_assumption","photo_region_note":"concept frame"});
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"screen-pair","evidence":{"kind":"explicit_concept"},"materials":[{"key":"grey","rgb":[145,145,145]}],"prototypes":[{"key":"lower","extent_mm":[4000,500,3000],"parts":[part("east",[200,0,0],[3000,200,3000]),part("west",[200,300,0],[3000,200,3000])],"protected_voids":[{"origin_mm":[0,200,0],"size_mm":[4000,100,3000]}]},{"key":"upper","extent_mm":[4000,500,3000],"parts":[part("east",[200,0,0],[3000,200,3000])],"protected_voids":[]}],"instances":[{"key":"lower-a","prototype":"lower","group":"tier-a","origin_mm":[0,0,0]},{"key":"lower-b","prototype":"lower","group":"tier-b","origin_mm":[0,0,3500]},{"key":"upper-a","prototype":"upper","group":"tier-c","origin_mm":[0,0,7000]}]})
    }
    fn pattern() -> Value {
        json!({"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":"lower","part":"east","role":"facade_frame"},{"prototype":"lower","part":"west","role":"facade_frame"},{"prototype":"upper","part":"east","role":"facade_frame"}],"series":[{"key_prefix":"rib","origin_mm":[0,0,0],"size_mm":[1000,200,3000],"repeat":[{"axis":"x","count":2,"step_mm":2000}]}]}]})
    }
    #[test]
    #[ignore = "requires pinned native CLI and a fresh local generic output path"]
    fn actual_multi_facade_source_chart_seed_proofs() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_FACADE_PATTERN_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&fixture()).unwrap();
        let plan = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&plan).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        let r = super::super::component_refinement::run_accepted_layout(
            &raw, &plan, &binding, &native, &pin, &draft,
        )
        .unwrap();
        let cp = r["native_document"]["native_checkpoint_sha256"]
            .as_str()
            .unwrap();
        let receipt = digest(&fs::read(draft.join("agent-draft-result.json")).unwrap());
        let original = fs::read(draft.join("document/master.checkpoint.json")).unwrap();
        let request = pattern();
        let bytes = encode(&request).unwrap();
        let out = root.join("seed-proofs");
        let p = prepare_and_prove(
            &bytes,
            &draft,
            &[],
            &receipt,
            cp,
            None,
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(p.report["target_count"], 3);
        assert_eq!(p.report["new_parts"], 6);
        assert_eq!(p.report["nominal_result_occurrences"], 10);
        assert_eq!(p.report["successor_document_written"], false);
        assert_eq!(p.edit_rows.len(), 3);
        assert_eq!(p.all_ids.len(), 6);
        assert_eq!(rows(&p.expected["objects"]).unwrap().len(), 6);
        assert_eq!(
            p.expected["instances"],
            graph(&p.head.cp).unwrap()["instances"]
        );
        assert_eq!(
            p.expected["materials"],
            graph(&p.head.cp).unwrap()["materials"]
        );
        assert_eq!(p.expected["layers"], graph(&p.head.cp).unwrap()["layers"]);
        assert_eq!(p.expected["definitions"].as_array().unwrap().len(), 2);
        assert!(rows(&p.report["member_seed_proofs"])
            .unwrap()
            .iter()
            .any(|v| v["source_chart_inherited"] == true));
        assert_eq!(
            fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
            original
        );
        assert!(!out.join("successor.checkpoint.json").exists());
        let invalid = root.join("stale");
        assert!(prepare_and_prove(
            &bytes,
            &draft,
            &[],
            &"0".repeat(64),
            cp,
            None,
            &native,
            &pin,
            &invalid,
            true
        )
        .is_err());
        assert!(!invalid.exists());
    }

    #[test]
    #[ignore = "requires native atomic replacement carrier, pinned generic source and fresh output"]
    fn actual_atomic_multi_facade_history_and_cold_undo_redo() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let draft = PathBuf::from(std::env::var_os("TOMOAI_FACADE_PATTERN_SOURCE").unwrap());
        let root = PathBuf::from(std::env::var_os("TOMOAI_FACADE_PATTERN_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let original = h.cp_raw.clone();
        let raw = encode(&pattern()).unwrap();
        let mut invalid = pattern();
        invalid["patterns"][0]["targets"][2]["part"] = json!("wrong-member");
        assert!(run_atomic_local(
            &encode(&invalid).unwrap(),
            &draft,
            &[],
            &h.receipt_sha,
            &h.cp_sha,
            &native,
            &pin,
            &root.join("invalid"),
            true
        )
        .is_err());
        assert!(!root.join("invalid").exists());
        let out = root.join("edited");
        let r = run_atomic_local(
            &raw,
            &draft,
            &[],
            &h.receipt_sha,
            &h.cp_sha,
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(r["target_count"], 3);
        assert_eq!(r["replacement_count"], 6);
        assert_eq!(r["old_occurrences"], 5);
        assert_eq!(r["world_occurrences_checked"], 10);
        assert_eq!(r["native_undo_steps"], 1);
        assert_eq!(
            r["successor_revision"],
            h.cp["revision"].as_u64().unwrap() + 1
        );
        let successor = out.join("successor.checkpoint.json");
        let after: Value = serde_json::from_slice(&fs::read(&successor).unwrap()).unwrap();
        let history = root.join("history-proof");
        fs::create_dir(&history).unwrap();
        let undo = history.join("undo.batch.json");
        let undo_cp = history.join("undo.checkpoint.json");
        json_new(&undo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":after["revision"],"commands":[{"type":"undo"}]})).unwrap();
        assert_eq!(
            execute_stage(&native, &history, &undo, Some(&successor), &undo_cp, 0).unwrap()["ok"],
            true
        );
        let undone: Value = serde_json::from_slice(&fs::read(&undo_cp).unwrap()).unwrap();
        assert_eq!(graph(&undone).unwrap(), graph(&h.cp).unwrap());
        let redo = history.join("redo.batch.json");
        let redo_cp = history.join("redo.checkpoint.json");
        json_new(&redo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":undone["revision"],"commands":[{"type":"redo"}]})).unwrap();
        assert_eq!(
            execute_stage(&native, &history, &redo, Some(&undo_cp), &redo_cp, 1).unwrap()["ok"],
            true
        );
        let redone: Value = serde_json::from_slice(&fs::read(&redo_cp).unwrap()).unwrap();
        assert_eq!(graph(&redone).unwrap(), graph(&after).unwrap());
        assert_eq!(
            original,
            fs::read(draft.join("document/master.checkpoint.json")).unwrap()
        );
        // Cold continuation reconstructs the original batch and all native seed
        // proofs, then selects a new logical child of the same source definition.
        let cold = load_chain(&draft, &[out.clone()]).unwrap();
        assert_eq!(cold.cp, after);
        assert_eq!(cold.placed, 10);
        assert_eq!(cold.controls.len(), 6);
        assert!(!cold
            .controls
            .iter()
            .any(|c| c["prototype"] == "lower" && c["part"] == "east"));
        let child = cold
            .controls
            .iter()
            .find(|c| c["prototype"] == "lower" && c["part"] == "east/rib-00")
            .unwrap();
        assert_eq!(child["size_mm"], json!([1000, 200, 3000]));
        let request = json!({"schema":"tomoai.component-split/1","checkpoint_sha256":cold.cp_sha,"receipt_sha256":cold.receipt_sha,"revision":cold.cp["revision"],"prototype":"lower","part":"east/rib-00","parts":[{"key":"left","origin_mm":[0,0,0],"size_mm":[400,200,3000]},{"key":"right","origin_mm":[600,0,0],"size_mm":[400,200,3000]}]});
        let next = root.join("continued");
        let r = run_chain_local(
            &encode(&request).unwrap(),
            &draft,
            &[out.clone()],
            &native,
            &pin,
            &next,
            true,
        )
        .unwrap();
        assert_eq!(r["world_occurrences_checked"], 12);
        assert_eq!(r["native_undo_steps"], 1);
        let final_head = load_chain(&draft, &[out, next]).unwrap();
        assert_eq!(final_head.placed, 12);
        assert_eq!(
            final_head.cp["revision"],
            h.cp["revision"].as_u64().unwrap() + 2
        );
        assert!(final_head
            .controls
            .iter()
            .any(|c| c["prototype"] == "lower" && c["part"] == "east/rib-00/right"));
    }
}
