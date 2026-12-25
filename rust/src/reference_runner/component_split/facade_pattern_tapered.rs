//! Native facade detail in a verified tapered parent's original nominal
//! parameter chart. Never reinterpret the current tapered shape as an AABB box.
use super::*;
use crate::raw_rect_loft::{from_native_archive, ConceptInterference, RawLoft};
use crate::tier_nominal::Sections;

struct Target {
    logical: Value,
    object: String,
    definition: String,
    body_id: String,
    parent: Value,
    parent_row: Value,
    root: [f64; 3],
    nominal_lo: Mm,
    nominal_hi: Mm,
    sections: Sections,
    parts: Vec<Part>,
    ids: Vec<String>,
}
fn size(lo: Mm, hi: Mm) -> Result<Mm> {
    let mut out = [0; 3];
    for k in 0..3 {
        out[k] = hi[k]
            .checked_sub(lo[k])
            .filter(|n| *n > 0)
            .ok_or_else(|| bad("tapered facade nominal source interval"))?;
    }
    Ok(out)
}
fn root_translation(row: &Value) -> Result<[f64; 3]> {
    let t: [f64; 3] = serde_json::from_value(row["root_translation_m"].clone())
        .map_err(|_| bad("tapered facade root factor"))?;
    if t.iter().any(|v| !v.is_finite()) {
        return Err(bad("nonfinite tapered facade root factor"));
    }
    Ok(t)
}
fn direct_translation(i: &Value) -> Result<[f64; 3]> {
    if i["owner"]["kind"] != "model"
        || i["mode"] != "normal"
        || i["native_transform"] != i["metre_transform"]
    {
        return Err(bad("tapered direct metric root required"));
    }
    let m = rows(&i["metre_transform"])?;
    if m.len() != 4
        || m.iter()
            .any(|r| !r.as_array().is_some_and(|v| v.len() == 4))
        || (0..4).any(|r| {
            (0..4).any(|c| {
                (c < 3 || r == 3) && m[r][c].as_f64() != Some(if r == c { 1. } else { 0. })
            })
        })
    {
        return Err(bad("tapered root must be translation only"));
    }
    let q: [f64; 3] = std::array::from_fn(|k| m[k][3].as_f64().unwrap_or(f64::NAN));
    if q.iter().any(|v| !v.is_finite()) {
        return Err(bad("invalid tapered root factor"));
    }
    Ok(q)
}
fn member_roles(v: &Value) -> bool {
    matches!(v["role"].as_str(), Some("facade_frame" | "glazing"))
}
fn adapted_controls(controls: &Value) -> Result<Value> {
    if controls["schema"] != "tomoai.world-profile-successor-controls/1" {
        return Err(bad("verified tapered profile controls required"));
    }
    let members = rows(&controls["members"])?;
    let mut c = Vec::new();
    for m in members.iter().filter(|v| member_roles(v)) {
        let lo = mm(&m["source_world_nominal_bounds_mm"]["min_mm"])?;
        let hi = mm(&m["source_world_nominal_bounds_mm"]["max_mm"])?;
        c.push(json!({"prototype":m["prototype"],"part":m["part"],"role":m["role"],"size_mm":size(lo,hi)?,"object_id":m["object_id"],"occurrence_count":1}));
    }
    Ok(
        json!({"controls":c,"receipt_sha256":controls["source_receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"]}),
    )
}
/// Public logical inventory derived from the actual verified tapered current
/// head; parameter sizes are explicitly NOT current physical AABB dimensions.
/// No body archives, native IDs, raw factors, paths or hashes leave the host.
pub fn model_controls(controls: &Value) -> Result<Value> {
    let _ = adapted_controls(controls)?;
    let mut result = Vec::new();
    for m in rows(&controls["members"])?
        .iter()
        .filter(|v| member_roles(v))
    {
        let lo = mm(&m["source_world_nominal_bounds_mm"]["min_mm"])?;
        let hi = mm(&m["source_world_nominal_bounds_mm"]["max_mm"])?;
        result.push(json!({"prototype":m["prototype"],"part":m["part"],"role":m["role"],"source_parameter_size_mm":size(lo,hi)?,"source_parameter_world_origin_mm":lo,"current_instance":m["instance"]}));
    }
    Ok(
        json!({"schema":"tomoai.tapered-facade-grid-controls/1","coordinate_basis":"original_member_nominal_parameter_mm_not_current_world_aabb","current_controls":result,"world_occurrences_checked":controls["world_occurrences_checked"],"scope":"Explicit listed tapered members only. Reuse integer-mm box-relative compact repeats; both caps follow existing profile, including its nonconstant XY section. Material subset or concept-only tiny numerical classification, not measurement or structural proof. Do not request a new tower profile or revert to boxes."}),
    )
}
/// Compact model packet: full logical member keys retained, common dimensions
/// grouped, no native IDs, hashes, raw coordinate factors or local paths.
pub(crate) fn model_frame(prompt: &str, controls: &Value) -> Result<Vec<u8>> {
    let _ = adapted_controls(controls)?;
    let mut profiles = BTreeMap::<(String, String), Value>::new();
    let mut groups = BTreeMap::<(String, String, String, Mm), Vec<Value>>::new();
    let mut count = 0usize;
    for m in rows(&controls["members"])?
        .iter()
        .filter(|v| member_roles(v))
    {
        let prototype = str_key(m, "prototype")?.to_owned();
        let instance = str_key(m, "instance")?.to_owned();
        let role = str_key(m, "role")?.to_owned();
        let lo = mm(&m["source_world_nominal_bounds_mm"]["min_mm"])?;
        let hi = mm(&m["source_world_nominal_bounds_mm"]["max_mm"])?;
        let sz = size(lo, hi)?;
        let p = profiles
            .entry((prototype.clone(), instance.clone()))
            .or_insert_with(|| m["profile_station_mapping"].clone());
        if *p != m["profile_station_mapping"] {
            return Err(bad(
                "tapered profile mapping differs within one actual root",
            ));
        }
        groups
            .entry((prototype, instance, role, sz))
            .or_default()
            .push(json!([m["part"], lo[0], lo[1], lo[2]]));
        count += 1;
    }
    if count == 0 {
        return Err(bad(
            "current tapered profile has no listed facade material members",
        ));
    }
    let profiles=profiles.into_iter().map(|((p,i),mapping)|json!({"prototype":p,"instance":i,"profile_station_mapping":mapping})).collect::<Vec<_>>();
    let groups=groups.into_iter().map(|((p,i,r,s),members)|json!({"prototype":p,"instance":i,"role":r,"source_parameter_size_mm":s,"members":members})).collect::<Vec<_>>();
    let n = controls["world_occurrences_checked"]
        .as_u64()
        .ok_or_else(|| bad("tapered current occurrence count"))?;
    let packet = json!({"schema":"tomoai.component-tapered-facade-turn/1","original":prompt,"offers":["refine_facade_pattern","stop"],"coordinate_basis":"original_member_nominal_parameter_mm_not_current_world_aabb","current_profiles":profiles,"current_member_groups":groups,"member_row_columns":["part","source_parameter_world_x_mm","source_parameter_world_y_mm","source_parameter_world_z_mm"],"listed_member_count":count,"current_world_occurrences":n,"remaining_world_occurrences":1024-n.min(1024),"scope":"Refine actual current tapered facade or glazing members without changing the existing continuous tier profile. Each group shares size/role and actual profile mapping; members list exact selectable part keys and original parameter world origins. Use explicit targets prototype/part/role. Prefer meaningful visible facade grid across selected surfaces over tiny invisible detail; choose actual parent strips based on size, orientation and original position. Patterns are source-box-relative integer mm, NOT current world AABB dimensions. Each child follows the same existing profile. Repeat axis x/y/z, count includes first, step positive; use empty repeat for one part. Same series can apply across explicit targets of matching orientation/dimensions. Different orientation requires separate pattern. Children must fit within each original parameter box and not positively overlap; no added exterior material or reversion to old boxes. Keep intentional gaps and respect remaining occurrence budget. Host proves actual raw material and strict existing voids. Do not claim whole-building fidelity, structural safety or a visible improvement until verified. Stop if unsupported.","reply_contract":{"exactly_one_json_object":[{"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":"listed prototype","part":"listed member key","role":"listed role"}],"series":[{"key_prefix":"short lowercase ASCII","origin_mm":[0,0,0],"size_mm":["positive X mm","positive Y mm","positive Z mm"],"repeat":[{"axis":"x|y|z","count":"integer 2..64 including first","step_mm":"positive integer mm"}]}]}]},{"type":"stop","reason":"ambiguous_or_unsupported"}]}});
    encode(&packet)
}

