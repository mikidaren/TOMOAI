//! Narrow local first-transition parameter editing. Partial native scratch
//! seeds and verified successor in the existing document history; no project overwrite.
use super::*;

use std::path::PathBuf;
#[derive(Clone)]
struct InputPin {
    path: PathBuf,
    sha: String,
    cap: usize,
    bytes: usize,
    canonical: bool,
}
fn encode(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("canonical parameter JSON"))
}
fn regular_canonical_artifact(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || !fs::symlink_metadata(path)
            .map_err(|_| bad("pinned artifact missing"))?
            .is_file()
        || fs::canonicalize(path).map_err(|_| bad("pinned artifact path"))? != path
    {
        return Err(bad("canonical regular pinned artifact required"));
    }
    Ok(())
}
fn pin_read(
    pins: &mut Vec<InputPin>,
    path: PathBuf,
    cap: usize,
    expected: Option<&str>,
) -> Result<Vec<u8>> {
    regular_canonical_artifact(&path)?;
    let b = read_bounded(&path, cap)?;
    let sha = digest(&b);
    if expected.is_some_and(|h| h != sha.as_str()) {
        return Err(bad("pinned predecessor artifact changed"));
    }
    let bytes = b.len();
    let total = pins
        .iter()
        .try_fold(bytes, |n, p| n.checked_add(p.bytes))
        .ok_or_else(|| bad("parameter chain input cap"))?;
    if total > 256 * 1024 * 1024 {
        return Err(bad("parameter chain input cap"));
    }
    pins.push(InputPin {
        path,
        sha,
        cap,
        bytes,
        canonical: true,
    });
    Ok(b)
}
fn verify_all_pins(pins: &[InputPin]) -> Result<()> {
    for p in pins {
        if p.canonical {
            regular_canonical_artifact(&p.path)?;
        }
        if digest(&read_bounded(&p.path, p.cap)?) != p.sha {
            return Err(bad("source changed during parameter edit"));
        }
    }
    Ok(())
}
struct EditHead {
    recipe: Vec<u8>,
    plan: Value,
    doc_raw: Vec<u8>,
    doc: Value,
    bounds: BTreeMap<String, ([f64; 3], [f64; 3])>,
    pins: Vec<InputPin>,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PinnedStage {
    pub dir: PathBuf,
    pub plan_sha256: String,
    pub checkpoint_sha256: String,
    pub receipt_sha256: String,
    pub seed_report_sha256: String,
    pub revision: u64,
}
fn verify_transition(old: &Value, new: &Value, commands: &[Value]) -> Result<()> {
    let a = old["edits"]
        .as_array()
        .ok_or_else(|| bad("source edit table"))?;
    let b = new["edits"]
        .as_array()
        .ok_or_else(|| bad("successor edit table"))?;
    let n = commands.len();
    if n == 0
        || old["cursor"].as_u64() != Some(a.len() as u64)
        || new["cursor"].as_u64() != Some(b.len() as u64)
        || a.len().checked_add(n) != Some(b.len())
        || b.get(..a.len()) != Some(a.as_slice())
        || old["revision"]
            .as_u64()
            .and_then(|v| v.checked_add(n as u64))
            != new["revision"].as_u64()
    {
        return Err(bad("non-append-only parameter history"));
    }
    let mut x = old.clone();
    let mut y = new.clone();
    for k in ["revision", "cursor", "edits"] {
        x.as_object_mut()
            .ok_or_else(|| bad("checkpoint object"))?
            .remove(k);
        y.as_object_mut()
            .ok_or_else(|| bad("checkpoint object"))?
            .remove(k);
    }
    if x != y {
        return Err(bad("source checkpoint metadata changed"));
    }
    let mut g = graph(old)?.clone();
    for (i, cmd) in commands.iter().enumerate() {
        if cmd["type"] == "transform_batch" {
            let t = &cmd["transform"];
            let w = &t["world_displacement"];
            let dx = w["x"]
                .as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| bad("move x"))?;
            let dz = w["z"]
                .as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| bad("move z"))?;
            if t["kind"] != "move" || w["y"].as_f64() != Some(0.) || (dx != 0.) == (dz != 0.) {
                return Err(bad("unexpected parameter root move"));
            }
            let (axis, d) = if dx != 0. { (0, dx) } else { (2, dz) };
            let targets = cmd["targets"]
                .as_array()
                .ok_or_else(|| bad("floor target list"))?;
            let mut seen = BTreeSet::new();
            for target in targets {
                let id = str_key(target, "id")?;
                if target["kind"] != "instance" || !seen.insert(id) {
                    return Err(bad("floor target"));
                }
                let row = g["instances"]
                    .as_array_mut()
                    .and_then(|a| a.iter_mut().find(|x| x["id"] == id))
                    .ok_or_else(|| bad("floor target missing"))?;
                if row["native_transform"] != row["metre_transform"] {
                    return Err(bad("floor transform mismatch"));
                }
                let z = row["native_transform"][axis][3]
                    .as_f64()
                    .ok_or_else(|| bad("old floor z"))?
                    + d;
                if !z.is_finite() {
                    return Err(bad("floor move result"));
                }
                row["native_transform"][axis][3] = json!(z);
                row["metre_transform"][axis][3] = json!(z);
            }
            if b[a.len() + i]
                != json!({"records":[],"evolution":null,"document_mutation":true,"document_batch":true,"document":g})
            {
                return Err(bad("intermediate floor history differs"));
            }
            continue;
        }
        let e = &cmd["edit"]["edit"];
        if cmd["type"] != "document_edit"
            || cmd["edit"]["kind"] != "block"
            || e["operation"] != "edit_geometry"
        {
            return Err(bad("unexpected parameter command"));
        }
        let o = g["objects"]
            .as_array_mut()
            .and_then(|a| a.iter_mut().find(|o| o["id"] == e["object"]))
            .ok_or_else(|| bad("parameter object missing"))?;
        if o["owner"]["id"] != e["definition"] {
            return Err(bad("parameter object owner"));
        }
        o["geometry"]["entity"] = e["replacement"].clone();
        if b[a.len() + i]
            != json!({"records":[],"evolution":null,"document_mutation":true,"document":g})
        {
            return Err(bad("intermediate native history differs"));
        }
    }
    if graph(new)? != &g {
        return Err(bad("successor graph mismatch"));
    }
    Ok(())
}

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
/// Load and independently verify the original pinned generated assembly.
fn load_original(
    draft: &Path,
    expected_plan_sha: &str,
    expected_checkpoint_sha: &str,
    expected_revision: u64,
    pin: &str,
) -> Result<EditHead> {
    if !draft.is_absolute() {
        return Err(bad("absolute original draft required"));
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
    let old_layout = &old_plan["component_layout_plan"];
    let old_commands = crate::parametric_building::delta_commands(&old_layout["assembly_plan"])?;
    let geom = &prior["native_result"]["geometry"];
    let seed_rev = geom["native_revision"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| bad("old geometry revision"))?;
    let (seed_sha, old_bodies, bounds) = archive(&seed_path, seed_rev)?;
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
    let pins = vec![
        InputPin {
            path: recipe_path,
            sha: digest(&recipe),
            bytes: recipe.len(),
            canonical: false,
            cap: crate::parametric_building::MAX_INPUT,
        },
        InputPin {
            path: plan_path,
            sha: digest(&old_plan_raw),
            bytes: old_plan_raw.len(),
            canonical: false,
            cap: 2 * 1024 * 1024,
        },
        InputPin {
            path: receipt_path,
            sha: digest(&old_receipt_raw),
            bytes: old_receipt_raw.len(),
            canonical: false,
            cap: 1024 * 1024,
        },
        InputPin {
            path: seed_path,
            sha: digest(&seed_raw),
            bytes: seed_raw.len(),
            canonical: false,
            cap: MAX_CP,
        },
        InputPin {
            path: doc_path,
            sha: digest(&doc_raw),
            bytes: doc_raw.len(),
            canonical: false,
            cap: MAX_CP,
        },
    ];
    verify_all_pins(&pins)?;
    Ok(EditHead {
        recipe,
        plan: old_plan,
        doc_raw,
        doc: old_doc,
        bounds,
        pins,
    })
}
fn execute_delta(
    h: EditHead,
    thickness_mm: i64,
    native: &Path,
    pin: &str,
    out: &Path,
    chain: Option<(&[u8], Value)>,
    confirmed_review: Option<Value>,
) -> Result<Value> {
    let delta =
        crate::parametric_building::prepare_wall_seed_delta(&h.recipe, &h.plan, thickness_mm)?;
    execute_seed_delta(h, delta, None, native, pin, out, chain, confirmed_review)
}
fn execute_seed_delta(
    h: EditHead,
    delta: crate::parametric_building::WallSeedDelta,
    opening_edit: Option<Value>,
    native: &Path,
    pin: &str,
    out: &Path,
    chain: Option<(&[u8], Value)>,
    confirmed_review: Option<Value>,
) -> Result<Value> {
    if !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("trusted pinned native and fresh output required"));
    }
    let EditHead {
        recipe: _,
        plan: old_plan,
        doc_raw,
        doc: old_doc,
        mut bounds,
        pins,
    } = h;
    let expected_plan_sha = digest(&encode(&old_plan)?);
    let expected_checkpoint_sha = digest(&doc_raw);
    let expected_revision = old_doc["revision"]
        .as_u64()
        .ok_or_else(|| bad("source revision"))?;
    let old_graph = graph(&old_doc)?;
    let old_body_count = bounds.len();
    let verify_pins = || verify_all_pins(&pins);
    verify_pins()?;
    if old_doc["cursor"].as_u64() != old_doc["edits"].as_array().map(|a| a.len() as u64) {
        return Err(bad("parameter history must be at head"));
    }
    fs::create_dir(out).map_err(|_| bad("fresh parameter output required"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("parameter output path"))?;
    if let Some((raw, _)) = &chain {
        write_new(&dir.join("advance-request.json"), raw)?;
    }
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
    let (mut expected, mut edits) = replacement_edits(old_graph, &raw, delta.selected())?;
    append_floor_moves(old_graph, &mut expected, &mut edits, delta.moves())?;
    let k = edits.len();
    let (world, voids) = verify_world(&delta.next()["component_layout_plan"], &bounds)?;
    let batch = dir.join("successor.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":expected_revision,"commands":&edits}),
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
        .checked_add(k as u64)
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
        || response["command_count"] != k
        || final_cp["revision"] != rev
        || final_cp["cursor"] != old_cursor + k
        || graph(&final_cp)? != &expected
        || old_edits.get(..old_cursor) != new_edits.get(..old_cursor)
    {
        return Err(bad("successor graph or history mismatch"));
    }
    verify_transition(&old_doc, &final_cp, &edits)?;
    verify_pins()?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed after edit"));
    }
    let mut report = json!({"schema":"tomoai.parametric-wall-edit/1","state":"isolated_same_history_parameter_successor_verified","source_plan_sha256":expected_plan_sha,"source_checkpoint_sha256":expected_checkpoint_sha,"source_revision":expected_revision,"successor_revision":rev,"successor_checkpoint_sha256":digest(&final_raw),"next_plan_sha256":digest(&serde_json::to_vec(delta.next()).map_err(|_|bad("next plan encoding"))?),"selected_native_seed_count":n,"retained_seed_count":old_body_count-n,"native_edit_count":k,"native_undo_steps":k,"single_undo":false,"new_full_document_generated":false,"world_occurrences_checked":world,"protected_voids_checked":voids,"world_bounds_tolerance_m":1e-9,"world_overlap_void_tolerance_m":1e-8,"selected_body_ids":delta.selected(),"selected_seed_checkpoint_sha256":partial_sha,"original_source_unchanged":true,"project_write_authorized":false,"structural_verified":false,"native_result":response});
    if let Some(edit) = opening_edit {
        if edit["parameter"] == "floor_to_floor_height" {
            report["schema"] = json!("tomoai.parametric-floor-height-edit/1");
            report["root_translation_mm"] = json!(delta.moves());
            report["moved_root_count"] = json!(delta.moves().len());
        } else if edit["parameter"] == "bay_width" {
            report["schema"] = json!("tomoai.parametric-bay-width-edit/1");
            report["root_translation_mm"] = json!(delta.moves());
            report["moved_root_count"] = json!(delta.moves().len());
        } else {
            report["schema"] = json!("tomoai.parametric-opening-width-edit/1");
        }
        report["parameter_edit"] = edit;
        report["wall_only_chain_continuation_supported"] = json!(false);
    }
    if let Some((raw, meta)) = chain {
        let request_path = dir.join("advance-request.json");
        regular_canonical_artifact(&request_path)?;
        if read_bounded(&request_path, 32768)?.as_slice() != raw {
            return Err(bad("recorded advance request changed"));
        }
        report["advance_request_sha256"] = json!(digest(raw));
        report["verified_predecessor_chain"] = meta;
    }
    if let Some(review) = confirmed_review {
        report["confirmed_review_sha256"] = json!(digest(&encode(&review)?));
        report["confirmed_review"] = review;
    }
    json_new(&dir.join("result.json"), &report)?;
    Ok(report)
}

