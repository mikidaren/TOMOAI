//! Atomic existing-palette reassignment over explicit current logical groups.
//! Geometry, material table and unrelated rows are unchanged. This is not a
//! new RGB/texture/glass transparency or renderer style operation.
use super::*;
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selector {
    prototype: String,
    role: String,
    from_material: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    targets: Vec<Selector>,
    to_material: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    r#type: String,
    assignments: Vec<Assignment>,
}
type Key = (String, String, String);
struct Group {
    objects: Vec<String>,
}
struct Inventory {
    palette: Vec<Value>,
    groups: BTreeMap<Key, Group>,
}
fn inventory(cp: &Value, members: &[Value]) -> Result<Inventory> {
    let g = graph(cp)?;
    let palette = material::palette(g)?;
    let mut objects = BTreeMap::new();
    for o in rows(&g["objects"])? {
        if objects.insert(str_key(o, "id")?, o).is_some() {
            return Err(bad("duplicate material object identity"));
        }
    }
    let mut groups = BTreeMap::<Key, Group>::new();
    let mut seen = BTreeSet::new();
    for m in members {
        let id = str_key(m, "object_id")?;
        if !seen.insert(id) {
            return Err(bad("duplicate current material control"));
        }
        let o = objects
            .get(id)
            .ok_or_else(|| bad("current material object absent"))?;
        if o["owner"]["id"] != m["definition_id"]
            || o["mode"] != "definition_member"
            || o["material_source"] != "object"
        {
            return Err(bad(
                "current member material is not explicit definition material",
            ));
        }
        let p = palette
            .iter()
            .find(|p| p["id"] == o["material"])
            .ok_or_else(|| bad("current material absent"))?;
        let key = (
            str_key(m, "prototype")?.to_owned(),
            str_key(m, "role")?.to_owned(),
            str_key(p, "name")?.to_owned(),
        );
        groups
            .entry(key)
            .or_insert_with(|| Group {
                objects: Vec::new(),
            })
            .objects
            .push(id.to_owned());
    }
    Ok(Inventory { palette, groups })
}
fn public_controls(cp: &Value, members: &[Value]) -> Result<Value> {
    let inv = inventory(cp, members)?;
    let palette = inv
        .palette
        .iter()
        .map(|p| json!({"name":p["name"],"rgb":p["rgb"]}))
        .collect::<Vec<_>>();
    let groups=inv.groups.iter().map(|((p,r,m),g)|json!({"prototype":p,"role":r,"from_material":m,"member_count":g.objects.len()})).collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.current-existing-palette-groups/1","palette":palette,"groups":groups,"maximum_native_property_edits":256,"scope":"Explicit current definition groups only. Each group includes every listed member with that prototype, role and current palette material. Existing palette assignment only, not new colors, transparency, texture or render shading. Stationary or otherwise unlisted members stay unchanged. All selected assignments are one native Undo; no partial truncation."}),
    )
}
pub(crate) fn profile_controls(
    h: &crate::reference_runner::component_split::VerifiedWorldProfile,
) -> Result<Value> {
    public_controls(&h.current_cp, rows(&h.controls["members"])?)
}
struct Prepared {
    expected: Value,
    command: Value,
    changed: usize,
    selection: Value,
}
fn prepare(cp: &Value, members: &[Value], raw: &[u8]) -> Result<Prepared> {
    let r: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict material group proposal"))?,
    )
    .map_err(|_| bad("typed material group assignments"))?;
    if r.r#type != "refine_material_groups" || r.assignments.is_empty() {
        return Err(bad("material group assignments required"));
    }
    let inv = inventory(cp, members)?;
    let mut selected = BTreeMap::<String, Value>::new();
    let mut selections = Vec::new();
    let mut seen = BTreeSet::new();
    for a in r.assignments {
        if a.targets.is_empty() {
            return Err(bad("explicit material target groups required"));
        }
        let target = inv
            .palette
            .iter()
            .find(|p| p["name"] == a.to_material)
            .ok_or_else(|| bad("unknown existing destination palette material"))?;
        for t in a.targets {
            if t.from_material == a.to_material {
                return Err(bad("material group assignment is a no-op"));
            }
            let key = (t.prototype, t.role, t.from_material);
            if !seen.insert(key.clone()) {
                return Err(bad("material group selected twice"));
            }
            let g = inv
                .groups
                .get(&key)
                .ok_or_else(|| bad("selected current material group absent"))?;
            for id in &g.objects {
                if selected.insert(id.clone(), target["id"].clone()).is_some() {
                    return Err(bad("material group object selected twice"));
                }
            }
            selections.push(json!({"prototype":key.0,"role":key.1,"from_material":key.2,"to_material":a.to_material,"changed_members":g.objects.len()}));
        }
    }
    if !(1..=256).contains(&selected.len()) {
        return Err(bad("material group expands outside native 1..256 property edits; select explicit smaller groups"));
    }
    let mut expected = graph(cp)?.clone();
    let mut edits = Vec::new();
    for o in expected["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("current material object table"))?
    {
        let Some(mat) = selected.get(str_key(o, "id")?) else {
            continue;
        };
        o["material"] = mat.clone();
        edits.push(json!({"type":"set_material","target":o["id"],"binding":{"kind":"object","material":mat}}));
    }
    if edits.len() != selected.len() {
        return Err(bad("material selected object inventory differs"));
    }
    Ok(Prepared {
        expected,
        command: json!({"type":"document_edit","edit":{"kind":"properties","edit":edits}}),
        changed: selected.len(),
        selection: json!(selections),
    })
}
fn execute(
    cp: &Value,
    cp_raw: &[u8],
    source_receipt: &str,
    raw: &[u8],
    members: &[Value],
    occurrences: usize,
    native: &Path,
    pin: &str,
    out: &Path,
    verify_source: &impl Fn() -> Result<()>,
) -> Result<Value> {
    if !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "explicit fresh material output and pinned native required",
        ));
    }
    let p = prepare(cp, members, raw)?;
    verify_source()?;
    let rev = cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("material base revision"))?;
    fs::create_dir(out).map_err(|_| bad("fresh material group directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("material canonical output"))?;
    write_new(&dir.join("request.json"), raw)?;
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, cp_raw)?;
    let batch = dir.join("material.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[p.command]}),
    )?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("material native carrier changed"));
    }
    let successor = dir.join("successor.checkpoint.json");
    let report = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 0)?;
    let after_raw = read_bounded(&successor, MAX_CP)?;
    let after: Value =
        serde_json::from_slice(&after_raw).map_err(|_| bad("material successor archive"))?;
    if report["ok"] != true
        || report["command_count"] != 1
        || report["base_revision"] != rev
        || after["revision"].as_u64() != rev.checked_add(1)
        || report["revision"] != after["revision"]
        || graph(&after)? != &p.expected
    {
        return Err(bad("native material group graph differs"));
    }
    super::super::component_refinement::verify_atomic_transition(cp, &after, &p.expected)?;
    verify_source()?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("material native carrier changed after edit"));
    }
    let result = json!({"schema":"tomoai.existing-palette-groups-result/1","state":"isolated_same_history_material_groups_verified","source_receipt_sha256":source_receipt,"source_checkpoint_sha256":digest(cp_raw),"source_revision":rev,"successor_revision":after["revision"],"successor_checkpoint_sha256":digest(&after_raw),"request_sha256":digest(raw),"assignments":p.selection,"changed_definition_members":p.changed,"world_occurrences_checked":occurrences,"geometry_unchanged":true,"protected_voids_unchanged":true,"material_table_unchanged":true,"unselected_rows_unchanged":true,"native_undo_steps":1,"single_undo":true,"appearance_improvement_verified":false,"new_full_document_generated":false,"project_write_authorized":false});
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}
pub(crate) fn replay_profile_groups(
    mut h: crate::reference_runner::component_split::VerifiedWorldProfile,
    prior: &Path,
) -> Result<crate::reference_runner::component_split::VerifiedWorldProfile> {
    if !prior.is_absolute() {
        return Err(bad("explicit prior material directory required"));
    }
    let dir = fs::canonicalize(prior).map_err(|_| bad("prior material directory"))?;
    let result_raw = h.pin_local(&dir.join("result.json"), 4 * 1024 * 1024, None)?;
    let stored: Value =
        serde_json::from_slice(&result_raw).map_err(|_| bad("prior material result"))?;
    if stored["schema"] != "tomoai.existing-palette-groups-result/1"
        || stored["state"] != "isolated_same_history_material_groups_verified"
        || stored["source_receipt_sha256"] != h.receipt_sha256
        || stored["source_checkpoint_sha256"] != h.checkpoint_sha256
        || stored["source_revision"] != h.current_cp["revision"]
    {
        return Err(bad("prior material source head differs"));
    }
    let raw = h.pin_local(
        &dir.join("request.json"),
        32768,
        Some(str_key(&stored, "request_sha256")?),
    )?;
    let cp_sha = h.checkpoint_sha256.clone();
    let frozen = h.pin_local(&dir.join("source.checkpoint.json"), MAX_CP, Some(&cp_sha))?;
    if frozen != h.current_cp_raw {
        return Err(bad("prior material frozen source differs"));
    }
    let p = prepare(&h.current_cp, rows(&h.controls["members"])?, &raw)?;
    let rev = h.current_cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("prior material revision"))?;
    let batch: Value = serde_json::from_slice(&h.pin_local(
        &dir.join("material.batch.json"),
        4 * 1024 * 1024,
        None,
    )?)
    .map_err(|_| bad("prior material batch"))?;
    if batch
        != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[p.command]})
    {
        return Err(bad("prior material batch differs"));
    }
    let carrier: Value =
        serde_json::from_slice(&h.pin_local(&dir.join("stage-000.stdout.json"), 65536, None)?)
            .map_err(|_| bad("prior material carrier receipt"))?;
    let after_raw = h.pin_local(
        &dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(str_key(&stored, "successor_checkpoint_sha256")?),
    )?;
    let after: Value =
        serde_json::from_slice(&after_raw).map_err(|_| bad("prior material successor"))?;
    if carrier["ok"] != true
        || carrier["base_revision"] != rev
        || carrier["command_count"] != 1
        || carrier["revision"] != after["revision"]
        || after["revision"].as_u64() != rev.checked_add(1)
        || graph(&after)? != &p.expected
    {
        return Err(bad("prior material successor graph differs"));
    }
    super::super::component_refinement::verify_atomic_transition(
        &h.current_cp,
        &after,
        &p.expected,
    )?;
    let after_sha = digest(&after_raw);
    let expected = json!({"schema":"tomoai.existing-palette-groups-result/1","state":"isolated_same_history_material_groups_verified","source_receipt_sha256":h.receipt_sha256,"source_checkpoint_sha256":h.checkpoint_sha256,"source_revision":rev,"successor_revision":after["revision"],"successor_checkpoint_sha256":after_sha,"request_sha256":digest(&raw),"assignments":p.selection,"changed_definition_members":p.changed,"world_occurrences_checked":h.controls["world_occurrences_checked"],"geometry_unchanged":true,"protected_voids_unchanged":true,"material_table_unchanged":true,"unselected_rows_unchanged":true,"native_undo_steps":1,"single_undo":true,"appearance_improvement_verified":false,"new_full_document_generated":false,"project_write_authorized":false});
    if expected != stored {
        return Err(bad("prior material terminal receipt differs"));
    }
    h.verify_pins()?;
    h.current_cp = after;
    h.current_cp_raw = after_raw;
    h.receipt_sha256 = digest(&result_raw);
    h.checkpoint_sha256 = after_sha;
    h.controls["source_receipt_sha256"] = json!(h.receipt_sha256);
    h.controls["checkpoint_sha256"] = json!(h.checkpoint_sha256);
    h.controls["revision"] = h.current_cp["revision"].clone();
    Ok(h)
}

