//! Contained same-identity rectangular geometry edit on a verified current chain.
use super::*;
const REQUEST: &str = "tomoai.component-resize/1";
const RECEIPT: &str = "tomoai.component-resize-result/1";
const WORLD_REQUEST: &str = "tomoai.component-resize-world/1";
const WORLD_RECEIPT: &str = "tomoai.component-resize-world-result/1";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    prototype: String,
    part: String,
    offset_mm: Mm,
    size_mm: Mm,
}
fn contained(old: Mm, offset: Mm, size: Mm) -> Result<Mm> {
    let end = add(offset, size)?;
    if (0..3).any(|k| offset[k] < 0 || size[k] <= 0 || end[k] > old[k]) || size == old {
        return Err(bad(
            "resize must remove material and stay inside current rectangular member",
        ));
    }
    Ok(end)
}
fn general_end(old: Mm, offset: Mm, size: Mm) -> Result<Mm> {
    let end = add(offset, size)?;
    if size.iter().any(|v| *v <= 0) || offset == [0; 3] && size == old {
        return Err(bad("resize needs positive lengths and a changed box"));
    }
    Ok(end)
}
pub(super) fn bind(
    controls: &Value,
    prototype: &str,
    part: &str,
    offset: Mm,
    size: Mm,
) -> Result<Vec<u8>> {
    let c = rows(&controls["controls"])?
        .iter()
        .find(|c| c["prototype"] == prototype && c["part"] == part)
        .ok_or_else(|| bad("selected current resize target absent"))?;
    let old = mm(&c["size_mm"])?;
    general_end(old, offset, size)?;
    let schema = if contained(old, offset, size).is_ok() {
        REQUEST
    } else {
        WORLD_REQUEST
    };
    encode(
        &json!({"schema":schema,"receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"prototype":prototype,"part":part,"offset_mm":offset,"size_mm":size}),
    )
}
struct Prepared {
    c: Value,
    bounds: (Mm, Mm),
    limits: ([(f64, f64); 3], [(f64, f64); 3]),
    seed_command: Value,
    world: Option<Value>,
}
fn prepare(h: &Head, r: &Request) -> Result<Prepared> {
    if (r.schema != REQUEST && r.schema != WORLD_REQUEST)
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
    {
        return Err(bad("resize current head pin differs"));
    }
    let c = h
        .controls
        .iter()
        .find(|c| c["prototype"] == r.prototype && c["part"] == r.part)
        .ok_or_else(|| bad("selected current resize target absent"))?
        .clone();
    let end = if r.schema == REQUEST {
        contained(mm(&c["size_mm"])?, r.offset_mm, r.size_mm)?
    } else {
        general_end(mm(&c["size_mm"])?, r.offset_mm, r.size_mm)?
    };
    let origin = mm(&c["staged_origin_mm"])?;
    let lo = add(origin, r.offset_mm)?;
    let hi = add(origin, end)?;
    let g = graph(&h.cp)?;
    let o = rows(&g["objects"])?
        .iter()
        .find(|o| o["id"] == c["object_id"])
        .ok_or_else(|| bad("selected resize object absent"))?;
    if o["owner"]["id"] != c["definition_id"] || o["mode"] != "definition_member" {
        return Err(bad("selected resize owner differs"));
    }
    let old: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
        .map_err(|_| bad("old resize archive"))?;
    if old["id"] != c["body_id"] {
        return Err(bad("selected body identity differs"));
    }
    let limits = old_bounds(&old)?;
    // A preflight using the exact representation the endpoint constructor is
    // required to produce; prove again from actual generated archive.
    if r.schema == REQUEST
        && !contains_exact(
            &limits,
            (lo.map(|x| x as f64 / 1000.), hi.map(|x| x as f64 / 1000.)),
        )
    {
        return Err(bad(
            "requested nominal endpoints exceed actual current material; choose a genuinely contained resize",
        ));
    }
    let world = if r.schema == WORLD_REQUEST {
        Some(super::resize_world::prove(h, &c, (lo, hi))?)
    } else {
        None
    };
    let seed_command = json!({"type":"box_bounds_mm","id":c["body_id"],"min_mm":lo,"max_mm":hi});
    Ok(Prepared {
        c,
        bounds: (lo, hi),
        limits,
        seed_command,
        world,
    })
}
fn seed_batch(p: &Prepared) -> Value {
    json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":[p.seed_command]})
}
fn prove(h: &Head, p: &Prepared, path: &Path, raw: &[u8]) -> Result<(Value, Value)> {
    let (sha, _, bounds) = archive(path, 1)?;
    let bid = str_key(&p.c, "body_id")?;
    let cp: Value = serde_json::from_slice(raw).map_err(|_| bad("resize seed archive"))?;
    let parts = raw_archives(&cp)?;
    let actual = bounds
        .get(bid)
        .ok_or_else(|| bad("resize native seed absent"))?;
    let (lo, hi) = p.bounds;
    if sha != digest(raw)
        || parts.len() != 1
        || bounds.len() != 1
        || (0..3)
            .any(|k| actual.0[k] != lo[k] as f64 / 1000. || actual.1[k] != hi[k] as f64 / 1000.)
        || (p.world.is_none() && !contains_exact(&p.limits, *actual))
    {
        return Err(bad("native resize seed endpoint/containment differs"));
    }
    // Both seed and source are actual native rectangular bodies, and the
    // pre-existing replacement helper also requires identical topology IDs.
    let raw_part = parts
        .get(bid)
        .ok_or_else(|| bad("resize seed body absent"))?;
    let body: Value = serde_json::from_str(raw_part).map_err(|_| bad("resize body archive"))?;
    let q = old_bounds(&body)?;
    if (0..3).any(|k| q.0[k] != (actual.0[k], 0.) || q.1[k] != (actual.1[k], 0.)) {
        return Err(bad(
            "native resize endpoints are not the actual exact bounds",
        ));
    }
    let (expected, mut edits) =
        super::super::replacement_edits(graph(&h.cp)?, &parts, &BTreeSet::from([bid.to_owned()]))?;
    if edits.len() != 1 {
        return Err(bad("one selected same-identity edit required"));
    }
    Ok((expected, edits.remove(0)))
}
fn edit_batch(r: &Request, command: &Value) -> Value {
    json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]})
}
fn verify(
    h: &Head,
    r: &Request,
    p: &Prepared,
    expected: &Value,
    command: &Value,
    raw: &[u8],
    seed_sha: &str,
) -> Result<Value> {
    let next: Value = serde_json::from_slice(raw).map_err(|_| bad("resize successor JSON"))?;
    let revision = r
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("resize revision overflow"))?;
    if next["revision"] != revision || graph(&next)? != expected {
        return Err(bad("resize successor native graph differs"));
    }
    super::super::verify_transition(&h.cp, &next, std::slice::from_ref(command))?;
    let mut receipt = json!({"schema":RECEIPT,"state":"isolated_same_history_component_resize_verified","request":r,"source_checkpoint_sha256":h.cp_sha,"source_receipt_sha256":h.receipt_sha,"source_revision":r.revision,"successor_revision":revision,"successor_checkpoint_sha256":digest(raw),"selected_seed_checkpoint_sha256":seed_sha,"source_object":p.c["object_id"],"source_body_id":p.c["body_id"],"source_definition_id":p.c["definition_id"],"affected_block_occurrences":p.c["occurrence_count"],"world_occurrences_checked":h.placed,"protected_voids_preserved_by_subset":rows(&h.candidate["world_protected_voids"])?.len(),"original_material_subset_verified":true,"native_undo_steps":1,"single_undo":true,"selected_seed_count":1,"new_full_document_generated":false,"source_binding":h.binding,"project_write_authorized":false,"structural_verified":false,"source_fidelity_verified":false,"support_contacts_verified":false});
    if let Some(world) = &p.world {
        receipt["schema"] = json!(WORLD_RECEIPT);
        receipt["state"] = json!("isolated_same_history_component_world_resize_verified");
        let fields = receipt
            .as_object_mut()
            .ok_or_else(|| bad("resize receipt object"))?;
        fields.remove("original_material_subset_verified");
        fields.remove("protected_voids_preserved_by_subset");
        receipt["exact_world_relations"] = world.clone();
    }
    Ok(receipt)
}
pub(super) fn run(
    value: Value,
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let r: Request = serde_json::from_value(value).map_err(|_| bad("typed resize request"))?;
    let h = load_chain(draft, previous)?;
    let p = prepare(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh resize directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("resize output directory"))?;
    let seed_cmd = dir.join("resize-seed.batch.json");
    json_new(&seed_cmd, &seed_batch(&p))?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let seed = dir.join("resize-seed.checkpoint.json");
    let seeded = execute_stage(native, &dir, &seed_cmd, None, &seed, 0)?;
    if seeded["ok"] != true || seeded["revision"] != 1 {
        return Err(bad("native resize seed failed"));
    }
    let seed_raw = read_bounded(&seed, MAX_CP)?;
    let (expected, command) = prove(&h, &p, &seed, &seed_raw)?;
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &h.cp_raw)?;
    let batch = dir.join("resize.batch.json");
    json_new(&batch, &edit_batch(&r, &command))?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let successor = dir.join("successor.checkpoint.json");
    let report = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 1)?;
    if report["ok"] != true
        || report["base_revision"] != r.revision
        || report["revision"]
            != r.revision
                .checked_add(1)
                .ok_or_else(|| bad("revision overflow"))?
        || report["command_count"] != 1
    {
        return Err(bad("native resize failed"));
    }
    let result = verify(
        &h,
        &r,
        &p,
        &expected,
        &command,
        &read_bounded(&successor, MAX_CP)?,
        &digest(&seed_raw),
    )?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}