fn append_floor_moves(
    source: &Value,
    expected: &mut Value,
    edits: &mut Vec<Value>,
    moves: &BTreeMap<String, ([i64; 3], [i64; 3])>,
) -> Result<()> {
    use crate::architectural_dyadic::Q;
    if moves.is_empty() {
        return Ok(());
    }
    let mut groups: BTreeMap<(usize, i64), Vec<Value>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for i in expected["instances"]
        .as_array_mut()
        .ok_or_else(|| bad("instance table"))?
    {
        let name = str_key(i, "name")?.to_owned();
        let Some(&(a, b)) = moves.get(&name) else {
            continue;
        };
        let axis = match (a[0] != b[0], a[2] != b[2], a[1] == b[1]) {
            (true, false, true) => 0,
            (false, true, true) => 2,
            _ => return Err(bad("noncardinal parameter root move")),
        };
        if !seen.insert(name)
            || i["owner"]["kind"] != "model"
            || i["mode"] != "normal"
            || i["material_source"] == "parent"
            || i["native_transform"] != i["metre_transform"]
        {
            return Err(bad("floor move owner/axis"));
        }
        visible_layer(source, &i["layer"])?;
        let x = i["native_transform"].clone();
        let m: [[f64; 4]; 4] = serde_json::from_value(x).map_err(|_| bad("floor move matrix"))?;
        for r in 0..4 {
            for c in 0..4 {
                if c == 3 && r < 3 {
                    if Q::from_native_mm(a[r], m[r][3]).is_none() {
                        return Err(bad("floor source translation mismatch"));
                    }
                } else if m[r][c] != if r == c { 1.0 } else { 0.0 } {
                    return Err(bad("nontranslation root"));
                }
            }
        }
        let d = b[axis]
            .checked_sub(a[axis])
            .ok_or_else(|| bad("move overflow"))?;
        if d == 0 || d % 125 != 0 {
            return Err(bad("floor displacement not exactly representable"));
        }
        let dz = d as f64 / 1000.;
        let tz = b[axis] as f64 / 1000.;
        let qa = Q::from_native_mm(a[axis], m[axis][3]).ok_or_else(|| bad("old floor factor"))?;
        let qd = Q::from_native_mm(d, dz).ok_or_else(|| bad("move factor"))?;
        let qb = Q::from_native_mm(b[axis], tz).ok_or_else(|| bad("new floor factor"))?;
        if qa.checked_add(qd) != Some(qb) {
            return Err(bad("floor move rounded"));
        }
        i["native_transform"][axis][3] = json!(tz);
        i["metre_transform"][axis][3] = json!(tz);
        let id = str_key(i, "id")?.to_owned();
        groups
            .entry((axis, d))
            .or_default()
            .push(json!({"kind":"instance","id":id}));
    }
    if seen.len() != moves.len() {
        return Err(bad("floor move coverage"));
    }
    for ((axis, d), mut targets) in groups {
        if targets.len() > 256 {
            return Err(bad("floor move budget"));
        }
        targets.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        let mut v = [0.0; 3];
        v[axis] = d as f64 / 1000.;
        edits.push(json!({"type":"transform_batch","targets":targets,"transform":{"kind":"move","world_displacement":{"x":v[0],"y":v[1],"z":v[2]}}}));
    }
    Ok(())
}

