//! Existing palette assignment on an actual current definition member.
//! Same native document history; no geometry generation or material-table mutation.
use super::*;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    prototype: String,
    part: String,
    material: String,
}
const REQUEST: &str = "tomoai.component-material/1";
const RECEIPT: &str = "tomoai.component-material-result/1";

fn palette(g: &Value) -> Result<Vec<Value>> {
    let mut names_seen = BTreeSet::new();
    let mut out = Vec::new();
    for m in rows(&g["materials"])? {
        let name = str_key(m, "name")?;
        let color = rows(&m["diffuse"])?;
        if !names(name) || !names_seen.insert(name) || color.len() != 4 {
            return Err(bad(
                "material palette requires unique generated names and RGB",
            ));
        }
        out.push(json!({"name":name,"rgb":&color[..3],"id":m["id"]}));
    }
    Ok(out)
}
fn decorate(h: &mut Head) -> Result<Vec<Value>> {
    let g = graph(&h.cp)?;
    let palette = palette(g)?;
    for c in &mut h.controls {
        let o = rows(&g["objects"])?
            .iter()
            .find(|o| o["id"] == c["object_id"])
            .ok_or_else(|| bad("current material object absent"))?;
        if o["material_source"] != "object" {
            return Err(bad("explicit concept member material required"));
        }
        let p = palette
            .iter()
            .find(|p| p["id"] == o["material"])
            .ok_or_else(|| bad("current material absent"))?;
        c["material"] = p["name"].clone();
        c["rgb"] = p["rgb"].clone();
    }
    Ok(palette)
}
pub(super) fn inspect(mut h: Head, count: usize) -> Result<Value> {
    let palette = decorate(&mut h)?;
    let public = palette
        .iter()
        .map(|p| json!({"name":p["name"],"rgb":p["rgb"]}))
        .collect::<Vec<_>>();
    Ok(
        json!({"receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"controls":h.controls,"palette_public":public,"verified_previous_splits":h.previous_split_count,"verified_previous_edits":count}),
    )
}
pub(super) fn bind(
    controls: &Value,
    prototype: &str,
    part: &str,
    material: &str,
) -> Result<Vec<u8>> {
    let c = rows(&controls["controls"])?
        .iter()
        .find(|c| c["prototype"] == prototype && c["part"] == part)
        .ok_or_else(|| bad("selected logical material target absent"))?;
    if c["material"] == material
        || !rows(&controls["palette_public"])?
            .iter()
            .any(|p| p["name"] == material)
    {
        return Err(bad("choose a different existing palette material"));
    }
    encode(
        &json!({"schema":REQUEST,"receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"prototype":prototype,"part":part,"material":material}),
    )
}
struct Prepared {
    graph: Value,
    command: Value,
    object: Value,
    before_material: Value,
    after_material: Value,
    affected: Value,
}
fn prepare(h: &Head, r: &Request) -> Result<Prepared> {
    if r.schema != REQUEST
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
    {
        return Err(bad("material current head pin differs"));
    }
    let c = h
        .controls
        .iter()
        .find(|c| c["prototype"] == r.prototype && c["part"] == r.part)
        .ok_or_else(|| bad("selected current logical material target absent"))?;
    let g = graph(&h.cp)?;
    let palette = palette(g)?;
    let mat = palette
        .iter()
        .find(|m| m["name"] == r.material)
        .ok_or_else(|| bad("unknown existing palette material"))?;
    let target = &c["object_id"];
    let mut expected = g.clone();
    let o = expected["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("document objects"))?
        .iter_mut()
        .find(|o| o["id"] == *target)
        .ok_or_else(|| bad("selected material member absent"))?;
    if o["owner"]["id"] != c["definition_id"]
        || o["mode"] != "definition_member"
        || o["material_source"] != "object"
        || o["material"] == mat["id"]
    {
        return Err(bad(
            "selected definition member material unchanged or not explicit",
        ));
    }
    let before = o["material"].clone();
    o["material"] = mat["id"].clone();
    let command = json!({"type":"document_edit","edit":{"kind":"properties","edit":[{"type":"set_material","target":target,"binding":{"kind":"object","material":mat["id"]}}]}});
    Ok(Prepared {
        graph: expected,
        command,
        object: target.clone(),
        before_material: before,
        after_material: mat["id"].clone(),
        affected: c["occurrence_count"].clone(),
    })
}
fn batch(r: &Request, p: &Prepared) -> Value {
    json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[p.command]})
}
fn verify(h: &Head, r: &Request, p: &Prepared, raw: &[u8]) -> Result<Value> {
    let next: Value = serde_json::from_slice(raw).map_err(|_| bad("material successor JSON"))?;
    let revision = r
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("material revision overflow"))?;
    if next["revision"] != revision || graph(&next)? != &p.graph {
        return Err(bad("native material graph differs"));
    }
    super::super::component_refinement::verify_atomic_transition(&h.cp, &next, &p.graph)?;
    Ok(
        json!({"schema":RECEIPT,"state":"isolated_same_history_component_material_verified","request":r,"source_checkpoint_sha256":h.cp_sha,"source_receipt_sha256":h.receipt_sha,"source_revision":r.revision,"successor_revision":revision,"successor_checkpoint_sha256":digest(raw),"source_object":p.object,"before_material":p.before_material,"after_material":p.after_material,"affected_block_occurrences":p.affected,"world_occurrences_checked":h.placed,"geometry_unchanged":true,"protected_voids_unchanged":true,"new_full_document_generated":false,"single_undo":true,"native_undo_steps":1,"source_binding":h.binding,"project_write_authorized":false,"structural_verified":false,"source_fidelity_verified":false}),
    )
}
pub(super) fn run(
    value: Value,
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let r: Request = serde_json::from_value(value).map_err(|_| bad("typed material request"))?;
    let h = load_chain(draft, previous)?;
    let p = prepare(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh material directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("material output directory"))?;
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &h.cp_raw)?;
    let b = dir.join("material.batch.json");
    json_new(&b, &batch(&r, &p))?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let successor = dir.join("successor.checkpoint.json");
    let report = execute_stage(native, &dir, &b, Some(&frozen), &successor, 1)?;
    if report["ok"] != true
        || report["base_revision"] != r.revision
        || report["revision"]
            != r.revision
                .checked_add(1)
                .ok_or_else(|| bad("revision overflow"))?
        || report["command_count"] != 1
    {
        return Err(bad("native material command failed"));
    }
    let result = verify(&h, &r, &p, &read_bounded(&successor, MAX_CP)?)?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}
pub(super) fn replay(h: &mut Head, dir: &Path, raw: &[u8], prior: &Value) -> Result<()> {
    let r: Request = serde_json::from_value(prior["request"].clone())
        .map_err(|_| bad("prior material request"))?;
    let p = prepare(h, &r)?;
    let source = pin_read(
        &mut h.pins,
        dir.join("source.checkpoint.json"),
        MAX_CP,
        Some(&h.cp_sha),
    )?;
    if source != h.cp_raw {
        return Err(bad("prior material source differs"));
    }
    let batch_raw = pin_read(
        &mut h.pins,
        dir.join("material.batch.json"),
        4 * 1024 * 1024,
        None,
    )?;
    if serde_json::from_slice::<Value>(&batch_raw).map_err(|_| bad("prior material batch"))?
        != batch(&r, &p)
    {
        return Err(bad("prior material batch differs"));
    }
    let sha = str_key(prior, "successor_checkpoint_sha256")?.to_owned();
    let successor = pin_read(
        &mut h.pins,
        dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(&sha),
    )?;
    if &verify(h, &r, &p, &successor)? != prior {
        return Err(bad("prior material receipt differs"));
    }
    h.cp = serde_json::from_slice(&successor).map_err(|_| bad("prior material successor"))?;
    h.cp_raw = successor;
    h.cp_sha = sha;
    h.receipt_sha = digest(raw);
    decorate(h)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual previously generated public isolated draft and native executable; optional current chain"]
    fn actual_material_assignment_and_cold_continuation() {
        let path = |env| PathBuf::from(std::env::var_os(env).unwrap());
        let original = path("TOMOAI_SPLIT_DRAFT");
        let previous = std::env::var_os("TOMOAI_SPLIT_PREVIOUS")
            .map(PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let native = path("TOMOAI_NATIVE_CLI");
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = path("TOMOAI_MATERIAL_OUT");
        let controls = inspect_chain(&original, &previous).unwrap();
        let target = rows(&controls["controls"]).unwrap().first().unwrap();
        let palette = rows(&controls["palette_public"])
            .unwrap()
            .iter()
            .find(|p| p["name"] != target["material"])
            .unwrap();
        let decision = json!({"type":"set_material","prototype":target["prototype"],"part":target["part"],"material":palette["name"]});
        let raw = super::super::bind(&encode(&decision).unwrap(), &controls)
            .unwrap()
            .unwrap();
        let packet = frame(
            "Use a different existing material for the selected part.",
            &controls,
        )
        .unwrap();
        assert!(
            !String::from_utf8(packet)
                .unwrap()
                .contains(target["object_id"].as_str().unwrap())
        );
        let result =
            run_chain_local(&raw, &original, &previous, &native, &pin, &out, true).unwrap();
        assert_eq!(result["geometry_unchanged"], true);
        assert_eq!(result["single_undo"], true);
        let mut next = previous;
        next.push(out);
        let after = inspect_chain(&original, &next).unwrap();
        let current = rows(&after["controls"])
            .unwrap()
            .iter()
            .find(|c| c["object_id"] == target["object_id"])
            .unwrap();
        assert_eq!(current["material"], palette["name"]);
        assert_eq!(current["body_id"], target["body_id"]);
        assert_eq!(current["size_mm"], target["size_mm"]);
    }
}