fn lookup<'a>(table: &'a Value, key: &str, id: &str) -> Result<&'a Value> {
    let mut v = rows(table)?.iter().filter(|x| x[key] == id);
    let first = v
        .next()
        .ok_or_else(|| bad("current tapered identity absent"))?;
    if v.next().is_some() {
        return Err(bad("current tapered identity ambiguous"));
    }
    Ok(first)
}
fn select_targets(
    raw: &[u8],
    cp: &Value,
    controls: &Value,
) -> Result<(Value, Vec<Target>, BTreeSet<String>)> {
    let adapted = adapted_controls(controls)?;
    let n = controls["world_occurrences_checked"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("current tapered occurrence inventory"))?;
    let nominal = crate::facade_pattern::prepare_facade_pattern(raw, &adapted, n)?;
    let g = graph(cp)?;
    if cp["revision"] != controls["revision"] {
        return Err(bad("current tapered revision differs"));
    }
    let cp_sha = str_key(controls, "checkpoint_sha256")?;
    let mut targets = Vec::new();
    let mut all_ids = BTreeSet::new();
    for selected in rows(&nominal["targets"])? {
        let mut found = rows(&controls["members"])?.iter().filter(|m| {
            m["prototype"] == selected["prototype"]
                && m["part"] == selected["part"]
                && m["role"] == selected["role"]
        });
        let m = found
            .next()
            .ok_or_else(|| bad("tapered selected member absent"))?;
        if found.next().is_some() {
            return Err(bad("tapered selected member ambiguous"));
        }
        let object = str_key(m, "object_id")?.to_owned();
        let definition = str_key(m, "definition_id")?.to_owned();
        let body_id = str_key(m, "body_id")?.to_owned();
        let o = lookup(&g["objects"], "id", &object)?;
        if o["owner"]["id"] != definition || o["mode"] != "definition_member" {
            return Err(bad("tapered member owner differs"));
        }
        let text = str_key(&o["geometry"]["entity"], "archive")?;
        let parent: Value =
            serde_json::from_str(text).map_err(|_| bad("tapered parent archive"))?;
        if parent["id"] != body_id || m["native_archive_sha256"] != digest(text.as_bytes()) {
            return Err(bad("actual tapered parent archive pin differs"));
        }
        let instance = lookup(&g["instances"], "name", str_key(m, "instance")?)?;
        if instance["definition"] != definition
            || instance["owner"]["kind"] != "model"
            || rows(&g["instances"])?
                .iter()
                .filter(|i| i["definition"] == definition)
                .count()
                != 1
        {
            return Err(bad("tapered member requires unique actual direct root"));
        }
        let root = root_translation(m)?;
        let actual = direct_translation(instance)?;
        if actual != root {
            return Err(bad("tapered actual root factor differs"));
        }
        from_native_archive(&parent, root)?;
        let nominal_lo = mm(&m["source_world_nominal_bounds_mm"]["min_mm"])?;
        let nominal_hi = mm(&m["source_world_nominal_bounds_mm"]["max_mm"])?;
        let sections: Sections = serde_json::from_value(m["profile_station_mapping"].clone())
            .map_err(|_| bad("tapered parent source parameter mapping"))?;
        sections.validate()?;
        let parts: Vec<Part> = serde_json::from_value(selected["parts"].clone())
            .map_err(|_| bad("tapered facade replacement parts"))?;
        boxes(&parts, size(nominal_lo, nominal_hi)?)?;
        let mut ids = Vec::new();
        for part in &parts {
            let id = fresh(cp_sha, &object, part)?;
            if rows(&cp["allocated_document"])?.iter().any(|v| v == &id)
                || !all_ids.insert(id.clone())
            {
                return Err(bad("tapered child identity collision"));
            }
            ids.push(id);
        }
        targets.push(Target{logical:json!({"prototype":m["prototype"],"part":m["part"],"role":m["role"],"instance":m["instance"]}),object,definition,body_id,parent,parent_row:o.clone(),root,nominal_lo,nominal_hi,sections,parts,ids});
    }
    Ok((nominal, targets, all_ids))
}
fn child_commands(t: &Target, id: &str, part: &Part) -> Result<Vec<Value>> {
    let lo = add(t.nominal_lo, part.origin_mm)?;
    let hi = add(lo, part.size_mm)?;
    if (0..3).any(|k| lo[k] < t.nominal_lo[k] || hi[k] > t.nominal_hi[k]) {
        return Err(bad("tapered child outside nominal parameter domain"));
    }
    let mut commands = t.sections.commands(id, lo, hi)?;
    if t.root != [0.; 3] {
        let [x, y, z] = t.root.map(|x| -x);
        commands.push(json!({"type":"move","body":id,"world_displacement":{"x":x,"y":y,"z":z}}));
    }
    Ok(commands)
}
#[cfg(test)]
fn seed_member(
    t: &Target,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<(BTreeMap<String, String>, Value)> {
    fs::create_dir(out).map_err(|_| bad("fresh tapered facade seed directory"))?;
    let mut batches = Vec::<Vec<Value>>::new();
    let mut pending = Vec::new();
    for (id, part) in t.ids.iter().zip(&t.parts) {
        let c = child_commands(t, &format!("replace-{id}"), part)?;
        if pending.len() + c.len() > 256 {
            batches.push(std::mem::take(&mut pending));
        }
        pending.extend(c);
    }
    if !pending.is_empty() {
        batches.push(pending);
    }
    let mut prev = None::<PathBuf>;
    let mut rev = 0usize;
    for (i, c) in batches.iter().enumerate() {
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("tapered native carrier changed"));
        }
        let batch = out.join(format!("stage-{i:03}.batch.json"));
        json_new(
            &batch,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":c}),
        )?;
        let next = out.join(format!("stage-{i:03}.checkpoint.json"));
        let report = execute_stage(native, out, &batch, prev.as_deref(), &next, i)?;
        rev += c.len();
        if report["ok"] != true || report["revision"] != rev {
            return Err(bad("tapered native seed stage incomplete"));
        }
        prev = Some(next);
    }
    let path = prev.ok_or_else(|| bad("empty tapered seed plan"))?;
    let raw = read_bounded(&path, MAX_CP)?;
    let cp: Value = serde_json::from_slice(&raw).map_err(|_| bad("tapered seed checkpoint"))?;
    let archives = raw_archives(&cp)?;
    if cp["revision"] != rev
        || archives.keys().cloned().collect::<BTreeSet<_>>()
            != t.ids
                .iter()
                .map(|id| format!("replace-{id}"))
                .collect::<BTreeSet<_>>()
    {
        return Err(bad("tapered native seed inventory differs"));
    }
    Ok((
        archives,
        json!({"checkpoint_sha256":digest(&raw),"native_revision":rev,"native_invocations":batches.len(),"replacement_count":t.ids.len()}),
    ))
}
const NATIVE_SEED_COMMAND_CAP: usize = 256;
const NATIVE_SEED_BATCH_BYTES: usize = 16 * 1024 * 1024;
struct SeedGroup {
    commands: Vec<Value>,
    children: Vec<(usize, String)>,
}
// Group whole child authoring sequences, never a half-built body. Start each
// group at revision zero to bound native scratch history, regardless of the
// total number of selected original members. IDs keep their original source
// binding; batching changes neither the commands nor the authored geometry.
fn grouped_seed_plan(targets: &[Target]) -> Result<Vec<SeedGroup>> {
    let mut groups = Vec::new();
    let mut pending = SeedGroup {
        commands: Vec::new(),
        children: Vec::new(),
    };
    let mut bytes = 128usize;
    let mut global = BTreeSet::new();
    for (i, t) in targets.iter().enumerate() {
        if t.ids.len() != t.parts.len() || t.ids.is_empty() {
            return Err(bad("tapered seed target identity inventory"));
        }
        for (id, part) in t.ids.iter().zip(&t.parts) {
            let bid = format!("replace-{id}");
            if !global.insert(bid.clone()) {
                return Err(bad("duplicate grouped tapered seed identity"));
            }
            let cs = child_commands(t, &bid, part)?;
            let cost = cs.iter().try_fold(0usize, |n, c| {
                n.checked_add(encode(c)?.len() + 1)
                    .ok_or_else(|| bad("tapered seed batch byte overflow"))
            })?;
            if cs.len() > NATIVE_SEED_COMMAND_CAP || cost + 128 > NATIVE_SEED_BATCH_BYTES {
                return Err(bad("one tapered child exceeds native seed carrier"));
            }
            if pending.commands.len() + cs.len() > NATIVE_SEED_COMMAND_CAP
                || bytes + cost > NATIVE_SEED_BATCH_BYTES
            {
                groups.push(pending);
                pending = SeedGroup {
                    commands: Vec::new(),
                    children: Vec::new(),
                };
                bytes = 128;
            }
            pending.commands.extend(cs);
            pending.children.push((i, bid));
            bytes += cost;
        }
    }
    if !pending.commands.is_empty() {
        groups.push(pending);
    }
    if groups.is_empty() {
        return Err(bad("empty grouped tapered seed plan"));
    }
    Ok(groups)
}
fn seed_grouped(
    targets: &[Target],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<(Vec<(BTreeMap<String, String>, Value)>, Value)> {
    let groups = grouped_seed_plan(targets)?;
    fs::create_dir(out).map_err(|_| bad("fresh grouped tapered seed directory"))?;
    let mut archives = (0..targets.len())
        .map(|_| BTreeMap::<String, String>::new())
        .collect::<Vec<_>>();
    let mut group_for_target = (0..targets.len())
        .map(|_| BTreeSet::<usize>::new())
        .collect::<Vec<_>>();
    let mut receipts = Vec::new();
    let mut commands = 0usize;
    for (i, g) in groups.iter().enumerate() {
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("tapered grouped native carrier changed"));
        }
        let batch = out.join(format!("group-{i:03}.batch.json"));
        let bytes = encode(
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":g.commands}),
        )?;
        if bytes.len() > NATIVE_SEED_BATCH_BYTES || g.commands.len() > NATIVE_SEED_COMMAND_CAP {
            return Err(bad("tapered grouped seed exceeds actual native limits"));
        }
        write_new(&batch, &bytes)?;
        let next = out.join(format!("group-{i:03}.checkpoint.json"));
        let report = execute_stage(native, out, &batch, None, &next, i)?;
        if report["ok"] != true
            || report["base_revision"] != 0
            || report["revision"] != g.commands.len()
            || report["command_count"] != g.commands.len()
        {
            return Err(bad("grouped tapered native seed incomplete"));
        }
        let raw = read_bounded(&next, MAX_CP)?;
        let cp: Value =
            serde_json::from_slice(&raw).map_err(|_| bad("grouped tapered seed checkpoint"))?;
        let mut a = raw_archives(&cp)?;
        if cp["schema"] != "tomo.session-history/1"
            || cp["revision"] != g.commands.len()
            || a.keys().cloned().collect::<BTreeSet<_>>()
                != g.children
                    .iter()
                    .map(|(_, id)| id.clone())
                    .collect::<BTreeSet<_>>()
        {
            return Err(bad("grouped tapered native seed inventory differs"));
        }
        for (target, id) in &g.children {
            let text = a
                .remove(id)
                .ok_or_else(|| bad("grouped tapered child missing"))?;
            if archives[*target].insert(id.clone(), text).is_some() {
                return Err(bad("grouped tapered child assigned twice"));
            }
            group_for_target[*target].insert(i);
        }
        if !a.is_empty() {
            return Err(bad("grouped tapered seed contains unassigned body"));
        }
        commands += g.commands.len();
        receipts.push(json!({"group":i,"batch_sha256":digest(&bytes),"checkpoint_sha256":digest(&raw),"native_revision":g.commands.len(),"actual_body_count":g.children.len()}));
    }
    let mut result = Vec::new();
    for (i, a) in archives.into_iter().enumerate() {
        if a.keys().cloned().collect::<BTreeSet<_>>()
            != targets[i]
                .ids
                .iter()
                .map(|id| format!("replace-{id}"))
                .collect::<BTreeSet<_>>()
        {
            return Err(bad("grouped tapered per-target seed inventory differs"));
        }
        result.push((
            a,
            json!({"group_indices":group_for_target[i],"replacement_count":targets[i].ids.len()}),
        ));
    }
    Ok((
        result,
        json!({"strategy":"fresh_bounded_multi_target_seed_groups","native_invocations":groups.len(),"native_command_count":commands,"groups":receipts}),
    ))
}
fn verify_child_parameter_mapping(t: &Target, part: &Part, child: &Value) -> Result<f64> {
    let lo = add(t.nominal_lo, part.origin_mm)?;
    let hi = add(lo, part.size_mm)?;
    let mut max = 0f64;
    for z in [lo[2], hi[2]] {
        let ring = rows(&child["vertices"])?
            .iter()
            .filter(|p| p["position"]["z"].as_f64() == Some(z as f64 / 1000.))
            .collect::<Vec<_>>();
        if ring.len() != 4 {
            return Err(bad(
                "tapered child Z station differs from nominal parameter",
            ));
        }
        for axis in 0..2 {
            let nums = ring
                .iter()
                .map(|p| {
                    p["position"][if axis == 0 { "x" } else { "y" }]
                        .as_f64()
                        .ok_or_else(|| bad("tapered child endpoint"))
                })
                .collect::<Result<Vec<_>>>()?;
            let low = nums.iter().copied().fold(f64::INFINITY, f64::min);
            let high = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let a = &t.sections;
            for (x, raw) in [(lo[axis], low), (hi[axis], high)] {
                max = max.max(crate::raw_rect_loft::mapped_mm_error_upper(
                    [raw, 0., 0.],
                    a.datum_mm[axis],
                    x,
                    a.source_extent_mm[axis],
                    a.source_extent_mm[2],
                    z - a.datum_mm[2],
                    [a.bottom_offset_mm[axis], a.top_offset_mm[axis]],
                    [a.bottom_size_mm[axis], a.top_size_mm[axis]],
                )?);
            }
        }
    }
    if max > 0.000001 {
        return Err(bad(
            "tapered child nominal endpoint deviation above concept threshold",
        ));
    }
    Ok(max)
}

