//! Multi-definition world station reconstruction; each source tier must be a
//! current directly owned rectangular definition. One native history edit.
use super::*;
#[path = "nominal_cold.rs"]
mod nominal_cold;
#[path = "profile_storey_revision.rs"]
mod profile_storey_revision;
pub(crate) use profile_storey_revision::{
    bind_profile_storey_choice, profile_storey_agent_controls, replay_profile_storey_successor,
    run_profile_storey_verified,
};
#[path = "nominal_recovery.rs"]
mod nominal_recovery;
pub(crate) use nominal_cold::{
    inspect_world_profile_successor, load_world_profile_successor, VerifiedWorldProfile,
};
pub(crate) use nominal_recovery::recover_world_profile;
use nominal_recovery::{verify_seed_pins, SeedPin};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Station {
    z_mm: i64,
    origin_xy_mm: [i64; 2],
    size_xy_mm: [i64; 2],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    instances: Vec<String>,
    stations: Vec<Station>,
    deform_owned_voids: bool,
    selected_nominal_concept_reconstruction: bool,
}
struct PreparedProfile {
    changed: Vec<(Request, Prepared)>,
    anchors: Vec<Value>,
}
fn verify_anchor(
    h: &Head,
    name: &str,
    lo: Mm,
    hi: Mm,
    lower_join: bool,
    upper_join: bool,
) -> Result<Value> {
    use std::cmp::Ordering;
    let g = graph(&h.cp)?;
    let root = unique(&g["instances"], "name", name)?;
    let d = unique(&g["definitions"], "id", str_key(root, "definition")?)?;
    let t = tx(root)?;
    let mut lower: Option<RawLoft> = None;
    let mut upper: Option<RawLoft> = None;
    let mut count = 0usize;
    for m in rows(&d["members"])? {
        let o = unique(
            &g["objects"],
            "id",
            m.as_str().ok_or_else(|| bad("anchor member ID"))?,
        )?;
        if o["owner"]["id"] != d["id"] {
            return Err(bad("foreign stationary anchor member"));
        }
        let raw = from_native_archive(&body(o)?, t)?;
        if lower
            .as_ref()
            .is_none_or(|v| raw.z_cmp(v, false) == Ordering::Less)
        {
            lower = Some(raw.clone());
        }
        if upper
            .as_ref()
            .is_none_or(|v| raw.z_cmp(v, true) == Ordering::Greater)
        {
            upper = Some(raw);
        }
        count += 1;
    }
    let (lrel, le) = lower
        .ok_or_else(|| bad("empty stationary anchor"))?
        .z_station_relation(lo[2], false)?;
    let (hrel, he) = upper
        .ok_or_else(|| bad("empty stationary anchor"))?
        .z_station_relation(hi[2], true)?;
    // Preserve existing raw boundaries even when nominal and raw differ. A
    // nonzero residual is NOT equality/contact. The changed-vs-anchor exact
    // material and void checks below are still mandatory.
    Ok(json!({"instance":name,"native_member_count":count,
        "source_world_nominal_bounds_mm":{"min_mm":lo,"max_mm":hi},
        "lower_shared_z":lower_join,"upper_shared_z":upper_join,
        "lower_raw_envelope_vs_canonical_station":lrel,"upper_raw_envelope_vs_canonical_station":hrel,
        "lower_raw_z_deviation_mm_upper_bound":le,"upper_raw_z_deviation_mm_upper_bound":he,
        "lower_shared_z_verified":lower_join && lrel=="equal",
        "upper_shared_z_verified":upper_join && hrel=="equal",
        "native_rows_unchanged":true}))
}
fn prepare_profile(h: &Head, r: &Profile) -> Result<PreparedProfile> {
    if r.schema != PROFILE_SCHEMA
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
        || !r.deform_owned_voids
        || !r.selected_nominal_concept_reconstruction
        || !(2..=32).contains(&r.instances.len())
        || r.stations.len() != r.instances.len() + 1
        || r.instances.iter().collect::<BTreeSet<_>>().len() != r.instances.len()
        || r.stations.windows(2).any(|w| w[0].z_mm >= w[1].z_mm)
        || r.stations.iter().any(|s| {
            s.z_mm.unsigned_abs() > 1_000_000_000
                || s.origin_xy_mm
                    .iter()
                    .chain(s.size_xy_mm.iter())
                    .any(|x| x.unsigned_abs() > 1_000_000_000)
                || s.size_xy_mm.iter().any(|&x| x <= 0)
        })
    {
        return Err(bad("typed current contiguous tier world profile required"));
    }
    let controls = inspect(h)?;
    let available = &controls["tier_nominal_controls"];
    let mut result = Vec::new();
    let mut anchors = Vec::new();
    let mut count = 0usize;
    for (i, name) in r.instances.iter().enumerate() {
        let c = unique(available, "instance", name)?;
        let lo = mm(&c["world_nominal_bounds_mm"]["min_mm"])?;
        let hi = mm(&c["world_nominal_bounds_mm"]["max_mm"])?;
        let b = &r.stations[i];
        let t = &r.stations[i + 1];
        if b.z_mm != lo[2] || t.z_mm != hi[2] {
            return Err(bad(
                "selected tier must preserve both existing world Z stations in order",
            ));
        }
        let req = Request {
            schema: SCHEMA.into(),
            receipt_sha256: r.receipt_sha256.clone(),
            checkpoint_sha256: r.checkpoint_sha256.clone(),
            revision: r.revision,
            prototype: str_key(c, "prototype")?.to_owned(),
            instance: name.clone(),
            source_extent_mm: mm(&c["source_extent_mm"])?,
            bottom_offset_mm: [b.origin_xy_mm[0] - lo[0], b.origin_xy_mm[1] - lo[1]],
            bottom_size_mm: b.size_xy_mm,
            top_offset_mm: [t.origin_xy_mm[0] - lo[0], t.origin_xy_mm[1] - lo[1]],
            top_size_mm: t.size_xy_mm,
            deform_owned_voids: true,
            selected_nominal_concept_reconstruction: true,
        };
        if req.bottom_offset_mm == [0, 0]
            && req.top_offset_mm == [0, 0]
            && req.bottom_size_mm == req.source_extent_mm[..2]
            && req.top_size_mm == req.source_extent_mm[..2]
        {
            // Read-only stationary anchor; actual raw Z residuals are recorded,
            // never corrected or passed off as equality. Never replace or seed it.
            let anchor = verify_anchor(h, name, lo, hi, i > 0, i + 1 < r.instances.len())?;
            count = count
                .checked_add(
                    anchor["native_member_count"]
                        .as_u64()
                        .ok_or_else(|| bad("anchor count"))? as usize,
                )
                .ok_or_else(|| bad("profile leaf count"))?;
            if count > 1024 {
                return Err(bad(
                    "selected profile exceeds 1024 native material and void witnesses",
                ));
            }
            anchors.push(anchor);
            continue;
        }
        let p = prepare(h, &req)?;
        count = count
            .checked_add(p.seeds.len())
            .ok_or_else(|| bad("profile leaf count"))?;
        if count > 1024 {
            return Err(bad(
                "selected profile exceeds 1024 native material and void witnesses",
            ));
        }
        result.push((req, p));
    }
    if result.is_empty() {
        return Err(bad("nominal world profile is a no-op"));
    }
    Ok(PreparedProfile {
        changed: result,
        anchors,
    })
}