pub(crate) fn run_profile_groups(
    raw: &[u8],
    h: crate::reference_runner::component_split::VerifiedWorldProfile,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed {
        return Err(bad("explicit isolated palette edit required"));
    }
    let n = h.controls["world_occurrences_checked"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("current profile occurrence count"))?;
    execute(
        &h.current_cp,
        &h.current_cp_raw,
        &h.receipt_sha256,
        raw,
        rows(&h.controls["members"])?,
        n,
        native,
        pin,
        out,
        &|| h.verify_pins(),
    )
}
/// Existing verified flat isolated source. Same native property transaction.
pub fn run_flat_groups(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    receipt: &str,
    checkpoint: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed {
        return Err(bad("explicit isolated palette edit required"));
    }
    let h = load_chain(draft, previous)?;
    if h.receipt_sha != receipt || h.cp_sha != checkpoint {
        return Err(bad("displayed material head changed"));
    }
    execute(
        &h.cp,
        &h.cp_raw,
        &h.receipt_sha,
        raw,
        &h.controls,
        h.placed,
        native,
        pin,
        out,
        &|| verify_all_pins(&h.pins),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let part = |key: &str, role: &str, origin: Mm, size: Mm, mat: &str| json!({"key":key,"role":role,"rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"material":mat,"basis":"explicit_concept_assumption","photo_region_note":"generic material grouping"});
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"material-screen","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,180,170]},{"key":"blue","rgb":[105,155,205]},{"key":"white","rgb":[230,225,215]}],"prototypes":[{"key":"lower","extent_mm":[3000,500,2500],"parts":[part("frame-a","facade_frame",[0,0,0],[250,500,2500],"stone"),part("frame-b","facade_frame",[2750,0,0],[250,500,2500],"stone"),part("glass","glazing",[500,0,0],[2000,125,2500],"blue")],"protected_voids":[{"origin_mm":[500,125,0],"size_mm":[2000,375,2500]}]},{"key":"upper","extent_mm":[3000,500,2500],"parts":[part("glass","glazing",[500,0,0],[2000,125,2500],"blue"),part("frame","facade_frame",[0,0,0],[250,500,2500],"white")],"protected_voids":[]}],"instances":[{"key":"lower-a","prototype":"lower","group":"base","origin_mm":[0,0,0]},{"key":"lower-b","prototype":"lower","group":"middle","origin_mm":[0,0,3000]},{"key":"upper-a","prototype":"upper","group":"top","origin_mm":[0,0,6000]}]})
    }
    #[test]
    #[ignore = "actual pinned native generic material group source and fresh output"]
    fn actual_existing_palette_groups_one_native_history() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_MATERIAL_GROUP_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&fixture()).unwrap();
        let plan = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&plan).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::component_refinement::run_accepted_layout(
            &raw, &plan, &binding, &native, &pin, &draft,
        )
        .unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let controls = public_controls(&h.cp, &h.controls).unwrap();
        let groups = rows(&controls["groups"]).unwrap();
        assert!(groups.iter().any(|g| g["prototype"] == "lower"
            && g["role"] == "facade_frame"
            && g["member_count"] == 2));
        let request = json!({"type":"refine_material_groups","assignments":[{"targets":[{"prototype":"lower","role":"facade_frame","from_material":"stone"}],"to_material":"white"},{"targets":[{"prototype":"upper","role":"glazing","from_material":"blue"}],"to_material":"stone"}]});
        let mut invalid = request.clone();
        invalid["assignments"][0]["to_material"] = json!("invented");
        let invalid_dir = root.join("invalid");
        assert!(run_flat_groups(
            &encode(&invalid).unwrap(),
            &draft,
            &[],
            &h.receipt_sha,
            &h.cp_sha,
            &native,
            &pin,
            &invalid_dir,
            true
        )
        .is_err());
        assert!(!invalid_dir.exists());
        let out = root.join("edited");
        let r = run_flat_groups(
            &encode(&request).unwrap(),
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
        assert_eq!(r["changed_definition_members"], 3);
        assert_eq!(r["world_occurrences_checked"], 8);
        assert_eq!(r["native_undo_steps"], 1);
        assert_eq!(r["geometry_unchanged"], true);
        assert_eq!(r["material_table_unchanged"], true);
        let after: Value =
            serde_json::from_slice(&fs::read(out.join("successor.checkpoint.json")).unwrap())
                .unwrap();
        let before = graph(&h.cp).unwrap();
        let after_graph = graph(&after).unwrap();
        assert_eq!(after_graph["materials"], before["materials"]);
        assert_eq!(after_graph["instances"], before["instances"]);
        assert_eq!(after_graph["definitions"], before["definitions"]);
        assert_eq!(after_graph["groups"], before["groups"]);
        for (a, b) in rows(&before["objects"])
            .unwrap()
            .iter()
            .zip(rows(&after_graph["objects"]).unwrap())
        {
            assert_eq!(a["geometry"], b["geometry"]);
        }
        let history = root.join("history-proof");
        fs::create_dir(&history).unwrap();
        let ub = history.join("undo.batch.json");
        let uc = history.join("undo.checkpoint.json");
        json_new(&ub,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":after["revision"],"commands":[{"type":"undo"}]})).unwrap();
        assert_eq!(
            execute_stage(
                &native,
                &history,
                &ub,
                Some(&out.join("successor.checkpoint.json")),
                &uc,
                0
            )
            .unwrap()["ok"],
            true
        );
        let u: Value = serde_json::from_slice(&fs::read(&uc).unwrap()).unwrap();
        assert_eq!(graph(&u).unwrap(), before);
        let rb = history.join("redo.batch.json");
        let rc = history.join("redo.checkpoint.json");
        json_new(&rb,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":u["revision"],"commands":[{"type":"redo"}]})).unwrap();
        assert_eq!(
            execute_stage(&native, &history, &rb, Some(&uc), &rc, 1).unwrap()["ok"],
            true
        );
        let rr: Value = serde_json::from_slice(&fs::read(&rc).unwrap()).unwrap();
        assert_eq!(graph(&rr).unwrap(), after_graph);
        assert_eq!(
            fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
            h.cp_raw
        );
    }
    #[test]
    #[ignore = "actual native generic recovered profile, existing palette edit and cold replay"]
    fn actual_recovered_profile_material_groups_cold() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_MATERIAL_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let part = |key: &str, role: &str, o: Mm, s: Mm, material: &str| json!({"key":key,"role":role,"rect":{"origin_mm":o,"size_mm":s},"material":material,"basis":"explicit_concept_assumption","photo_region_note":"Generic nominal tier fixture, not measured.","repeats":[]});
        let tier = |key: &str| json!({"key":key,"extent_mm":[4000,3000,4000],"parts":[part("deck","floor",[0,0,0],[4000,3000,240],"stone"),part("col","pilotis",[0,0,240],[240,240,3760],"stone"),part("glass","glazing",[240,0,240],[3520,240,3760],"blue")],"protected_voids":[{"origin_mm":[240,240,240],"size_mm":[3520,2520,3760]}]});
        let fixture = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"palette-profile","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,180,170]},{"key":"blue","rgb":[105,155,205]}],"prototypes":[tier("tier"),tier("upper"),{"key":"other","extent_mm":[1000,1000,1000],"parts":[part("body","wall",[0,0,0],[1000,1000,1000],"stone")],"protected_voids":[]}],"instances":[{"key":"tier-a","prototype":"tier","group":"tier-group","origin_mm":[0,0,0]},{"key":"other-a","prototype":"other","group":"other-group","origin_mm":[6000,0,0]},{"key":"tier-b","prototype":"upper","group":"upper-group","origin_mm":[0,0,4000]}]});
        let raw = encode(&fixture).unwrap();
        let plan = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&plan).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::component_refinement::run_accepted_layout(
            &raw, &plan, &binding, &native, &pin, &draft,
        )
        .unwrap();
        let old = load_chain(&draft, &[]).unwrap();
        let req=encode(&json!({"schema":"tomoai.component-tier-world-profile/1","receipt_sha256":old.receipt_sha,"checkpoint_sha256":old.cp_sha,"revision":old.cp["revision"],"instances":["tier-a","tier-b"],"stations":[{"z_mm":0,"origin_xy_mm":[0,0],"size_xy_mm":[4000,3000]},{"z_mm":4000,"origin_xy_mm":[0,0],"size_xy_mm":[4000,3000]},{"z_mm":8000,"origin_xy_mm":[250,125],"size_xy_mm":[3500,2750]}],"deform_owned_voids":true,"selected_nominal_concept_reconstruction":true})).unwrap();
        let direct = root.join("direct-profile");
        super::super::run_chain_local(&req, &draft, &[], &native, &pin, &direct, true).unwrap();
        let retained = root.join("retained");
        fs::create_dir(&retained).unwrap();
        fs::create_dir(retained.join("seed-00")).unwrap();
        let original_req = fs::read(direct.join("request.json")).unwrap();
        assert_eq!(req, original_req);
        write_new(&retained.join("request.json"), &req).unwrap();
        let mut seed_files = Vec::new();
        for file in [
            "nominal-000.batch.json",
            "nominal-000.checkpoint.json",
            "stage-000.stdout.json",
            "master.checkpoint.json",
        ] {
            let rel = format!("seed-00/{file}");
            let bytes = read_bounded(&direct.join(&rel), MAX_CP).unwrap();
            write_new(&retained.join(&rel), &bytes).unwrap();
            seed_files.push(json!({"path":rel,"sha256":digest(&bytes)}));
        }
        let manifest=encode(&json!({"schema":"tomoai.world-profile-seed-recovery/1","request_sha256":digest(&req),"seed_files":seed_files})).unwrap();
        let recovered = root.join("recovered");
        super::super::recover_world_profile(
            &draft,
            &[],
            &retained,
            &manifest,
            &digest(&manifest),
            &native,
            &pin,
            &recovered,
            true,
        )
        .unwrap();
        let h = super::super::load_world_profile_successor(
            &draft,
            &[],
            &retained,
            &recovered,
            &manifest,
            &digest(&manifest),
        )
        .unwrap();
        let cp_before = h.current_cp_raw.clone();
        let controls = profile_controls(&h).unwrap();
        assert_eq!(controls["palette"].as_array().unwrap().len(), 2);
        assert!(rows(&controls["groups"])
            .unwrap()
            .iter()
            .any(|g| g["prototype"] == "upper"
                && g["role"] == "glazing"
                && g["from_material"] == "blue"));
        let chosen=encode(&json!({"type":"refine_material_groups","assignments":[{"targets":[{"prototype":"upper","role":"glazing","from_material":"blue"}],"to_material":"stone"}]})).unwrap();
        let out = root.join("edited");
        let r = run_profile_groups(&chosen, h, &native, &pin, &out, true).unwrap();
        assert_eq!(r["world_occurrences_checked"], 7);
        assert_eq!(r["changed_definition_members"], 1);
        let before = super::super::load_world_profile_successor(
            &draft,
            &[],
            &retained,
            &recovered,
            &manifest,
            &digest(&manifest),
        )
        .unwrap();
        let cold = replay_profile_groups(before, &out).unwrap();
        assert_eq!(
            cold.current_cp_raw,
            fs::read(out.join("successor.checkpoint.json")).unwrap()
        );
        assert_eq!(cold.current_cp["revision"], r["successor_revision"]);
        assert_eq!(cold.protected_voids.len(), 2);
        let fresh = profile_controls(&cold).unwrap();
        assert!(rows(&fresh["groups"])
            .unwrap()
            .iter()
            .any(|g| g["prototype"] == "upper"
                && g["role"] == "glazing"
                && g["from_material"] == "stone"));
        assert!(replay_profile_groups(cold, &out).is_err());
        assert_eq!(
            fs::read(recovered.join("successor.checkpoint.json")).unwrap(),
            cp_before
        );
        assert_eq!(
            fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
            old.cp_raw
        );
    }
}
