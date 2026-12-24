//! Explicit shared modules over existing bounded flat component layouts.
//! The /1 compiler remains the authority for seed body and group validation.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    key: String,
    slots: Vec<String>,
    roots: Vec<ModuleRoot>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleRoot {
    key: String,
    group: String,
    translation_mm: [i64; 3],
    flat_instances: Vec<String>,
}

fn matrix(t: [i64; 3]) -> Value {
    let [x, y, z] = t.map(|a| a as f64 / 1000.);
    json!([
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.]
    ])
}
fn neutral_instance(id: &str, name: &str, def: &str, layer: &str, t: [i64; 3]) -> Value {
    let m = matrix(t);
    json!({"id":id,"name":name,"definition":def,"owner":{"kind":"model"},"mode":"normal","layer":layer,"material":null,"material_source":"layer","native_transform":m,"metre_transform":m})
}
fn exact_sum(a: f64, b: f64) -> Option<f64> {
    // Error-free TwoSum for the bounded finite normal input range.
    if [a, b]
        .iter()
        .any(|v| !v.is_finite() || v.abs() > 1e7 || (*v != 0. && v.abs() < 1e-9))
    {
        return None;
    }
    let s = a + b;
    let q = s - a;
    let residual = (a - (s - q)) + (b - q);
    (residual == 0.).then_some(s)
}
fn bounded_mm(t: [i64; 3]) -> bool {
    t.iter().all(|x| x.unsigned_abs() <= 1_000_000_000)
}
pub(super) fn prepare_module(mut value: Value, source: &[u8]) -> Result<Value> {
    let raw = value
        .as_object_mut()
        .and_then(|o| o.remove("module"))
        .ok_or_else(|| bad("nested module required"))?;
    if !raw.is_object()
        || !raw["roots"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named nested module records required"));
    }
    let n: Module = serde_json::from_value(raw).map_err(|_| bad("invalid nested module fields"))?;
    if !key(&n.key) || !(2..=32).contains(&n.slots.len()) || !(2..=32).contains(&n.roots.len()) {
        return Err(bad("nested module budget"));
    }
    value["schema"] = json!("tomoai.reference-document-assembly/1");
    let flat = prepare(
        &serde_json::to_vec(&value).map_err(|_| bad("flat manifest encoding"))?,
        source,
    )?;
    let request: Request =
        serde_json::from_value(value).map_err(|_| bad("flat manifest fields"))?;
    let ns = &request.building_key;
    let layer = uid(ns, "layer", "concept");
    if request.prototypes.iter().any(|p| p.key == n.key) {
        return Err(bad("module name collides with prototype"));
    }
    let mut names = BTreeSet::new();
    for slot in &n.slots {
        unique(slot, &mut names)?;
        if flat["object_keys"].get(slot.as_str()).is_some() {
            return Err(bad("nested slot identity collides with body"));
        }
    }
    let mut flats = BTreeMap::new();
    for p in &request.prototypes {
        for i in &p.instances {
            flats.insert(i.key.as_str(), (p, i.translation_mm));
        }
    }
    let total = flats.values().try_fold(0usize, |acc, (p, _)| {
        acc.checked_add(p.members.len())
            .filter(|n| *n <= 1024)
            .ok_or_else(|| bad("nested expanded leaf budget"))
    })?;
    if total == 0 {
        return Err(bad("empty nested leaves"));
    }
    let groups = request
        .groups
        .iter()
        .map(|g| (g.key.as_str(), g))
        .collect::<BTreeMap<_, _>>();
    let mut cmds = Vec::new();
    let mut inserts = BTreeMap::new();
    let mut group_rows = BTreeMap::new();
    let mut reserved = BTreeSet::<String>::new();
    let mut reserve = |v: &Value| -> Result<()> {
        let id = v.as_str().ok_or_else(|| bad("missing document UUID"))?;
        if !reserved.insert(id.to_owned()) {
            return Err(bad("document UUID collision"));
        }
        Ok(())
    };
    for c in flat["batch"]["commands"]
        .as_array()
        .ok_or_else(|| bad("flat commands"))?
    {
        let e = &c["edit"]["edit"];
        match c["edit"]["kind"].as_str() {
            Some("block") if e["operation"] == "insert" => {
                reserve(&e["instance"]["id"])?;
                inserts.insert(
                    e["instance"]["name"]
                        .as_str()
                        .ok_or_else(|| bad("flat instance name"))?,
                    e["instance"].clone(),
                );
            }
            Some("group") => {
                reserve(&e["id"])?;
                group_rows.insert(
                    e["name"].as_str().ok_or_else(|| bad("flat group name"))?,
                    e.clone(),
                );
            }
            Some("block") if e["operation"] == "define" => {
                reserve(&e["definition"]["id"])?;
                cmds.push(c.clone());
            }
            Some("initialize" | "create_material") => {
                reserve(&e["id"])?;
                cmds.push(c.clone());
            }
            Some("attach") => {
                for a in e.as_array().ok_or_else(|| bad("attach rows"))? {
                    reserve(&a["id"])?;
                }
                cmds.push(c.clone());
            }
            _ => return Err(bad("unexpected flat document edit")),
        }
    }
    let cp: Value = serde_json::from_slice(source).map_err(|_| bad("source checkpoint"))?;
    let bodies = current(&cp)?;
    if flat["object_keys"].as_object().map(|x| x.len()) != Some(bodies.len())
        || flat["definition_member_body_ids"]
            .as_array()
            .map(|x| x.len())
            != Some(bodies.len())
    {
        return Err(bad(
            "nested module requires all source bodies in definitions",
        ));
    }
    let parent = uid(ns, "nested-module", &n.key);
    reserve(&json!(parent))?;
    let mut seen_flat = BTreeSet::new();
    let mut seen_group = BTreeSet::new();
    let mut signatures = Vec::new();
    let mut slots = Vec::<Value>::new();
    let mut roots = Vec::new();
    let mut paths = BTreeMap::new();
    for (ri, root) in n.roots.iter().enumerate() {
        unique(&root.key, &mut names)?;
        if flat["object_keys"].get(root.key.as_str()).is_some()
            || flats.contains_key(root.key.as_str())
            || !seen_group.insert(root.group.as_str())
            || !bounded_mm(root.translation_mm)
            || root.flat_instances.len() != n.slots.len()
        {
            return Err(bad("invalid module root scope"));
        }
        let group = groups
            .get(root.group.as_str())
            .ok_or_else(|| bad("module group absent"))?;
        let given = root.flat_instances.iter().collect::<BTreeSet<_>>();
        let wanted = group.members.iter().collect::<BTreeSet<_>>();
        if given.len() != root.flat_instances.len() || given != wanted {
            return Err(bad("module root must cover exact existing group"));
        }
        let root_id = uid(ns, "nested-root", &root.key);
        reserve(&json!(root_id))?;
        for (j, k) in root.flat_instances.iter().enumerate() {
            if !seen_flat.insert(k.as_str()) {
                return Err(bad("duplicate flat occurrence"));
            }
            let (p, flat_t) = flats
                .get(k.as_str())
                .ok_or_else(|| bad("flat occurrence missing"))?;
            let old = inserts
                .get(k.as_str())
                .ok_or_else(|| bad("flat insert missing"))?;
            let def = old["definition"]
                .as_str()
                .ok_or_else(|| bad("flat definition id"))?;
            let old_id = old["id"].as_str().ok_or_else(|| bad("flat instance id"))?;
            if old != &neutral_instance(old_id, k, def, &layer, *flat_t) {
                return Err(bad("nested requires neutral canonical flat occurrence"));
            }
            let local = std::array::from_fn(|i| flat_t[i] - root.translation_mm[i]);
            if !bounded_mm(local) {
                return Err(bad("nested slot translation budget"));
            }
            let signature = (p.key.clone(), local);
            if ri == 0 {
                let id = uid(ns, "nested-slot", &format!("{}:{}", n.key, n.slots[j]));
                reserve(&json!(id))?;
                slots.push(neutral_instance(&id, &n.slots[j], def, &layer, local));
                signatures.push(signature);
            } else if signatures[j] != signature {
                return Err(bad("incompatible repeated module slot transforms"));
            }
            let mut world = [0.; 3];
            for i in 0..3 {
                world[i] = exact_sum(
                    root.translation_mm[i] as f64 / 1000.,
                    local[i] as f64 / 1000.,
                )
                .ok_or_else(|| bad("nested composed translation is not exact"))?;
                if world[i] != flat_t[i] as f64 / 1000. {
                    return Err(bad("nested translation differs from flat occurrence"));
                }
            }
            let mut leaf_ids = Vec::new();
            for b in &p.members {
                let body: Value = serde_json::from_str(
                    bodies
                        .get(b)
                        .ok_or_else(|| bad("unit source archive missing"))?,
                )
                .map_err(|_| bad("unit source JSON"))?;
                let f = &body["placement"];
                if f["x_axis"] != json!({"x":1.,"y":0.,"z":0.})
                    || f["y_axis"] != json!({"x":0.,"y":1.,"z":0.})
                    || f["normal"] != json!({"x":0.,"y":0.,"z":1.})
                {
                    return Err(bad("nested module requires identity-axis body seeds"));
                }
                for (i, k) in ["x", "y", "z"].iter().enumerate() {
                    let v = f["origin"][*k].as_f64().ok_or_else(|| bad("body origin"))?;
                    if exact_sum(v, world[i]).is_none() {
                        return Err(bad("nested body world placement is not exact"));
                    }
                }
                leaf_ids.push(flat["object_keys"][b].clone());
            }
            paths.insert(k.clone(),json!({"instance_path":[root_id,slots[j]["id"]],"leaf_object_ids":leaf_ids,"flat_translation_mm":flat_t}));
        }
        roots.push(neutral_instance(
            &root_id,
            &root.key,
            &parent,
            &layer,
            root.translation_mm,
        ));
    }
    if seen_group.len() != groups.len() || seen_flat.len() != flats.len() {
        return Err(bad("incomplete nested module coverage"));
    }
    let members = slots.iter().map(|x| x["id"].clone()).collect::<Vec<_>>();
    let mut owners = BTreeMap::new();
    let mut actual = BTreeMap::new();
    for (slot, row) in n.slots.iter().zip(slots) {
        let id = row["id"].as_str().ok_or_else(|| bad("slot id"))?.to_owned();
        owners.insert(id.clone(), parent.clone());
        actual.insert(slot.clone(), id);
        cmds.push(edit("block", json!({"operation":"insert","instance":row})));
    }
    cmds.push(edit("block",json!({"operation":"define","definition":{"id":parent,"name":n.key,"description":"Shared nested architectural module","url":"","url_tag":"","units":4,"metres_per_unit":1.,"custom_unit_name":"","members":members},"model_objects":members})));
    for (root, row) in n.roots.iter().zip(roots) {
        actual.insert(
            root.key.clone(),
            row["id"].as_str().ok_or_else(|| bad("root id"))?.to_owned(),
        );
        let mut group = group_rows
            .get(root.group.as_str())
            .ok_or_else(|| bad("group edit absent"))?
            .clone();
        group["members"] = json!([row["id"]]);
        cmds.push(edit("block", json!({"operation":"insert","instance":row})));
        cmds.push(edit("group", group));
    }
    if cmds.len() > 256 {
        return Err(bad("nested document command budget"));
    }
    let flat_sha = sha(&serde_json::to_vec(&flat).map_err(|_| bad("flat plan encoding"))?);
    let mut out = flat;
    out["flat_plan_sha256"] = json!(flat_sha);
    out["expanded_leaf_count"] = json!(total);
    out["schema"] = json!("tomoai.reference-document-assembly-plan/2");
    out["batch"]["commands"] = json!(cmds);
    out["instance_keys"] = json!(actual);
    out["nested_slot_owners"] = json!(owners);
    out["flat_instance_paths"] = json!(paths);
    out["render_supported"] = json!(false);
    Ok(out)
}