pub(crate) fn run_profile(
    value: Value,
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let r: Profile =
        serde_json::from_value(value).map_err(|_| bad("typed world profile request"))?;
    let h = load_chain(draft, previous)?;
    let prepared = prepare_profile(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh world profile output required"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("world profile output path"))?;
    json_new(&dir.join("request.json"), &json!(r))?;
    let mut archives = Vec::new();
    let mut receipts = Vec::new();
    for (i, (_, p)) in prepared.changed.iter().enumerate() {
        let (a, receipt) = seed_report(p, native, pin, &dir.join(format!("seed-{i:02}")))?;
        archives.push(a);
        receipts.push(receipt);
    }
    finish_profile(
        &h,
        &r,
        &prepared,
        &archives,
        &receipts,
        native,
        pin,
        &dir,
        &[],
        Value::Null,
    )
}
fn finish_profile(
    h: &Head,
    r: &Profile,
    prepared: &PreparedProfile,
    archives: &[BTreeMap<String, String>],
    receipts: &[Value],
    native: &Path,
    pin: &str,
    dir: &Path,
    recovery_pins: &[SeedPin],
    recovery: Value,
) -> Result<Value> {
    let (expected, command, proof) = profile_proof(h, r, prepared, archives)?;
    json_new(&dir.join("raw-proof.json"), &proof)?;
    let source = dir.join("source.checkpoint.json");
    write_new(&source, &h.cp_raw)?;
    let batch = dir.join("world-profile.batch.json");
    let batch_value = json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]});
    if encode(&batch_value)?.len() > 16 * 1024 * 1024 {
        return Err(bad("world profile exceeds native bounded batch carrier"));
    }
    json_new(&batch, &batch_value)?;
    verify_all_pins(&h.pins)?;
    verify_seed_pins(recovery_pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native world profile carrier changed"));
    }
    let successor = dir.join("successor.checkpoint.json");
    let carrier = execute_stage(native, &dir, &batch, Some(&source), &successor, 1)?;
    if carrier["ok"] != true
        || carrier["base_revision"] != r.revision
        || carrier["revision"].as_u64() != r.revision.checked_add(1)
    {
        return Err(bad("native atomic world profile receipt differs"));
    }
    let bytes = read_bounded(&successor, MAX_CP)?;
    let cp: Value =
        serde_json::from_slice(&bytes).map_err(|_| bad("world profile successor checkpoint"))?;
    super::super::super::component_refinement::verify_atomic_transition(&h.cp, &cp, &expected)?;
    if graph(&cp)? != &expected || cp["revision"].as_u64() != r.revision.checked_add(1) {
        return Err(bad("world profile successor graph differs"));
    }
    verify_all_pins(&h.pins)?;
    verify_seed_pins(recovery_pins)?;
    let receipt = profile_receipt(
        h, r, prepared, receipts, &proof, &cp, &bytes, pin, &recovery,
    );
    json_new(&dir.join("result.json"), &receipt)?;
    Ok(receipt)
}