// This verifies actual native child containment and sibling raw contact using
// the A2 shared exact expansion kernel. Any tolerated raw material protrusion
// stays explicitly classified; protected voids are never relaxed here.
fn prove_member(
    t: &Target,
    archives: &BTreeMap<String, String>,
) -> Result<(Vec<Value>, Value, Vec<RawLoft>, Value)> {
    let mut objects = Vec::new();
    let mut replacements = Vec::new();
    let mut shapes = Vec::<RawLoft>::new();
    let mut subset = Vec::new();
    let mut mapping_error = 0f64;
    let mut numerical_contacts = 0usize;
    let mut contact_upper = 0f64;
    for (id, part) in t.ids.iter().zip(&t.parts) {
        let bid = format!("replace-{id}");
        let text = archives
            .get(&bid)
            .ok_or_else(|| bad("tapered child native archive missing"))?;
        let child: Value = serde_json::from_str(text).map_err(|_| bad("tapered child archive"))?;
        if child["id"] != bid {
            return Err(bad("tapered child identity differs"));
        }
        let placement = xyz(&child["placement"]["origin"])?;
        if placement != t.root.map(|v| -v) {
            return Err(bad("tapered child did not preserve cancelling root chart"));
        }
        mapping_error = mapping_error.max(verify_child_parameter_mapping(t, part, &child)?);
        let proof = crate::raw_rect_loft::verify_raw_profile_child(&t.parent, &child, t.root)?;
        subset.push(proof);
        let shape = from_native_archive(&child, t.root)?;
        for other in &shapes {
            match shape.concept_interference(other) {
                ConceptInterference::Disjoint => {}
                ConceptInterference::NumericalContact { thickness_upper_mm } => {
                    numerical_contacts += 1;
                    contact_upper = contact_upper.max(thickness_upper_mm);
                }
                ConceptInterference::Penetration => {
                    return Err(bad("tapered facade sibling positive material penetration"))
                }
            }
        }
        shapes.push(shape);
        let entity = json!({"kind":"body","archive":text});
        let mut row = t.parent_row.clone();
        row["id"] = json!(id);
        row["name"] = json!(part.key);
        row["geometry"]["entity"] = entity.clone();
        objects.push(row);
        replacements.push(json!({"new_object":id,"name":part.key,"replacement":entity}));
    }
    let edit = json!({"definition":t.definition,"source_object":t.object,"expected_entity":t.body_id,"replacements":replacements});
    let proof = json!({"target":t.logical,"actual_child_containment":subset,"sibling_numerical_contact_pairs":numerical_contacts,"sibling_contact_thickness_upper_mm":contact_upper,"child_shape_count":shapes.len(),"maximum_parameter_endpoint_deviation_mm_upper_bound":mapping_error,"nominal_reencoding_exact_claimed":false});
    Ok((objects, edit, shapes, proof))
}
fn current_other_shapes(
    cp: &Value,
    selected: &BTreeSet<String>,
    expected_count: usize,
) -> Result<Vec<RawLoft>> {
    let g = graph(cp)?;
    let mut objects = BTreeMap::new();
    for o in rows(&g["objects"])? {
        if objects.insert(str_key(o, "id")?, o).is_some() {
            return Err(bad("duplicate current tapered object"));
        }
    }
    let mut defs = BTreeMap::new();
    for d in rows(&g["definitions"])? {
        if defs.insert(str_key(d, "id")?, d).is_some() {
            return Err(bad("duplicate current tapered definition"));
        }
    }
    let mut others = Vec::new();
    let mut total = 0usize;
    let mut selected_count = 0usize;
    for i in rows(&g["instances"])? {
        let root = direct_translation(i)?;
        let def = str_key(i, "definition")?;
        let d = defs
            .get(def)
            .ok_or_else(|| bad("current tapered definition absent"))?;
        for m in rows(&d["members"])? {
            let id = m.as_str().ok_or_else(|| bad("current tapered member ID"))?;
            let o = objects
                .get(id)
                .ok_or_else(|| bad("current tapered member absent"))?;
            if o["owner"]["id"] != def || o["mode"] != "definition_member" {
                return Err(bad("current tapered membership differs"));
            }
            total += 1;
            if selected.contains(id) {
                selected_count += 1;
                continue;
            }
            let b: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
                .map_err(|_| bad("current tapered native body"))?;
            others.push(from_native_archive(&b, root)?);
        }
    }
    if total != expected_count || selected_count != selected.len() {
        return Err(bad(
            "current tapered actual world occurrence inventory differs",
        ));
    }
    Ok(others)
}
fn prove_changed_material(new: &[RawLoft], others: &[RawLoft], voids: &[RawLoft]) -> Result<Value> {
    let mut contacts = 0usize;
    let mut max = 0f64;
    let mut compared = 0usize;
    for (i, s) in new.iter().enumerate() {
        for b in new[..i].iter().chain(others) {
            compared += 1;
            match s.concept_interference(b) {
                ConceptInterference::Disjoint => {}
                ConceptInterference::NumericalContact { thickness_upper_mm } => {
                    contacts += 1;
                    max = max.max(thickness_upper_mm);
                }
                ConceptInterference::Penetration => {
                    return Err(bad(
                        "tapered facade material penetration above concept threshold",
                    ))
                }
            }
        }
        for v in voids {
            if s.overlaps(v) {
                return Err(bad("tapered facade child intrudes strict protected void"));
            }
        }
    }
    Ok(
        json!({"actual_changed_material_pair_checks":compared,"raw_positive_overlap_pair_count_involving_new":contacts,"strict_exact_zero_raw_overlap_involving_new":contacts==0,"material_overlap_above_concept_threshold_count":0,"max_proven_interference_thickness_mm_upper_bound":max,"concept_contact_threshold_mm":0.000001,"protected_void_count":voids.len(),"strict_protected_void_checks":new.len()*voids.len(),"protected_void_raw_overlap_strict":true,"unchanged_unselected_pairs_not_recertified":true}),
    )
}