pub(super) fn verify_nested(
    plan: &Value,
    graph: &Value,
    roots_empty: bool,
    cursor: usize,
    edits: usize,
) -> Result<()> {
    if !roots_empty
        || cursor != edits
        || graph["source_omissions"] != json!([])
        || graph["unit_system"] != 4
        || graph["metres_per_unit"].as_f64() != Some(1.)
    {
        return Err(bad("nested checkpoint incomplete"));
    }
    let commands = plan["batch"]["commands"]
        .as_array()
        .ok_or_else(|| bad("plan commands"))?;
    let list = |k: &str| {
        graph[k]
            .as_array()
            .ok_or_else(|| bad("missing document graph table"))
    };
    let find = |field: &str, id: &Value| {
        list(field)?
            .iter()
            .find(|v| v["id"] == *id)
            .ok_or_else(|| bad("nested document row absent"))
    };
    for (field, count) in [
        ("layers", 1),
        (
            "materials",
            plan["material_keys"]
                .as_object()
                .ok_or_else(|| bad("material map"))?
                .len(),
        ),
        (
            "objects",
            plan["object_keys"]
                .as_object()
                .ok_or_else(|| bad("object map"))?
                .len(),
        ),
        (
            "instances",
            plan["instance_keys"]
                .as_object()
                .ok_or_else(|| bad("instance map"))?
                .len(),
        ),
        (
            "groups",
            commands
                .iter()
                .filter(|c| c["edit"]["kind"] == "group")
                .count(),
        ),
        (
            "definitions",
            commands
                .iter()
                .filter(|c| {
                    c["edit"]["kind"] == "block" && c["edit"]["edit"]["operation"] == "define"
                })
                .count(),
        ),
    ] {
        if list(field)?.len() != count {
            return Err(bad("nested graph row coverage differs"));
        }
    }
    let paths = plan["flat_instance_paths"]
        .as_object()
        .ok_or_else(|| bad("nested paths absent"))?;
    let mut full_paths = BTreeSet::new();
    for p in paths.values() {
        let ids = p["instance_path"]
            .as_array()
            .filter(|x| x.len() == 2)
            .ok_or_else(|| bad("nested path length"))?;
        let root = find("instances", &ids[0])?;
        let child = find("instances", &ids[1])?;
        let parent = find("definitions", &root["definition"])?;
        let unit = find("definitions", &child["definition"])?;
        if root["owner"] != json!({"kind":"model"})
            || child["owner"] != json!({"kind":"definition","id":parent["id"]})
            || !parent["members"]
                .as_array()
                .is_some_and(|a| a.contains(&ids[1]))
            || unit["members"] != p["leaf_object_ids"]
        {
            return Err(bad("nested path ownership or leaf association differs"));
        }
        let layer = find("layers", &root["layer"])?;
        if child["layer"] != root["layer"]
            || !layer["parent"].is_null()
            || !layer["material"].is_null()
            || layer["visible"] != true
            || layer["locked"] != false
            || root["mode"] != "normal"
            || child["mode"] != "definition_member"
            || [root, child]
                .iter()
                .any(|r| r["material_source"] != "layer" || !r["material"].is_null())
        {
            return Err(bad("nested occurrence properties differ"));
        }
        for id in unit["members"]
            .as_array()
            .ok_or_else(|| bad("unit members absent"))?
        {
            if !full_paths.insert((
                ids[0].as_str().ok_or_else(|| bad("root id"))?.to_owned(),
                ids[1].as_str().ok_or_else(|| bad("slot id"))?.to_owned(),
                id.as_str().ok_or_else(|| bad("leaf id"))?.to_owned(),
            )) {
                return Err(bad("duplicate nested leaf path"));
            }
            let leaf = find("objects", id)?;
            if leaf["owner"] != json!({"kind":"definition","id":unit["id"]})
                || leaf["mode"] != "definition_member"
                || leaf["layer"] != root["layer"]
                || leaf["material_source"] != "object"
                || leaf["material"].is_null()
                || leaf["geometry"]["kind"] != "definition_entity"
            {
                return Err(bad("nested leaf ownership or authored material differs"));
            }
            find("materials", &leaf["material"])?;
        }
        let t = p["flat_translation_mm"]
            .as_array()
            .filter(|x| x.len() == 3)
            .ok_or_else(|| bad("flat translation"))?;
        for k in 0..3 {
            let a = root["metre_transform"][k][3]
                .as_f64()
                .ok_or_else(|| bad("root translation"))?;
            let b = child["metre_transform"][k][3]
                .as_f64()
                .ok_or_else(|| bad("child translation"))?;
            if exact_sum(a, b)
                != Some(
                    t[k].as_i64()
                        .ok_or_else(|| bad("flat integer translation"))? as f64
                        / 1000.,
                )
            {
                return Err(bad("nested world translation differs"));
            }
        }
    }
    if plan["expanded_leaf_count"].as_u64() != Some(full_paths.len() as u64)
        || full_paths.len() > 1024
    {
        return Err(bad("nested expanded leaf coverage differs"));
    }
    Ok(())
}