fn profile_proof(
    h: &Head,
    r: &Profile,
    prepared: &PreparedProfile,
    archives: &[BTreeMap<String, String>],
) -> Result<(Value, Value, Value)> {
    let selected = prepared
        .changed
        .iter()
        .zip(archives.iter())
        .map(|((r, p), a)| (r, p, a))
        .collect::<Vec<_>>();
    let (expected, command, mut proof) = prove_many(h, &selected, selected.len() > 1, true)?;
    proof["selected_profile_root_count"] = json!(r.instances.len());
    proof["stationary_anchor_root_count"] = json!(prepared.anchors.len());
    proof["stationary_anchors"] = json!(prepared.anchors);
    proof["positive_intersection_involving_changed"] =
        proof["positive_intersection_involving_selected"].clone();
    // Existing stationary-anchor/untouched pairs are deliberately not recertified.
    proof["positive_intersection_involving_selected"] = if prepared.anchors.is_empty() {
        proof["raw_positive_overlap_pair_count"].clone()
    } else {
        Value::Null
    };
    Ok((expected, command, proof))
}
fn profile_receipt(
    h: &Head,
    r: &Profile,
    prepared: &PreparedProfile,
    receipts: &[Value],
    proof: &Value,
    cp: &Value,
    bytes: &[u8],
    pin: &str,
    recovery: &Value,
) -> Value {
    let raw_z_equal = prepared.anchors.iter().all(|a| {
        (a["lower_shared_z"] != true || a["lower_shared_z_verified"] == true)
            && (a["upper_shared_z"] != true || a["upper_shared_z_verified"] == true)
    });
    let receipt = json!({"schema":"tomoai.component-tier-world-profile-result/1","state":"isolated_same_history_world_profile_verified",
        "request":r,"source_binding":h.binding,"source_receipt_sha256":h.receipt_sha,
        "source_checkpoint_sha256":h.cp_sha,"successor_checkpoint_sha256":digest(&bytes),
        "source_revision":r.revision,"successor_revision":cp["revision"],"native_cli_sha256":pin,
        "seed_receipts":receipts,"recovery":recovery,"raw_material_proof":proof,"world_occurrences_checked":proof["world_occurrences_checked"],"selected_identity_preserved":true,
        "all_other_native_rows_preserved":true,"native_undo_steps":1,"single_undo":true,
        "shared_nominal_world_stations":true,"raw_z_station_equality_verified":raw_z_equal,"stationary_anchors":prepared.anchors,
        "raw_xy_seam_point_equality_claimed":false,"piecewise_planar_not_curved":true,
        "old_rectangle_chain_continuation_supported":false,"new_full_document_generated":false,
        "project_write_authorized":false,"source_fidelity_verified":false,"structural_verified":false,
        "support_contacts_verified":false});
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "pinned actual native multiple selected definitions one edit + Undo/Redo"]
    fn actual_multi_tier_shared_world_profile_same_document() {
        run_profile_case(false);
    }
    #[test]
    #[ignore = "pinned native profile with one stationary anchor and one changed tier"]
    fn actual_stationary_anchor_profile_same_document() {
        run_profile_case(true);
    }
    fn run_profile_case(anchor: bool) {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_MULTI_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let mut f = super::super::tests::fixture();
        let mut proto = f["prototypes"][0].clone();
        proto["key"] = json!("upper");
        f["prototypes"].as_array_mut().unwrap().push(proto);
        f["instances"].as_array_mut().unwrap().push(json!({"key":"tier-b","prototype":"upper","group":"upper-group","origin_mm":[0,0,4000]}));
        let raw = encode(&f).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::super::run_agent_draft(&candidate, &binding, &native, &pin, &draft)
            .unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let mut req = json!({"schema":PROFILE_SCHEMA,"receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],
            "instances":["tier-a","tier-b"],"stations":[
                {"z_mm":0,"origin_xy_mm":[0,0],"size_xy_mm":[4000,3000]},
                {"z_mm":4000,"origin_xy_mm":[500,300],"size_xy_mm":[3000,2400]},
                {"z_mm":8000,"origin_xy_mm":[250,125],"size_xy_mm":[3500,2750]}],
            "deform_owned_voids":true,"selected_nominal_concept_reconstruction":true});
        if anchor {
            req["stations"][1]["origin_xy_mm"] = json!([0, 0]);
            req["stations"][1]["size_xy_mm"] = json!([4000, 3000]);
        }
        let mut noop = req.clone();
        for station in noop["stations"].as_array_mut().unwrap() {
            station["origin_xy_mm"] = json!([0, 0]);
            station["size_xy_mm"] = json!([4000, 3000]);
        }
        match prepare_profile(&h, &serde_json::from_value(noop).unwrap()) {
            Err(e) => assert!(e.message.contains("no-op"), "{}", e.message),
            Ok(_) => panic!("all-noop profile unexpectedly admitted"),
        }
        let mut wrong = req.clone();
        wrong["stations"][1]["z_mm"] = json!(4001);
        assert!(prepare_profile(&h, &serde_json::from_value(wrong).unwrap()).is_err());
        let out = root.join("edit");
        let result = super::super::super::run_chain_local(
            &encode(&req).unwrap(),
            &draft,
            &[],
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(result["native_undo_steps"], 1);
        assert_eq!(
            result["raw_material_proof"]["selected_member_count"],
            if anchor { 3 } else { 6 }
        );
        assert_eq!(
            result["raw_material_proof"]["selected_root_count"],
            if anchor { 1 } else { 2 }
        );
        assert_eq!(
            result["raw_material_proof"]["stationary_anchor_root_count"],
            if anchor { 1 } else { 0 }
        );
        assert_eq!(result["raw_material_proof"]["world_occurrences_checked"], 7);
        assert_eq!(result["raw_material_proof"]["protected_void_count"], 2);
        assert_eq!(
            result["raw_material_proof"]["positive_intersection_involving_changed"],
            0
        );
        let cp: Value = serde_json::from_slice(
            &read_bounded(&out.join("successor.checkpoint.json"), MAX_CP).unwrap(),
        )
        .unwrap();
        let g = graph(&cp).unwrap();
        let old = graph(&h.cp).unwrap();
        assert_eq!(g["instances"], old["instances"]);
        assert_eq!(g["definitions"], old["definitions"]);
        assert_eq!(g["groups"], old["groups"]);
        if anchor {
            let anchor_def = unique(&old["definitions"], "name", "tier").unwrap();
            for id in rows(&anchor_def["members"]).unwrap() {
                let id = id.as_str().unwrap();
                assert_eq!(
                    unique(&old["objects"], "id", id).unwrap(),
                    unique(&g["objects"], "id", id).unwrap()
                );
            }
            assert_eq!(result["stationary_anchors"][0]["instance"], "tier-a");
            assert_eq!(
                result["stationary_anchors"][0]["upper_shared_z_verified"],
                false
            );
            assert_eq!(
                result["stationary_anchors"][0]["upper_raw_envelope_vs_canonical_station"],
                "below"
            );
            assert_eq!(result["raw_z_station_equality_verified"], false);
            assert!(
                result["raw_material_proof"]["positive_intersection_involving_selected"].is_null()
            );
            let batch: Value = serde_json::from_slice(
                &read_bounded(&out.join("world-profile.batch.json"), 16 * 1024 * 1024).unwrap(),
            )
            .unwrap();
            assert_eq!(
                batch["commands"][0]["edit"]["edit"]["operation"],
                "edit_definition_geometries"
            );
            assert_eq!(
                batch["commands"][0]["edit"]["edit"]["members"]
                    .as_array()
                    .unwrap()
                    .len(),
                3
            );
            assert!(!out.join("seed-01").exists());
        }
        let undo = out.join("undo.batch.json");
        json_new(&undo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":cp["revision"],"commands":[{"type":"undo"}]})).unwrap();
        let undone = out.join("undo.checkpoint.json");
        execute_stage(
            &native,
            &out,
            &undo,
            Some(&out.join("successor.checkpoint.json")),
            &undone,
            10,
        )
        .unwrap();
        let u: Value = serde_json::from_slice(&read_bounded(&undone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&u).unwrap(), old);
        let redo = out.join("redo.batch.json");
        json_new(&redo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":u["revision"],"commands":[{"type":"redo"}]})).unwrap();
        let redone = out.join("redo.checkpoint.json");
        execute_stage(&native, &out, &redo, Some(&undone), &redone, 11).unwrap();
        let v: Value = serde_json::from_slice(&read_bounded(&redone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&v).unwrap(), g);
        assert_eq!(
            digest(&read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP).unwrap()),
            h.cp_sha
        );
    }
}