pub(super) fn replay(h: &mut Head, dir: &Path, raw: &[u8], prior: &Value) -> Result<()> {
    let r: Request = serde_json::from_value(prior["request"].clone())
        .map_err(|_| bad("prior resize request"))?;
    let p = prepare(h, &r)?;
    let source = pin_read(
        &mut h.pins,
        dir.join("source.checkpoint.json"),
        MAX_CP,
        Some(&h.cp_sha),
    )?;
    if source != h.cp_raw {
        return Err(bad("prior resize source differs"));
    }
    let seed = dir.join("resize-seed.checkpoint.json");
    let seed_sha = str_key(prior, "selected_seed_checkpoint_sha256")?;
    let seed_raw = pin_read(&mut h.pins, seed.clone(), MAX_CP, Some(seed_sha))?;
    let (expected, command) = prove(h, &p, &seed, &seed_raw)?;
    for (name, want) in [
        ("resize-seed.batch.json", seed_batch(&p)),
        ("resize.batch.json", edit_batch(&r, &command)),
    ] {
        let v = pin_read(&mut h.pins, dir.join(name), 16 * 1024 * 1024, None)?;
        if serde_json::from_slice::<Value>(&v).map_err(|_| bad("prior resize batch"))? != want {
            return Err(bad("prior resize batch differs"));
        }
    }
    let sha = str_key(prior, "successor_checkpoint_sha256")?.to_owned();
    let next = pin_read(
        &mut h.pins,
        dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(&sha),
    )?;
    if &verify(h, &r, &p, &expected, &command, &next, seed_sha)? != prior {
        return Err(bad("prior resize receipt differs"));
    }
    let c = h
        .controls
        .iter_mut()
        .find(|c| c["object_id"] == p.c["object_id"])
        .ok_or_else(|| bad("current resize control absent"))?;
    c["size_mm"] = json!(r.size_mm);
    c["staged_origin_mm"] = json!(p.bounds.0);
    c["first_world_origin_mm"] = json!(add(mm(&c["first_world_origin_mm"])?, r.offset_mm)?);
    h.cp = serde_json::from_slice(&next).map_err(|_| bad("prior resize successor"))?;
    h.cp_raw = next;
    h.cp_sha = sha;
    h.receipt_sha = digest(raw);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn containment_is_relative_to_current_box() {
        assert_eq!(
            contained([1000, 200, 1000], [100, 0, 0], [800, 200, 900]).unwrap(),
            [900, 200, 900]
        );
        assert!(contained([1000, 200, 1000], [100, 0, 0], [950, 200, 900]).is_err());
        assert!(contained([1000, 200, 1000], [0, 0, 0], [1000, 200, 1000]).is_err());
        assert!(contained([1000, 200, 1000], [-1, 0, 0], [999, 200, 999]).is_err());
    }
}