fn replacement_edits(
    old_graph: &Value,
    raw: &BTreeMap<String, String>,
    selected: &BTreeSet<String>,
) -> Result<(Value, Vec<Value>)> {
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
    if &touched != selected || edits.len() != selected.len() {
        return Err(bad("incomplete selected edit set"));
    }
    Ok((expected, edits))
}

fn chain_metadata(a: &OriginalAnchor, prefix: &[PinnedStage]) -> Value {
    json!({"original_checkpoint_sha256":a.checkpoint_sha256,"original_plan_sha256":a.plan_sha256,"verified_predecessor_count":prefix.len(),"last_predecessor_receipt_sha256":prefix.last().map(|s|s.receipt_sha256.as_str())})
}

fn verify_stage_advance_request(
    pins: &mut Vec<InputPin>,
    s: &PinnedStage,
    r: &Value,
    a: &OriginalAnchor,
    prefix: &[PinnedStage],
    target_mm: i64,
) -> Result<()> {
    let p = s.dir.join("advance-request.json");
    if prefix.is_empty()
        && r.get("advance_request_sha256").is_none()
        && r.get("verified_predecessor_chain").is_none()
    {
        return match fs::symlink_metadata(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(bad("unexpected first-edit advance request artifact")),
        };
    }
    let sha = r
        .get("advance_request_sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("advanced predecessor request receipt missing"))?;
    let raw = pin_read(pins, p, 32768, Some(sha))?;
    let prior = parse_advance_request(&raw)?;
    if prefix.is_empty() {
        let review = &r["confirmed_review"];
        if prior.schema != "tomoai.parametric-wall-advance/2"
            || review["schema"] != "tomoai.wall-advance-review/1"
            || review["advance_request_sha256"] != digest(&raw)
            || review["head_revision"] != a.revision
            || review["head_checkpoint_sha256"] != a.checkpoint_sha256
            || review["head_plan_sha256"] != a.plan_sha256
            || review["target_mm"] != target_mm
            || review["execution_authorized"] != false
            || r["confirmed_review_sha256"] != digest(&encode(review)?)
        {
            return Err(bad("first reviewed transition requires bound v2 review"));
        }
    }
    if &prior.original != a
        || prior.stages.as_slice() != prefix
        || prior.thickness_mm != target_mm
        || r["verified_predecessor_chain"] != chain_metadata(a, prefix)
    {
        return Err(bad("prior advance request or predecessor metadata differs"));
    }
    Ok(())
}

fn verify_previous_stage(
    h: &mut EditHead,
    s: &PinnedStage,
    native_pin: &str,
    a: &OriginalAnchor,
    prefix: &[PinnedStage],
    allow_mixed: bool,
) -> Result<()> {
    if !s.dir.is_absolute() {
        return Err(bad("absolute pinned stage required"));
    }
    let read = |pins: &mut Vec<InputPin>, name: &str, cap: usize, sha: Option<&str>| {
        pin_read(pins, s.dir.join(name), cap, sha)
    };
    let plan_raw = read(
        &mut h.pins,
        "next-building-plan.json",
        2 * 1024 * 1024,
        Some(&s.plan_sha256),
    )?;
    let plan: Value = serde_json::from_slice(&plan_raw).map_err(|_| bad("stage plan JSON"))?;
    let receipt_raw = read(
        &mut h.pins,
        "result.json",
        1024 * 1024,
        Some(&s.receipt_sha256),
    )?;
    let r: Value = serde_json::from_slice(&receipt_raw).map_err(|_| bad("stage receipt JSON"))?;
    let cp_raw = read(
        &mut h.pins,
        "successor.checkpoint.json",
        MAX_CP,
        Some(&s.checkpoint_sha256),
    )?;
    let cp: Value = serde_json::from_slice(&cp_raw).map_err(|_| bad("stage checkpoint JSON"))?;
    let prev_sha = digest(&h.doc_raw);
    let prev_plan_sha = digest(&encode(&h.plan)?);
    let base = h.doc["revision"]
        .as_u64()
        .ok_or_else(|| bad("source revision"))?;
    let (delta, wall_mm) = match r["schema"].as_str() {
        Some("tomoai.parametric-wall-edit/1") => {
            let mm = plan["recipe"]["wall_thickness_mm"]
                .as_i64()
                .ok_or_else(|| bad("stage parameter"))?;
            (
                crate::parametric_building::prepare_wall_seed_delta(&h.recipe, &h.plan, mm)?,
                Some(mm),
            )
        }
        Some("tomoai.parametric-opening-width-edit/1") if allow_mixed => (
            opening::verify_prior_opening(h, s, &r, a, prefix, native_pin)?,
            None,
        ),
        Some("tomoai.parametric-floor-height-edit/1") if allow_mixed => (
            floor::verify_prior_floor_height(h, s, &r, a, prefix, native_pin)?,
            None,
        ),
        Some("tomoai.parametric-bay-width-edit/1") if allow_mixed => (
            bay::verify_prior_bay_width(h, s, &r, a, prefix, native_pin)?,
            None,
        ),
        _ => return Err(bad("unknown parameter stage schema")),
    };
    let n = delta.selected().len();
    let mut moved_graph = graph(&h.doc)?.clone();
    let mut move_edits = Vec::new();
    append_floor_moves(
        graph(&h.doc)?,
        &mut moved_graph,
        &mut move_edits,
        delta.moves(),
    )?;
    let k = n + move_edits.len();
    if matches!(
        r["schema"].as_str(),
        Some("tomoai.parametric-floor-height-edit/1" | "tomoai.parametric-bay-width-edit/1")
    ) && (r["root_translation_mm"] != json!(delta.moves())
        || r["moved_root_count"] != delta.moves().len())
    {
        return Err(bad("floor receipt moves differ"));
    }
    let rev = base
        .checked_add(k as u64)
        .ok_or_else(|| bad("revision overflow"))?;
    if n > h.bounds.len()
        || s.revision != rev
        || cp["revision"].as_u64() != Some(rev)
        || &plan != delta.next()
        || encode(&plan)? != plan_raw
        || r["state"] != "isolated_same_history_parameter_successor_verified"
        || r["source_plan_sha256"] != prev_plan_sha
        || r["source_checkpoint_sha256"] != prev_sha
        || r["source_revision"] != base
        || r["successor_revision"] != rev
        || r["next_plan_sha256"] != s.plan_sha256
        || r["successor_checkpoint_sha256"] != s.checkpoint_sha256
        || r["selected_body_ids"] != json!(delta.selected())
        || r["selected_native_seed_count"] != n
        || r["retained_seed_count"] != h.bounds.len() - n
        || r["native_edit_count"] != k
        || r["native_undo_steps"] != k
        || r["single_undo"] != false
        || r["new_full_document_generated"] != false
        || r["project_write_authorized"] != false
        || r["native_result"]["ok"] != true
        || r["native_result"]["base_revision"] != base
        || r["native_result"]["revision"] != rev
        || r["native_result"]["command_count"] != k
    {
        return Err(bad("pinned stage receipt or recipe differs"));
    }
    if let Some(mm) = wall_mm {
        verify_stage_advance_request(&mut h.pins, s, &r, a, prefix, mm)?;
    }
    if read(
        &mut h.pins,
        "source.checkpoint.json",
        MAX_CP,
        Some(&prev_sha),
    )? != h.doc_raw
        || read(
            &mut h.pins,
            "selected-seed-plan.json",
            2 * 1024 * 1024,
            None,
        )? != encode(delta.stage())?
    {
        return Err(bad("stage source or seed plan differs"));
    }
    let partial_sha = str_key(&r, "selected_seed_checkpoint_sha256")?;
    let partial = read(
        &mut h.pins,
        "selected-seeds/master.checkpoint.json",
        MAX_CP,
        Some(partial_sha),
    )?;
    let sr: Value = serde_json::from_slice(&read(
        &mut h.pins,
        "selected-seeds/run-report.json",
        1024 * 1024,
        Some(&s.seed_report_sha256),
    )?)
    .map_err(|_| bad("seed run receipt JSON"))?;
    if sr["native_cli_sha256"] != native_pin
        || sr["checkpoint_sha256"] != partial_sha
        || sr["native_revision"] != n
        || sr["project_write_authorized"] != false
    {
        return Err(bad("prior native seed receipt differs"));
    }
    let (sha, actual, new_bounds) =
        archive(&s.dir.join("selected-seeds/master.checkpoint.json"), n)?;
    if sha != partial_sha || actual.keys().cloned().collect::<BTreeSet<_>>() != *delta.selected() {
        return Err(bad("prior selected seed coverage differs"));
    }
    let raw = raw_archives(
        &serde_json::from_slice(&partial).map_err(|_| bad("prior partial archive JSON"))?,
    )?;
    let (mut expected, mut edits) = replacement_edits(graph(&h.doc)?, &raw, delta.selected())?;
    append_floor_moves(graph(&h.doc)?, &mut expected, &mut edits, delta.moves())?;
    let batch =
        json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":base,"commands":&edits});
    if read(&mut h.pins, "successor.batch.json", 2 * 1024 * 1024, None)? != encode(&batch)?
        || graph(&cp)? != &expected
    {
        return Err(bad("prior native batch or graph differs"));
    }
    verify_transition(&h.doc, &cp, &edits)?;
    let mut bounds = h.bounds.clone();
    bounds.extend(new_bounds);
    let (w, v) = verify_world(&plan["component_layout_plan"], &bounds)?;
    if r["world_occurrences_checked"] != w || r["protected_voids_checked"] != v {
        return Err(bad("prior world coverage differs"));
    }
    verify_all_pins(&h.pins)?;
    h.recipe = encode(&plan["recipe"])?;
    h.plan = plan;
    h.doc = cp;
    h.doc_raw = cp_raw;
    h.bounds = bounds;
    Ok(())
}

/// Backward-compatible first-transition operator route.
pub(crate) fn run(
    draft: &Path,
    plan_sha: &str,
    checkpoint_sha: &str,
    revision: u64,
    thickness_mm: i64,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    if !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("trusted pinned native and fresh output required"));
    }
    execute_delta(
        load_original(draft, plan_sha, checkpoint_sha, revision, pin)?,
        thickness_mm,
        native,
        pin,
        out,
        None,
        None,
    )
}
#[derive(PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginalAnchor {
    dir: PathBuf,
    recipe_sha256: String,
    plan_sha256: String,
    receipt_sha256: String,
    seed_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AdvanceRequest {
    schema: String,
    original: OriginalAnchor,
    stages: Vec<PinnedStage>,
    thickness_mm: i64,
}
fn parse_advance_request(raw: &[u8]) -> Result<AdvanceRequest> {
    let v = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict isolated successor request"))?;
    if !v.is_object()
        || !v["original"].is_object()
        || !v["stages"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named isolated continuation records required"));
    }
    let q: AdvanceRequest =
        serde_json::from_value(v).map_err(|_| bad("isolated successor request fields"))?;
    let admitted = match q.schema.as_str() {
        "tomoai.parametric-wall-advance/1" => (1..=8).contains(&q.stages.len()),
        "tomoai.parametric-wall-advance/2" => q.stages.len() <= 8,
        _ => false,
    };
    if !admitted {
        return Err(bad("invalid isolated continuation schema or count"));
    }
    Ok(q)
}