pub(super) fn expected_occurrences(
    plan: &Value,
    new: &[u8],
) -> Result<BTreeMap<String, Vec<Value>>> {
    let cp: Value = serde_json::from_slice(new).map_err(|_| bad("native checkpoint"))?;
    let cursor = cp["cursor"]
        .as_u64()
        .and_then(|x| usize::try_from(x).ok())
        .ok_or_else(|| bad("checkpoint cursor"))?;
    let edits = cp["edits"]
        .as_array()
        .filter(|x| cursor <= x.len())
        .ok_or_else(|| bad("checkpoint edits"))?;
    let graph = edits[..cursor]
        .iter()
        .rev()
        .find_map(|e| e.get("document"))
        .ok_or_else(|| bad("native graph absent"))?;
    let find = |field: &str, id: &Value| {
        graph[field]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["id"] == *id))
            .ok_or_else(|| bad("native graph row absent"))
    };
    let mut expected = BTreeMap::<String, Vec<Value>>::new();
    let mut count = 0usize;
    for p in plan["flat_instance_paths"]
        .as_object()
        .ok_or_else(|| bad("nested paths absent"))?
        .values()
    {
        let path = p["instance_path"]
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| bad("nested path invalid"))?;
        let root = find("instances", &path[0])?;
        let slot = find("instances", &path[1])?;
        let r = root["id"].as_str().ok_or_else(|| bad("root id"))?;
        let t: [i64; 3] = serde_json::from_value(p["flat_translation_mm"].clone())
            .map_err(|_| bad("translation"))?;
        let dm = matrix(t);
        for oid in p["leaf_object_ids"]
            .as_array()
            .ok_or_else(|| bad("leaf ids"))?
        {
            count += 1;
            if count > 1024 {
                return Err(bad("nested occurrence query budget"));
            }
            let o = find("objects", oid)?;
            let raw = o["geometry"]["entity"]["archive"]
                .as_str()
                .ok_or_else(|| bad("leaf archive missing"))?;
            let body: Value = serde_json::from_str(raw).map_err(|_| bad("leaf archive JSON"))?;
            let mut gm = dm.clone();
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                let origin = body["placement"]["origin"][*axis]
                    .as_f64()
                    .ok_or_else(|| bad("leaf origin missing"))?;
                let v = exact_sum(t[k] as f64 / 1000., origin)
                    .ok_or_else(|| bad("leaf world origin not exact"))?;
                gm[k][3] = json!(v);
            }
            expected.entry(r.to_owned()).or_default().push(json!({"root_instance_id":root["id"],"instance_path":path,"definition_path":[root["definition"],slot["definition"]],"object_id":oid,"entity_id":body["id"],"definition_to_world":dm,"geometry_to_world":gm,"layer":o["layer"],"material":o["material"],"material_source":o["material_source"],"orientation_reversed":false}));
        }
    }
    if count == 0
        || expected.len() > 32
        || plan["expanded_leaf_count"].as_u64() != Some(count as u64)
    {
        return Err(bad("nested query coverage differs"));
    }
    Ok(expected)
}
