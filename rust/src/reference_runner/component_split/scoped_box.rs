//! Local host action for explicitly selected shared rectangular Block members.
//! Only material removal within the existing box is supported here, so earlier
//! protected empty space cannot be invaded. No live-project mutation or new
//! hole topology. The native graph owns the transaction and history.
use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EditScope {
    ThisInstance,
    ThisFloorInstances,
    AllSharedDefinition,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub member_index: usize,
    pub axis: usize,
    pub new_size_mm: i64,
}
struct Member {
    row: Value,
    body: Value,
    origin: Mm,
    size: Mm,
}
struct Selection {
    roots: Vec<String>,
    all_instance_count: usize,
    definition: Value,
    members: Vec<Member>,
}
fn selected(g: &Value, root: &str, group_id: Option<&str>, scope: EditScope) -> Result<Selection> {
    if g["unit_system"] != 4
        || g["metres_per_unit"].as_f64() != Some(1.)
        || g["source_omissions"] != json!([])
    {
        return Err(bad("complete metric shared Block required"));
    }
    let i = rows(&g["instances"])?;
    let chosen = i
        .iter()
        .find(|r| r["id"] == root && r["owner"]["kind"] == "model" && r["mode"] == "normal")
        .ok_or_else(|| bad("no live direct model instance selected"))?;
    let def = rows(&g["definitions"])?
        .iter()
        .find(|d| d["id"] == chosen["definition"])
        .ok_or_else(|| bad("current definition absent"))?;
    let all = i
        .iter()
        .filter(|r| r["definition"] == def["id"])
        .collect::<Vec<_>>();
    if all
        .iter()
        .any(|r| r["owner"]["kind"] != "model" || r["mode"] != "normal")
    {
        return Err(bad("nested or non-normal occurrence scope not supported"));
    }
    let groups = rows(&g["groups"])?;
    let floor = if scope == EditScope::ThisFloorInstances {
        let matches = groups
            .iter()
            .filter(|g| {
                group_id.is_some_and(|id| g["id"] == id)
                    && g["members"]
                        .as_array()
                        .is_some_and(|m| m.iter().any(|x| x == root))
            })
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(bad(
                "selected instance must belong to the host-selected registered floor Group",
            ));
        }
        Some(rows(&matches[0]["members"])?)
    } else {
        if group_id.is_some() {
            return Err(bad("floor Group is only used for floor scope"));
        }
        None
    };
    let mut roots = Vec::new();
    for r in &all {
        let id = str_key(r, "id")?;
        let take = match scope {
            EditScope::ThisInstance => id == root,
            EditScope::ThisFloorInstances => floor.unwrap().iter().any(|v| v == id),
            EditScope::AllSharedDefinition => true,
        };
        if take {
            super::super::visible_layer(g, &r["layer"])?;
            roots.push(id.to_owned());
        }
    }
    if roots.is_empty() {
        return Err(bad("no affected instance in selected scope"));
    }
    let mut members = Vec::new();
    for id in rows(&def["members"])? {
        let o = rows(&g["objects"])?
            .iter()
            .find(|o| o["id"] == *id)
            .ok_or_else(|| bad("direct definition body member required"))?;
        super::super::visible_layer(g, &o["layer"])?;
        if o["owner"]["id"] != def["id"]
            || o["geometry"]["kind"] != "definition_entity"
            || o["geometry"]["entity"]["kind"] != "body"
        {
            return Err(bad("direct native body member required"));
        }
        let b: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("native member archive"))?;
        let (lo, hi) = local_box_bounds(&b)?;
        if lo != [0., 0., 0.] {
            return Err(bad("box member local minimum must be zero"));
        }
        let map = |v: [f64; 3]| -> Result<Mm> {
            Ok([
                canonical_mm_factor(v[0])?,
                canonical_mm_factor(v[1])?,
                canonical_mm_factor(v[2])?,
            ])
        };
        let origin = map(xyz(&b["placement"]["origin"])?)?;
        let size = map(hi)?;
        if size.iter().any(|n| *n <= 0) {
            return Err(bad("nonpositive member dimension"));
        }
        members.push(Member {
            row: o.clone(),
            body: b,
            origin,
            size,
        });
    }
    Ok(Selection {
        roots,
        all_instance_count: all.len(),
        definition: def.clone(),
        members,
    })
}
fn read_head(path: &Path, pin: &str) -> Result<(Vec<u8>, Value)> {
    if !path.is_absolute() {
        return Err(bad("absolute local checkpoint required"));
    }
    let raw = read_bounded(path, MAX_CP)?;
    if digest(&raw) != pin {
        return Err(bad("current checkpoint changed"));
    }
    let cp: Value = serde_json::from_slice(&raw).map_err(|_| bad("native checkpoint JSON"))?;
    graph(&cp)?;
    if cp["cursor"].as_u64() != cp["edits"].as_array().map(|a| a.len() as u64) {
        return Err(bad("current edit head required"));
    }
    Ok((raw, cp))
}
/// Host selected actual occurrence, scope, current local checkpoint. The model
/// may choose a member ordinal and new dimension, never a native archive/ID.
pub fn inspect(
    checkpoint: &Path,
    pin: &str,
    selected_root: &str,
    selected_group: Option<&str>,
    scope: EditScope,
) -> Result<Value> {
    let (_, cp) = read_head(checkpoint, pin)?;
    let s = selected(graph(&cp)?, selected_root, selected_group, scope)?;
    let controls=s.members.iter().enumerate().map(|(n,m)|json!({"member_index":n,"name":m.row["name"],"origin_mm":m.origin,"size_mm":m.size})).collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.scoped-box-controls/1","revision":cp["revision"],"scope":scope,"definition_name":s.definition["name"],"affected_instance_count":s.roots.len(),"members":controls,"editable_quantity":"reduce_one_box_dimension_preserving_local_minimum","execution_authorized":false}),
    )
}
fn fresh(pin: &str, scope: EditScope, root: &str, label: &str, choice: &Choice) -> Result<String> {
    let h = digest(&encode(&json!([
        "tomoai.scoped-box/1",
        pin,
        scope,
        root,
        label,
        choice
    ]))?);
    Ok(format!(
        "{}-{}-8{}-a{}-{}",
        &h[..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    ))
}
/// Explicit host permission applies only to a new isolated successor directory.
/// The existing authoritative checkpoint is never overwritten.
pub fn run_local(
    checkpoint: &Path,
    pin: &str,
    selected_root: &str,
    selected_group: Option<&str>,
    scope: EditScope,
    choice: Choice,
    native: &Path,
    native_pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != native_pin
    {
        return Err(bad(
            "explicit isolated edit and pinned native carrier required",
        ));
    }
    let (raw, cp) = read_head(checkpoint, pin)?;
    let g = graph(&cp)?;
    let s = selected(g, selected_root, selected_group, scope)?;
    let chosen = s
        .members
        .get(choice.member_index)
        .ok_or_else(|| bad("choose an offered member"))?;
    if choice.axis >= 3 || choice.new_size_mm <= 0 || choice.new_size_mm >= chosen.size[choice.axis]
    {
        return Err(bad(
            "reduce one existing positive box dimension; expansion needs new material/air proof",
        ));
    }
    let rev = cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("native current revision"))?;
    let all = s.roots.len() == s.all_instance_count;
    let root_ids = if all {
        vec![selected_root.to_owned()]
    } else {
        s.roots.clone()
    };
    let mut seeds = Vec::new();
    let mut variants = Vec::new();
    for root in root_ids {
        let new_def = fresh(pin, scope, &root, "definition", &choice)?;
        let mut members = Vec::new();
        for (n, m) in s.members.iter().enumerate() {
            let object = str_key(&m.row, "id")?.to_owned();
            let old_id = str_key(&m.body, "id")?.to_owned();
            let new_object = if all {
                object.clone()
            } else {
                fresh(pin, scope, &root, &object, &choice)?
            };
            let body_id = if all {
                old_id.clone()
            } else {
                format!("fork-{new_object}")
            };
            let mut size = m.size;
            if n == choice.member_index {
                size[choice.axis] = choice.new_size_mm;
            }
            let dims = size.map(|mm| mm as f64 / 1000.);
            seeds.push(json!({"type":"box","id":body_id,"placement":m.body["placement"],"width":dims[0],"depth":dims[1],"height":dims[2]}));
            members.push((new_object, body_id));
        }
        variants.push((root, new_def, members));
    }
    fs::create_dir(out).map_err(|_| bad("fresh isolated scope directory"))?;
    // The analytic taper seed is restricted to a 125mm grid; reuse the
    // existing native rectangular carrier and its actual archive readback
    // for canonical integer-mm factors (including 100/75mm details).
    let seed = out.join("seed");
    fs::create_dir(&seed).map_err(|_| bad("fresh seed directory"))?;
    let batch = seed.join("batch.json");
    let seed_path = seed.join("master.checkpoint.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":seeds}),
    )?;
    let receipt = execute_stage(native, &seed, &batch, None, &seed_path, 0)?;
    let (seed_pin, inventory, _) = archive(&seed_path, seeds.len())?;
    let seed_bytes = read_bounded(&seed_path, MAX_CP)?;
    if receipt["ok"] != true || digest(&seed_bytes) != seed_pin || inventory.len() != seeds.len() {
        return Err(bad("native seed inventory mismatch"));
    }
    let seed_cp: Value = serde_json::from_slice(&seed_bytes).map_err(|_| bad("seed checkpoint"))?;
    let archives = raw_archives(&seed_cp)?;
    let mut expected = g.clone();
    let mut forks = Vec::new();
    let mut global_members = Vec::new();
    for (root, new_def, members) in variants {
        let mut def = s.definition.clone();
        def["id"] = json!(new_def);
        def["name"] = json!(format!(
            "{} local variant {}",
            str_key(&s.definition, "name")?,
            &new_def[..8]
        ));
        def["members"] = json!(members.iter().map(|m| &m.0).collect::<Vec<_>>());
        let mut fork_members = Vec::new();
        for (n, ((new_obj, body_id), old)) in members.iter().zip(&s.members).enumerate() {
            let archive = archives
                .get(body_id)
                .ok_or_else(|| bad("native seed member missing"))?;
            let mut body: Value =
                serde_json::from_str(archive).map_err(|_| bad("native seed archive"))?;
            let mut dims = old.size;
            if n == choice.member_index {
                dims[choice.axis] = choice.new_size_mm;
            }
            if local_box_bounds(&body)? != ([0.; 3], dims.map(|mm| mm as f64 / 1000.)) {
                return Err(bad("actual seed local endpoints differ"));
            }
            body["id"] = old.body["id"].clone();
            if incidence(&body)? != incidence(&old.body)?
                || body["placement"] != old.body["placement"]
                || (n != choice.member_index && body != old.body)
            {
                return Err(bad(
                    "member seed must preserve untouched geometry, placement and topology",
                ));
            }
            let entity = json!({"kind":"body","archive":archive});
            let mut obj = old.row.clone();
            obj["geometry"]["entity"] = entity.clone();
            if all {
                global_members.push(json!({"object":old.row["id"],"expected_entity":old.body["id"],"replacement":entity}));
                *expected["objects"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r["id"] == old.row["id"])
                    .unwrap() = obj;
            } else {
                obj["id"] = json!(new_obj);
                obj["owner"]["id"] = json!(new_def);
                expected["objects"].as_array_mut().unwrap().push(obj);
                fork_members.push(json!({"source_object":old.row["id"],"expected_entity":old.body["id"],"new_object":new_obj,"replacement":entity}));
            }
        }
        if !all {
            expected["definitions"]
                .as_array_mut()
                .unwrap()
                .push(def.clone());
            expected["instances"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["id"] == root)
                .unwrap()["definition"] = json!(new_def);
            forks.push(json!({"root":root,"expected_definition":s.definition["id"],"new_definition":new_def,"new_name":def["name"],"members":fork_members}));
        }
    }
    let edit = if all {
        json!({"operation":"edit_definition_geometries","definition":s.definition["id"],"expected_instances":s.roots,"members":global_members})
    } else {
        json!({"operation":"fork_selected_instances","forks":forks})
    };
    let batch = out.join("scope.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[{"type":"document_edit","edit":{"kind":"block","edit":edit}}]}),
    )?;
    let source = out.join("source.checkpoint.json");
    write_new(&source, &raw)?;
    let successor = out.join("successor.checkpoint.json");
    let receipt = execute_stage(native, out, &batch, Some(&source), &successor, 0)?;
    let after_raw = read_bounded(&successor, MAX_CP)?;
    let after: Value =
        serde_json::from_slice(&after_raw).map_err(|_| bad("scope successor JSON"))?;
    let prefix = rows(&cp["edits"])?;
    let edits = rows(&after["edits"])?;
    if receipt["ok"] != true
        || after["revision"] != rev + 1
        || edits.len() != prefix.len() + 1
        || &edits[..prefix.len()] != prefix.as_slice()
        || graph(&after)? != &expected
        || read_bounded(checkpoint, MAX_CP)? != raw
        || digest_file(native, 256 * 1024 * 1024)? != native_pin
    {
        return Err(bad("native scope successor or retained source differs"));
    }
    let result = json!({"schema":"tomoai.scoped-box-result/1","state":"isolated_native_scope_verified","scope":scope,"source_checkpoint_sha256":pin,"checkpoint_sha256":digest(&after_raw),"base_revision":rev,"revision":rev+1,"affected_instance_ids":s.roots,"native_definition_id":s.definition["id"],"choice":choice,"one_native_history_step":true,"native_operation":if all{"edit_definition_geometries"}else{"fork_selected_instances"},"new_shared_variant_created":false,"project_write_authorized":false,"material_subset_only":true});
    json_new(&out.join("result.json"), &result)?;
    Ok(result)
}