pub(crate) fn run_advance(raw: &[u8], native: &Path, pin: &str, out: &Path) -> Result<Value> {
    let q = parse_advance_request(raw)?;
    if q.stages.is_empty() {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "first isolated advance requires review and confirmation",
        ));
    }
    if q.stages.len() >= 8 {
        return Err(bad("isolated predecessor chain capacity reached"));
    }
    if !q.original.dir.is_absolute()
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("pinned isolated continuation required"));
    }
    let dirs = verified_chain_dirs(&q.original, &q.stages)?;
    let parent = out
        .parent()
        .ok_or_else(|| bad("isolated output parent required"))?;
    if fs::canonicalize(parent).map_err(|_| bad("isolated output parent missing"))? != parent
        || dirs.iter().any(|d| out.starts_with(d))
    {
        return Err(bad(
            "output must be outside all immutable predecessor directories",
        ));
    }
    let a = q.original;
    let h = load_verified_chain(
        &a,
        &q.stages,
        native,
        pin,
        q.schema == "tomoai.parametric-wall-advance/2",
    )?;
    let metadata = chain_metadata(&a, &q.stages);
    execute_delta(
        h,
        q.thickness_mm,
        native,
        pin,
        out,
        Some((raw, metadata)),
        None,
    )
}

fn verified_chain_dirs(a: &OriginalAnchor, stages: &[PinnedStage]) -> Result<BTreeSet<PathBuf>> {
    let mut dirs = BTreeSet::new();
    for p in std::iter::once(&a.dir).chain(stages.iter().map(|s| &s.dir)) {
        if !p.is_absolute()
            || fs::canonicalize(p)
                .map_err(|_| bad("pinned directory missing"))?
                .as_path()
                != p.as_path()
            || !p.is_dir()
            || !dirs.insert(p.clone())
        {
            return Err(bad("canonical unique predecessor directories required"));
        }
    }
    Ok(dirs)
}