// Only the private A2 verifier can construct the current profile holder; the
// caller cannot provide a nominal JSON inventory and thereby authorize edits.
pub(crate) fn run_verified(
    raw: &[u8],
    head: crate::reference_runner::component_split::VerifiedWorldProfile,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "explicit fresh tapered facade output and compatible pinned native carrier required",
        ));
    }
    head.verify_pins()?;
    if digest(&head.current_cp_raw) != head.checkpoint_sha256
        || head.controls["checkpoint_sha256"] != head.checkpoint_sha256
        || head.controls["source_receipt_sha256"] != head.receipt_sha256
    {
        return Err(bad("verified profile current pin differs"));
    }
    let (nominal, targets, all_ids) = select_targets(raw, &head.current_cp, &head.controls)?;
    let mut expected = graph(&head.current_cp)?.clone();
    let selected = targets
        .iter()
        .map(|t| t.object.clone())
        .collect::<BTreeSet<_>>();
    let expected_count = head.controls["world_occurrences_checked"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| bad("current tapered occurrence count"))?;
    let others = current_other_shapes(&head.current_cp, &selected, expected_count)?;
    fs::create_dir(out).map_err(|_| bad("fresh tapered facade output"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("tapered facade canonical output"))?;
    write_new(&dir.join("request.json"), raw)?;
    let mut edits = Vec::new();
    let mut all_shapes = Vec::new();
    let mut member_proofs = Vec::new();
    let (grouped, group_receipt) = seed_grouped(&targets, native, pin, &dir.join("seed-groups"))?;
    for (t, (archives, seed)) in targets.iter().zip(grouped) {
        let (objects, edit, shapes, proof) = prove_member(t, &archives)?;
        merge_replacement_rows(&mut expected, &t.object, &t.definition, &t.ids, objects)?;
        edits.push(edit);
        all_shapes.extend(shapes);
        member_proofs.push(json!({"seed":seed,"proof":proof}));
    }
    let material = prove_changed_material(&all_shapes, &others, &head.protected_voids)?;
    if others.len() + all_shapes.len()
        != nominal["nominal_result_occurrences"].as_u64().unwrap_or(0) as usize
    {
        return Err(bad(
            "tapered facade expected world occurrence total differs",
        ));
    }
    let strict_all = member_proofs.iter().all(|p| {
        p["proof"]["actual_child_containment"]
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v["strict_raw_containment"] == true))
    });
    let proof = json!({"schema":"tomoai.tapered-facade-grid-seed-proof/1","source_checkpoint_sha256":head.checkpoint_sha256,"source_receipt_sha256":head.receipt_sha256,"request_sha256":digest(raw),"coordinate_basis":"original_nominal_member_parameter_mm_with_verified_existing_profile","member_proofs":member_proofs,"grouped_seed_receipt":group_receipt,"strict_material_subset":strict_all,"concept_only_containment_classification":!strict_all,"raw_material_proof":material,"expected_graph_sha256":digest(&encode(&expected)?),"native_successor_written":false});
    json_new(&dir.join("seed-proof.json"), &proof)?;
    head.verify_pins()?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed before tapered facade commit"));
    }
    let command = atomic_command_rows(graph(&head.current_cp)?, &edits)?;
    let rev = head.current_cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("tapered facade revision"))?;
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &head.current_cp_raw)?;
    let batch = dir.join("atomic.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[command]}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    let receipt = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 0)?;
    let raw_after = read_bounded(&successor, MAX_CP)?;
    let after: Value =
        serde_json::from_slice(&raw_after).map_err(|_| bad("tapered facade native successor"))?;
    if receipt["ok"] != true
        || receipt["base_revision"] != rev
        || receipt["command_count"] != 1
        || receipt["revision"] != after["revision"]
    {
        return Err(bad("tapered facade native receipt differs"));
    }
    verify_batch_successor(&head.current_cp, &expected, &all_ids, &after)?;
    head.verify_pins()?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed after tapered facade commit"));
    }
    let report = json!({"schema":"tomoai.tapered-facade-grid-result/1","state":"isolated_same_history_tapered_facade_verified","source_receipt_sha256":head.receipt_sha256,"source_checkpoint_sha256":head.checkpoint_sha256,"source_revision":rev,"successor_revision":after["revision"],"successor_checkpoint_sha256":digest(&raw_after),"request_sha256":digest(raw),"seed_proof_sha256":digest(&encode(&proof)?),"target_count":targets.len(),"replacement_count":all_ids.len(),"seed_native_invocations":group_receipt["native_invocations"],"old_occurrences":expected_count,"world_occurrences_checked":others.len()+all_shapes.len(),"strict_material_subset":strict_all,"concept_only_containment_classification":!strict_all,"raw_material_proof":material,"original_profile_mapping_retained":true,"native_undo_steps":1,"single_undo":true,"new_full_document_generated":false,"project_write_authorized":false,"visibility_verified":false,"structural_verified":false,"source_fidelity_verified":false});
    json_new(&dir.join("result.json"), &report)?;
    Ok(report)
}
type VerifiedProfile = crate::reference_runner::component_split::VerifiedWorldProfile;
fn read_json_pin(
    head: &mut VerifiedProfile,
    path: &Path,
    cap: usize,
    sha: Option<&str>,
) -> Result<(Vec<u8>, Value)> {
    let raw = head.pin_local(path, cap, sha)?;
    let value = serde_json::from_slice(&raw).map_err(|_| bad("tapered prior artifact JSON"))?;
    Ok((raw, value))
}
fn prior_stage(
    head: &mut VerifiedProfile,
    dir: &Path,
    batch: &Path,
    cp: &Path,
    stdout: &Path,
    rev: usize,
    commands: &[Value],
    final_sha: Option<&str>,
) -> Result<(BTreeMap<String, String>, String, String)> {
    let (b, actual) = read_json_pin(head, batch, NATIVE_SEED_BATCH_BYTES, None)?;
    if actual
        != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":commands})
    {
        return Err(bad("prior tapered seed batch differs"));
    }
    let (_, report) = read_json_pin(head, stdout, 65536, None)?;
    let next_rev = rev
        .checked_add(commands.len())
        .ok_or_else(|| bad("prior native seed revision"))?;
    if report["ok"] != true
        || report["base_revision"] != rev
        || report["revision"] != next_rev
        || report["command_count"] != commands.len()
    {
        return Err(bad("prior tapered native seed receipt differs"));
    }
    // Both source artifacts come from the exact caller-selected prior output.
    if !batch.starts_with(dir) || !cp.starts_with(dir) || !stdout.starts_with(dir) {
        return Err(bad("prior tapered seed outside selected output"));
    }
    let (raw, v) = read_json_pin(head, cp, MAX_CP, final_sha)?;
    if v["schema"] != "tomo.session-history/1" || v["revision"] != next_rev {
        return Err(bad("prior tapered seed archive revision differs"));
    }
    Ok((raw_archives(&v)?, digest(&raw), digest(&b)))
}
fn replay_legacy_seeds(
    head: &mut VerifiedProfile,
    dir: &Path,
    targets: &[Target],
    stored: &Value,
) -> Result<Vec<(BTreeMap<String, String>, Value)>> {
    let entries = rows(&stored["member_proofs"])?;
    if entries.len() != targets.len() {
        return Err(bad("prior legacy tapered seed count differs"));
    }
    let mut result = Vec::new();
    for (i, t) in targets.iter().enumerate() {
        let sub = dir.join(format!("member-{i:03}"));
        let mut batches = Vec::<Vec<Value>>::new();
        let mut pending = Vec::new();
        for (id, part) in t.ids.iter().zip(&t.parts) {
            let c = child_commands(t, &format!("replace-{id}"), part)?;
            if pending.len() + c.len() > 256 {
                batches.push(std::mem::take(&mut pending));
            }
            pending.extend(c);
        }
        if !pending.is_empty() {
            batches.push(pending);
        }
        if batches.is_empty() {
            return Err(bad("empty prior tapered seed plan"));
        }
        let mut rev = 0usize;
        let mut archives = BTreeMap::new();
        let mut sha = String::new();
        for (j, c) in batches.iter().enumerate() {
            let final_sha = if j + 1 == batches.len() {
                Some(str_key(&entries[i]["seed"], "checkpoint_sha256")?)
            } else {
                None
            };
            let (a, s, _) = prior_stage(
                head,
                &sub,
                &sub.join(format!("stage-{j:03}.batch.json")),
                &sub.join(format!("stage-{j:03}.checkpoint.json")),
                &sub.join(format!("stage-{j:03}.stdout.json")),
                rev,
                c,
                final_sha,
            )?;
            rev += c.len();
            archives = a;
            sha = s;
        }
        if archives.keys().cloned().collect::<BTreeSet<_>>()
            != t.ids
                .iter()
                .map(|id| format!("replace-{id}"))
                .collect::<BTreeSet<_>>()
        {
            return Err(bad("prior tapered legacy seed inventory differs"));
        }
        result.push((archives,json!({"checkpoint_sha256":sha,"native_revision":rev,"native_invocations":batches.len(),"replacement_count":t.ids.len()})));
    }
    Ok(result)
}
fn replay_grouped_seeds(
    head: &mut VerifiedProfile,
    dir: &Path,
    targets: &[Target],
    stored: &Value,
) -> Result<(Vec<(BTreeMap<String, String>, Value)>, Value)> {
    let groups = grouped_seed_plan(targets)?;
    let stored_groups = rows(&stored["groups"])?;
    if groups.len() != stored_groups.len() {
        return Err(bad("prior grouped seed count differs"));
    }
    let root = dir.join("seed-groups");
    let mut archives = (0..targets.len())
        .map(|_| BTreeMap::<String, String>::new())
        .collect::<Vec<_>>();
    let mut group_for_target = (0..targets.len())
        .map(|_| BTreeSet::<usize>::new())
        .collect::<Vec<_>>();
    let mut receipts = Vec::new();
    let mut commands = 0usize;
    for (i, g) in groups.iter().enumerate() {
        let (mut a, sha, bsha) = prior_stage(
            head,
            &root,
            &root.join(format!("group-{i:03}.batch.json")),
            &root.join(format!("group-{i:03}.checkpoint.json")),
            &root.join(format!("stage-{i:03}.stdout.json")),
            0,
            &g.commands,
            Some(str_key(&stored_groups[i], "checkpoint_sha256")?),
        )?;
        if a.keys().cloned().collect::<BTreeSet<_>>()
            != g.children
                .iter()
                .map(|(_, id)| id.clone())
                .collect::<BTreeSet<_>>()
        {
            return Err(bad("prior grouped tapered seed inventory differs"));
        }
        for (target, id) in &g.children {
            let text = a
                .remove(id)
                .ok_or_else(|| bad("prior grouped child missing"))?;
            if archives[*target].insert(id.clone(), text).is_some() {
                return Err(bad("prior grouped child assigned twice"));
            }
            group_for_target[*target].insert(i);
        }
        if !a.is_empty() {
            return Err(bad("prior grouped unassigned geometry"));
        }
        commands += g.commands.len();
        receipts.push(json!({"group":i,"batch_sha256":bsha,"checkpoint_sha256":sha,"native_revision":g.commands.len(),"actual_body_count":g.children.len()}));
    }
    let mut result = Vec::new();
    for (i, a) in archives.into_iter().enumerate() {
        if a.keys().cloned().collect::<BTreeSet<_>>()
            != targets[i]
                .ids
                .iter()
                .map(|id| format!("replace-{id}"))
                .collect::<BTreeSet<_>>()
        {
            return Err(bad("prior grouped per-target seed inventory differs"));
        }
        result.push((
            a,
            json!({"group_indices":group_for_target[i],"replacement_count":targets[i].ids.len()}),
        ));
    }
    Ok((
        result,
        json!({"strategy":"fresh_bounded_multi_target_seed_groups","native_invocations":groups.len(),"native_command_count":commands,"groups":receipts}),
    ))
}
/// Cold-bind an actual isolated tapered facade successor to the verified
/// recovered profile. No native process is launched; both the original
/// per-target and later grouped seed formats are reconstructed independently.
pub(crate) fn replay_verified_successor(
    mut head: VerifiedProfile,
    prior: &Path,
) -> Result<VerifiedProfile> {
    if !prior.is_absolute() {
        return Err(bad("explicit prior tapered successor directory required"));
    }
    let dir = fs::canonicalize(prior).map_err(|_| bad("prior tapered facade directory"))?;
    let (result_raw, stored_result) =
        read_json_pin(&mut head, &dir.join("result.json"), 4 * 1024 * 1024, None)?;
    if stored_result["schema"] != "tomoai.tapered-facade-grid-result/1"
        || stored_result["state"] != "isolated_same_history_tapered_facade_verified"
        || stored_result["source_receipt_sha256"] != head.receipt_sha256
        || stored_result["source_checkpoint_sha256"] != head.checkpoint_sha256
        || stored_result["source_revision"] != head.current_cp["revision"]
    {
        return Err(bad(
            "prior tapered facade does not name current profile head",
        ));
    }
    let request = head.pin_local(
        &dir.join("request.json"),
        32768,
        Some(str_key(&stored_result, "request_sha256")?),
    )?;
    let source_pin = head.checkpoint_sha256.clone();
    let frozen = head.pin_local(
        &dir.join("source.checkpoint.json"),
        MAX_CP,
        Some(&source_pin),
    )?;
    if frozen != head.current_cp_raw {
        return Err(bad("prior tapered facade frozen source differs"));
    }
    let (proof_raw, stored_proof) = read_json_pin(
        &mut head,
        &dir.join("seed-proof.json"),
        4 * 1024 * 1024,
        Some(str_key(&stored_result, "seed_proof_sha256")?),
    )?;
    let (nominal, targets, all_ids) = select_targets(&request, &head.current_cp, &head.controls)?;
    let mut expected = graph(&head.current_cp)?.clone();
    let selected = targets
        .iter()
        .map(|t| t.object.clone())
        .collect::<BTreeSet<_>>();
    let n = head.controls["world_occurrences_checked"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("prior current occurrence count"))?;
    let others = current_other_shapes(&head.current_cp, &selected, n)?;
    let (seeds, grouped) = if let Some(g) = stored_proof.get("grouped_seed_receipt") {
        let (a, r) = replay_grouped_seeds(&mut head, &dir, &targets, g)?;
        (a, Some(r))
    } else {
        (
            replay_legacy_seeds(&mut head, &dir, &targets, &stored_proof)?,
            None,
        )
    };
    let mut edits = Vec::new();
    let mut shapes = Vec::new();
    let mut member_proofs = Vec::new();
    let mut replacements = BTreeMap::<String, Vec<Value>>::new();
    for (t, (archives, seed)) in targets.iter().zip(seeds) {
        let (objects, edit, ss, proof) = prove_member(t, &archives)?;
        merge_replacement_rows(&mut expected, &t.object, &t.definition, &t.ids, objects)?;
        edits.push(edit);
        shapes.extend(ss);
        member_proofs.push(json!({"seed":seed,"proof":proof}));
        let parent = rows(&head.controls["members"])?
            .iter()
            .find(|m| m["object_id"] == t.object)
            .ok_or_else(|| bad("prior tapered parent control absent"))?;
        let mut children = Vec::new();
        for (id, part) in t.ids.iter().zip(&t.parts) {
            let bid = format!("replace-{id}");
            let text = archives
                .get(&bid)
                .ok_or_else(|| bad("prior tapered child archive absent"))?;
            let body: Value =
                serde_json::from_str(text).map_err(|_| bad("prior tapered child body"))?;
            let lo = add(t.nominal_lo, part.origin_mm)?;
            let hi = add(lo, part.size_mm)?;
            let mut child = parent.clone();
            child["part"] = json!(format!("{}/{}", str_key(parent, "part")?, part.key));
            child["body_id"] = json!(bid);
            child["object_id"] = json!(id);
            child["source_world_nominal_bounds_mm"] = json!({"min_mm":lo,"max_mm":hi});
            child["native_archive_sha256"] = json!(digest(text.as_bytes()));
            child["raw_world_stations"] = VerifiedProfile::profile_raw_stations(&body, t.root)?;
            children.push(child);
        }
        if replacements.insert(t.object.clone(), children).is_some() {
            return Err(bad("prior tapered parent selected twice"));
        }
    }
    let material = prove_changed_material(&shapes, &others, &head.protected_voids)?;
    let placed = others.len() + shapes.len();
    if nominal["nominal_result_occurrences"] != placed {
        return Err(bad("prior tapered occurrence total differs"));
    }
    let strict = member_proofs.iter().all(|p| {
        p["proof"]["actual_child_containment"]
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v["strict_raw_containment"] == true))
    });
    let mut proof = json!({"schema":"tomoai.tapered-facade-grid-seed-proof/1","source_checkpoint_sha256":head.checkpoint_sha256,"source_receipt_sha256":head.receipt_sha256,"request_sha256":digest(&request),"coordinate_basis":"original_nominal_member_parameter_mm_with_verified_existing_profile","member_proofs":member_proofs,"strict_material_subset":strict,"concept_only_containment_classification":!strict,"raw_material_proof":material,"expected_graph_sha256":digest(&encode(&expected)?),"native_successor_written":false});
    if let Some(g) = &grouped {
        proof["grouped_seed_receipt"] = g.clone();
    }
    if proof != stored_proof {
        return Err(bad("prior tapered seed proof differs"));
    }
    let rev = head.current_cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("prior tapered revision"))?;
    let command = atomic_command_rows(graph(&head.current_cp)?, &edits)?;
    let (_, batch) = read_json_pin(
        &mut head,
        &dir.join("atomic.batch.json"),
        16 * 1024 * 1024,
        None,
    )?;
    if batch
        != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[command]})
    {
        return Err(bad("prior tapered atomic batch differs"));
    }
    let (_, carrier) = read_json_pin(&mut head, &dir.join("stage-000.stdout.json"), 65536, None)?;
    let (after_raw, after) = read_json_pin(
        &mut head,
        &dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(str_key(&stored_result, "successor_checkpoint_sha256")?),
    )?;
    if carrier["ok"] != true
        || carrier["base_revision"] != rev
        || carrier["command_count"] != 1
        || carrier["revision"] != after["revision"]
    {
        return Err(bad("prior tapered atomic native receipt differs"));
    }
    verify_batch_successor(&head.current_cp, &expected, &all_ids, &after)?;
    let after_sha = digest(&after_raw);
    let mut result = json!({"schema":"tomoai.tapered-facade-grid-result/1","state":"isolated_same_history_tapered_facade_verified","source_receipt_sha256":head.receipt_sha256,"source_checkpoint_sha256":head.checkpoint_sha256,"source_revision":rev,"successor_revision":after["revision"],"successor_checkpoint_sha256":after_sha,"request_sha256":digest(&request),"seed_proof_sha256":digest(&proof_raw),"target_count":targets.len(),"replacement_count":all_ids.len(),"old_occurrences":n,"world_occurrences_checked":placed,"strict_material_subset":strict,"concept_only_containment_classification":!strict,"raw_material_proof":material,"original_profile_mapping_retained":true,"native_undo_steps":1,"single_undo":true,"new_full_document_generated":false,"project_write_authorized":false,"visibility_verified":false,"structural_verified":false,"source_fidelity_verified":false});
    if let Some(g) = &grouped {
        result["seed_native_invocations"] = g["native_invocations"].clone();
    }
    if result != stored_result {
        return Err(bad("prior tapered facade receipt differs"));
    }
    let mut members = Vec::new();
    let mut keys = BTreeSet::new();
    for m in rows(&head.controls["members"])? {
        let rows = replacements
            .remove(str_key(m, "object_id")?)
            .unwrap_or_else(|| vec![m.clone()]);
        for r in rows {
            if !keys.insert((
                str_key(&r, "prototype")?.to_owned(),
                str_key(&r, "part")?.to_owned(),
            )) {
                return Err(bad("prior tapered logical child key collision"));
            }
            members.push(r);
        }
    }
    if !replacements.is_empty() {
        return Err(bad("prior tapered child controls not assigned"));
    }
    if head.controls.get("profile_raw_material_proof").is_none() {
        head.controls["profile_raw_material_proof"] = head.controls["raw_material_proof"].clone();
    }
    head.controls["raw_material_proof"] = material;
    head.controls["members"] = json!(members);
    head.controls["source_receipt_sha256"] = json!(digest(&result_raw));
    head.controls["checkpoint_sha256"] = json!(after_sha);
    head.controls["revision"] = after["revision"].clone();
    head.controls["world_occurrences_checked"] = json!(placed);
    head.receipt_sha256 = digest(&result_raw);
    head.checkpoint_sha256 = after_sha;
    head.current_cp = after;
    head.current_cp_raw = after_raw;
    head.verify_pins()?;
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn benchmark_targets(parents: &BTreeMap<String, String>, sections: &Sections) -> Vec<Target> {
        (0..6).map(|i|{
            let body_id=format!("parent-{i}");let text=&parents[&body_id];let parent=serde_json::from_str(text).unwrap();let logical=json!({"prototype":"generic-screen","part":format!("panel-{i}"),"role":"glazing"});
            let nominal_lo=[i*3000,0,0];let nominal_hi=[i*3000+2000,200,4000];
            Target{logical,object:format!("object-{i}"),definition:"generic-screen".into(),body_id,parent,parent_row:json!({"id":format!("object-{i}"),"geometry":{"entity":{"kind":"body","archive":text}}}),root:[0.;3],nominal_lo,nominal_hi,sections:sections.clone(),parts:vec![Part{key:"left".into(),origin_mm:[100,10,0],size_mm:[800,180,4000]},Part{key:"right".into(),origin_mm:[1100,10,0],size_mm:[800,180,4000]}],ids:vec![format!("generic-{i}-a"),format!("generic-{i}-b")]}
        }).collect()
    }
    #[test]
    #[ignore = "actual pinned native subprocess comparison: per-member versus bounded multi-member groups"]
    fn actual_grouped_tapered_seeds_identical_and_faster() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_GROUPED_SEED_BENCH_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        assert_eq!(digest_file(&native, 256 * 1024 * 1024).unwrap(), pin);
        let sections = Sections {
            datum_mm: [0; 3],
            source_extent_mm: [20000, 3000, 4000],
            bottom_offset_mm: [0, 0],
            bottom_size_mm: [20000, 3000],
            top_offset_mm: [500, 250],
            top_size_mm: [16000, 2500],
        };
        let mut commands = Vec::new();
        for i in 0..6 {
            commands.extend(
                sections
                    .commands(
                        &format!("parent-{i}"),
                        [i * 3000, 0, 0],
                        [i * 3000 + 2000, 200, 4000],
                    )
                    .unwrap(),
            );
        }
        let b = root.join("parents.batch.json");
        json_new(
            &b,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}),
        )
        .unwrap();
        let cp = root.join("parents.checkpoint.json");
        assert_eq!(
            execute_stage(&native, &root, &b, None, &cp, 0).unwrap()["ok"],
            true
        );
        let parent_raw = fs::read(&cp).unwrap();
        let parents = raw_archives(&serde_json::from_slice(&parent_raw).unwrap()).unwrap();
        assert_eq!(parents.len(), 6);
        let targets = benchmark_targets(&parents, &sections);
        let mut large = benchmark_targets(&parents, &sections);
        for (i, t) in large.iter_mut().enumerate() {
            t.parts = (0..16)
                .map(|j| Part {
                    key: format!("b{j}"),
                    origin_mm: [10 + j * 120, 10, 0],
                    size_mm: [100, 180, 4000],
                })
                .collect();
            t.ids = (0..16).map(|j| format!("large-{i}-{j}")).collect();
        }
        let bounded = grouped_seed_plan(&large).unwrap();
        assert!(bounded.len() > 1);
        assert!(bounded
            .iter()
            .all(|g| g.commands.len() <= NATIVE_SEED_COMMAND_CAP));
        assert_eq!(bounded.iter().map(|g| g.children.len()).sum::<usize>(), 96);
        for g in &bounded {
            assert_eq!(
                g.commands
                    .iter()
                    .filter(|c| c["type"] == "box_bounds_mm")
                    .count(),
                g.children.len()
            );
        }

        let baseline = root.join("baseline");
        fs::create_dir(&baseline).unwrap();
        let start = Instant::now();
        let mut old = Vec::new();
        let mut old_n = 0u64;
        for (i, t) in targets.iter().enumerate() {
            let (a, r) =
                seed_member(t, &native, &pin, &baseline.join(format!("target-{i:03}"))).unwrap();
            old_n += r["native_invocations"].as_u64().unwrap();
            old.push(a);
        }
        let baseline_ms = start.elapsed().as_millis();
        let start = Instant::now();
        let (new, report) = seed_grouped(&targets, &native, &pin, &root.join("grouped")).unwrap();
        let grouped_ms = start.elapsed().as_millis();
        let new_n = report["native_invocations"].as_u64().unwrap();
        assert_eq!(old_n, 6);
        assert_eq!(new_n, 1);
        let mut all_shapes = Vec::new();
        for ((t, a), (b, _)) in targets.iter().zip(old.iter()).zip(new.iter()) {
            assert_eq!(a, b, "actual raw BRep archive bytes changed by batching");
            let (_, _, shapes, proof) = prove_member(t, b).unwrap();
            assert_eq!(proof["child_shape_count"], 2);
            assert!(proof["actual_child_containment"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["strict_raw_containment"] == true));
            all_shapes.extend(shapes);
        }
        let material = prove_changed_material(&all_shapes, &[], &[]).unwrap();
        assert_eq!(material["raw_positive_overlap_pair_count_involving_new"], 0);
        assert_eq!(fs::read(&cp).unwrap(), parent_raw);
        let receipt = json!({"schema":"tomoai.grouped-tapered-seed-benchmark/1","scope":"six independently authored native tapered rectangular parents, identical 12 native child seeds; scratch only","native_cli_sha256":pin,"baseline_native_invocations":old_n,"grouped_native_invocations":new_n,"baseline_elapsed_ms":baseline_ms as u64,"grouped_elapsed_ms":grouped_ms as u64,"actual_child_archives_byte_identical":true,"actual_parent_source_unchanged":true,"raw_material_proof":material,"grouped_seed_receipt":report});
        json_new(&root.join("benchmark.json"), &receipt).unwrap();
        println!("actual grouped tapered seed baseline {old_n} processes {baseline_ms} ms; grouped {new_n} process {grouped_ms} ms; 12 archives byte-identical");
        assert!(
            grouped_ms < baseline_ms,
            "measured grouped run was not faster"
        );
    }
    #[test]
    #[ignore = "actual verified recovered profile and explicit prior tapered facade successor; no native launch"]
    fn actual_cold_tapered_facade_successor_replay() {
        let path = |key: &str| PathBuf::from(std::env::var_os(key).unwrap());
        let draft = path("TOMOAI_TAPERED_FACADE_DRAFT");
        let attempt = path("TOMOAI_TAPERED_FACADE_ATTEMPT");
        let recovered = path("TOMOAI_TAPERED_FACADE_RECOVERED");
        let prior = path("TOMOAI_TAPERED_FACADE_PRIOR");
        let previous = std::env::var_os("TOMOAI_TAPERED_FACADE_PREVIOUS")
            .map(PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let manifest_sha = std::env::var("TOMOAI_TAPERED_FACADE_MANIFEST_SHA").unwrap();
        let expected = std::env::var("TOMOAI_TAPERED_FACADE_EXPECTED_OCCURRENCES")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let expected_members = std::env::var("TOMOAI_TAPERED_FACADE_EXPECTED_MEMBERS")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let manifest = fs::read(recovered.join("seed-manifest.json")).unwrap();
        let h = crate::reference_runner::component_split::load_world_profile_successor(
            &draft,
            &previous,
            &attempt,
            &recovered,
            &manifest,
            &manifest_sha,
        )
        .unwrap();
        let source = h.current_cp_raw.clone();
        let current = fs::read(prior.join("successor.checkpoint.json")).unwrap();
        let h = replay_verified_successor(h, &prior).unwrap();
        assert_eq!(h.current_cp_raw, current);
        assert_eq!(h.checkpoint_sha256, digest(&current));
        assert_eq!(h.controls["world_occurrences_checked"], expected);
        assert_eq!(
            rows(&h.controls["members"]).unwrap().len(),
            expected_members
        );
        assert_eq!(
            fs::read(recovered.join("successor.checkpoint.json")).unwrap(),
            source
        );
        let c = rows(&h.controls["members"]).unwrap();
        let child_count = c
            .iter()
            .filter(|v| v["body_id"].as_str().unwrap_or("").starts_with("replace-"))
            .count();
        assert!(child_count >= 2);
        for m in c {
            assert_eq!(rows(&m["raw_world_stations"]).unwrap().len(), 2);
        }
        let frame = model_frame(
            "Review current explicit logical facade controls only.",
            &h.controls,
        )
        .unwrap();
        println!("actual cold facade successor revision {}, current occurrences {}, changed-profile member count {}, controls frame bytes {}, cp sha {}",h.controls["revision"],expected,expected_members,frame.len(),h.checkpoint_sha256);
        assert!(
            replay_verified_successor(h, &prior).is_err(),
            "stale duplicate prior must not advance head"
        );
    }
    #[test]
    #[ignore = "read-only actual recovered profile model frame, explicit original/retained paths and manifest pin"]
    fn actual_tapered_model_frame_fits_current_recovered_inventory() {
        let path = |key: &str| PathBuf::from(std::env::var_os(key).unwrap());
        let draft = path("TOMOAI_TAPERED_FACADE_DRAFT");
        let attempt = path("TOMOAI_TAPERED_FACADE_ATTEMPT");
        let recovered = path("TOMOAI_TAPERED_FACADE_RECOVERED");
        let previous = std::env::var_os("TOMOAI_TAPERED_FACADE_PREVIOUS")
            .map(PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let manifest_sha = std::env::var("TOMOAI_TAPERED_FACADE_MANIFEST_SHA").unwrap();
        let expected = std::env::var("TOMOAI_TAPERED_FACADE_EXPECTED_MEMBERS")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let manifest = fs::read(recovered.join("seed-manifest.json")).unwrap();
        let h = crate::reference_runner::component_split::load_world_profile_successor(
            &draft,
            &previous,
            &attempt,
            &recovered,
            &manifest,
            &manifest_sha,
        )
        .unwrap();
        let frame=model_frame("Refine the existing visible tapered facade with a consistent editable grid, retaining the current profile.",&h.controls).unwrap();
        let v: Value = serde_json::from_slice(&frame).unwrap();
        assert_eq!(v["listed_member_count"], expected);
        let groups = rows(&v["current_member_groups"]).unwrap();
        assert_eq!(
            groups
                .iter()
                .map(|g| rows(&g["members"]).unwrap().len())
                .sum::<usize>(),
            expected
        );
        let text = std::str::from_utf8(&frame).unwrap();
        for k in [
            "object_id",
            "body_id",
            "definition_id",
            "checkpoint_sha256",
            "source_receipt_sha256",
            "raw_world_stations",
            "native_archive_sha256",
        ] {
            assert!(!text.contains(k), "private field {k}");
        }
        println!("verified current model frame: {} bytes, {} explicit logical facade members, {} grouped rows, revision {}, current placed {}, frame sha {}",frame.len(),expected,groups.len(),h.controls["revision"],h.controls["world_occurrences_checked"],digest(&frame));
        assert!(
            frame.len() <= 64 * 1024,
            "actual model frame exceeds existing provider bound"
        );
        h.verify_pins().unwrap();
    }
    #[test]
    #[ignore = "requires actual retained generic profile recovery package and pinned native atomic carrier"]
    fn actual_tapered_parameter_grid_preserves_profile_and_strict_voids() {
        let path = |key: &str| PathBuf::from(std::env::var_os(key).unwrap());
        let draft = path("TOMOAI_TAPERED_FACADE_DRAFT");
        let attempt = path("TOMOAI_TAPERED_FACADE_ATTEMPT");
        let recovered = path("TOMOAI_TAPERED_FACADE_RECOVERED");
        let native = path("TOMOAI_ANALYTIC_NATIVE");
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let manifest_sha = std::env::var("TOMOAI_TAPERED_FACADE_MANIFEST_SHA").unwrap();
        let root = path("TOMOAI_TAPERED_FACADE_OUTPUT");
        fs::create_dir(&root).unwrap();
        let manifest = fs::read(recovered.join("seed-manifest.json")).unwrap();
        let h = crate::reference_runner::component_split::load_world_profile_successor(
            &draft,
            &[],
            &attempt,
            &recovered,
            &manifest,
            &manifest_sha,
        )
        .unwrap();
        let source = h.current_cp_raw.clone();
        let source_cp = h.current_cp.clone();
        let controls = model_controls(&h.controls).unwrap();
        let c = rows(&controls["current_controls"]).unwrap();
        assert_eq!(c.len(), 1);
        let g = &c[0];
        assert_eq!(g["role"], "glazing");
        assert_eq!(g["source_parameter_size_mm"], json!([3520, 240, 3760]));
        let request = json!({"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":g["prototype"],"part":g["part"],"role":g["role"]}],"series":[{"key_prefix":"panel","origin_mm":[100,10,0],"size_mm":[1000,220,3760],"repeat":[{"axis":"x","count":2,"step_mm":2200}]}]}]});
        let out = root.join("edited");
        let r = run_verified(&encode(&request).unwrap(), h, &native, &pin, &out, true).unwrap();
        assert_eq!(r["target_count"], 1);
        assert_eq!(r["replacement_count"], 2);
        assert_eq!(r["world_occurrences_checked"], 8);
        assert_eq!(r["native_undo_steps"], 1);
        assert_eq!(r["raw_material_proof"]["protected_void_count"], 2);
        assert_eq!(r["raw_material_proof"]["strict_protected_void_checks"], 4);
        assert_eq!(
            r["raw_material_proof"]["protected_void_raw_overlap_strict"],
            true
        );
        let after: Value =
            serde_json::from_slice(&fs::read(out.join("successor.checkpoint.json")).unwrap())
                .unwrap();
        let hdir = root.join("history-proof");
        fs::create_dir(&hdir).unwrap();
        let b = hdir.join("undo.batch.json");
        let u = hdir.join("undo.checkpoint.json");
        json_new(&b,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":after["revision"],"commands":[{"type":"undo"}]})).unwrap();
        assert_eq!(
            execute_stage(
                &native,
                &hdir,
                &b,
                Some(&out.join("successor.checkpoint.json")),
                &u,
                0
            )
            .unwrap()["ok"],
            true
        );
        let undo: Value = serde_json::from_slice(&fs::read(&u).unwrap()).unwrap();
        assert_eq!(graph(&undo).unwrap(), graph(&source_cp).unwrap());
        let b = hdir.join("redo.batch.json");
        let re = hdir.join("redo.checkpoint.json");
        json_new(&b,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":undo["revision"],"commands":[{"type":"redo"}]})).unwrap();
        assert_eq!(
            execute_stage(&native, &hdir, &b, Some(&u), &re, 1).unwrap()["ok"],
            true
        );
        let redo: Value = serde_json::from_slice(&fs::read(&re).unwrap()).unwrap();
        assert_eq!(graph(&redo).unwrap(), graph(&after).unwrap());
        assert_eq!(
            fs::read(recovered.join("successor.checkpoint.json")).unwrap(),
            source
        );
    }
}