/// Offered only for a fresh in-process MCP session bound by its owning host.
pub(crate) const TOOL: &str = "tomoai_prepare_scoped_box_reduction";
pub(crate) fn tool(controls: &Value) -> Value {
    let ordinals = controls["members"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| m["member_index"].clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({"name":TOOL,"description":"Reduce one dimension of a current rectangular member within its original material, keeping the local minimum. Scope is fixed by the owning host; no new hole topology, additions or native write permission.","inputSchema":{"type":"object","properties":{"member_index":{"type":"integer","enum":ordinals},"axis":{"type":"integer","enum":[0,1,2]},"new_size_mm":{"type":"integer","minimum":1}},"required":["member_index","axis","new_size_mm"],"additionalProperties":false},"annotations":{"readOnlyHint":true,"openWorldHint":false}})
}
pub(crate) fn prepare_choice(controls: &Value, args: &Value) -> Result<Value> {
    let c: Choice = serde_json::from_value(args.clone())
        .map_err(|_| bad("strict member_index, axis, new_size_mm required"))?;
    let m = controls["members"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|v| v["member_index"].as_u64() == Some(c.member_index as u64))
        })
        .ok_or_else(|| bad("choose an actual offered member"))?;
    if c.axis >= 3
        || c.new_size_mm <= 0
        || m["size_mm"][c.axis]
            .as_i64()
            .is_none_or(|v| c.new_size_mm >= v)
    {
        return Err(bad(
            "only positive reduction of one selected member dimension supported",
        ));
    }
    Ok(
        json!({"schema":"tomoai.scoped-box-proposal/1","choice":c,"scope":controls["scope"],"affected_instance_count":controls["affected_instance_count"],"execution_authorized":false}),
    )
}