fn load_verified_chain(
    a: &OriginalAnchor,
    stages: &[PinnedStage],
    native: &Path,
    pin: &str,
    allow_mixed: bool,
) -> Result<EditHead> {
    if stages.len() > 8 || !native.is_absolute() || digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("pinned isolated continuation required"));
    }
    verified_chain_dirs(a, stages)?;
    for name in [
        "recipe.json",
        "building-plan.json",
        "result.json",
        "native/geometry/master.checkpoint.json",
        "native/document/master.checkpoint.json",
    ] {
        regular_canonical_artifact(&a.dir.join(name))?;
    }

    let mut h = load_original(
        &a.dir,
        &a.plan_sha256,
        &a.checkpoint_sha256,
        a.revision,
        pin,
    )?;
    for (name, sha) in [
        ("recipe.json", &a.recipe_sha256),
        ("result.json", &a.receipt_sha256),
        ("native/geometry/master.checkpoint.json", &a.seed_sha256),
    ] {
        if !h
            .pins
            .iter()
            .any(|p| p.path == a.dir.join(name) && p.sha.as_str() == sha.as_str())
        {
            return Err(bad("original artifact pins differ"));
        }
    }
    for p in &mut h.pins {
        p.canonical = true;
    }
    verify_all_pins(&h.pins)?;
    for (i, s) in stages.iter().enumerate() {
        verify_previous_stage(&mut h, s, pin, a, &stages[..i], allow_mixed)?;
    }
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed during parameter review"));
    }
    Ok(h)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlsRequest {
    schema: String,
    original: OriginalAnchor,
    stages: Vec<PinnedStage>,
}
pub(crate) fn inspect_wall_controls(raw: &[u8], native: &Path, pin: &str) -> Result<Value> {
    let v = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict isolated control request"))?;
    if !v.is_object()
        || !v["original"].is_object()
        || !v["stages"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named isolated control records required"));
    }
    let q: ControlsRequest =
        serde_json::from_value(v).map_err(|_| bad("isolated control request fields"))?;
    let building = q.schema == "tomoai.parametric-building-controls/1";
    if !(building || q.schema == "tomoai.parametric-wall-controls/1" && !q.stages.is_empty()) {
        return Err(bad("isolated control schema"));
    }
    let h = load_verified_chain(&q.original, &q.stages, native, pin, building)?;
    let r = &h.plan["recipe"];
    let current = r["wall_thickness_mm"]
        .as_i64()
        .ok_or_else(|| bad("verified wall parameter absent"))?;
    let max = r["max_wall_thickness_mm"]
        .as_i64()
        .ok_or_else(|| bad("verified maximum parameter absent"))?;
    let side = &h.plan["side_wall_blueprint"];
    if side["controls"] != json!([{"key":"wall","max_mm":max,"min_mm":20,"value_mm":current}])
        || current < 20
        || current > max
        || current % 2 != 0
    {
        return Err(bad("verified wall control differs from recipe"));
    }
    verify_all_pins(&h.pins)?;
    let mut result = json!({"schema":"tomoai.parametric-wall-controls-result/1","state":"verified_isolated_control_state","revision":h.doc["revision"],"checkpoint_sha256":digest(&h.doc_raw),"plan_sha256":digest(&encode(&h.plan)?),"wall_thickness_mm":current,"slider":{"key":"wall_thickness_mm","current_mm":current,"minimum_mm":20,"maximum_mm":max,"step_mm":2},"side_wall_blueprint_graph":side["graph"],"blueprint_scope":h.plan["blueprint_scope"],"graph_role":"side_wall_recipe_diagram_not_native_associative_binding","current_stage_count":q.stages.len(),"advance_available":q.stages.len()<8,"advance_availability_scope":"stage_count_only_not_preview_or_permission","controls_request_sha256":digest(raw),"execution_authorized_by_status":false,"project_write_authorized":false,"live_desktop_verified":false,"native_associative_graph_persisted":false,"single_native_undo":false,"native_invocations":0,"model_calls":0});
    if building {
        let history_at_head =
            h.doc["cursor"].as_u64() == h.doc["edits"].as_array().map(|a| a.len() as u64);
        result["schema"] = json!("tomoai.parametric-building-controls-result/1");
        result["controls"] = crate::parametric_building::building_controls(
            &h.plan,
            q.stages.len(),
            history_at_head,
        )?;
        result["world_occurrence_count"] = json!(h.plan["component_layout_plan"]
            ["world_components"]
            .as_array()
            .ok_or_else(|| bad("missing verified occurrences"))?
            .len());
    }
    Ok(result)
}

#[path = "parametric_delta_review.rs"]
mod review;
pub(crate) use review::{confirm_wall_advance_review, prepare_wall_advance_review};

#[path = "parametric_delta_opening.rs"]
mod opening;
pub(crate) use opening::{confirm_opening_width_review, prepare_opening_width_review};

#[path = "parametric_delta_floor.rs"]
mod floor;
pub(crate) use floor::{confirm_floor_height_review, prepare_floor_height_review};

#[path = "parametric_delta_bay.rs"]
mod bay;
pub(crate) use bay::{confirm_bay_width_review, prepare_bay_width_review};
