//! Explicit additive selected-profile through-core deck/shaft/portal edit.
//! Source preimage partitions are integer exact; all material and private
//! air use the same native station map, never a mesh or a world AABB.
use super::super::super::{
    facade_pattern,
    storey_core_revision::{connected, disjoint, envelope, from_bounds, Cell},
};
use super::*;
use crate::raw_rect_loft::ConceptInterference;
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Air {
    origin_mm: Mm,
    size_mm: Mm,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    part: String,
    parts: Vec<Part>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RequestProfile {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    prototype: String,
    instance: String,
    basis: String,
    scope: String,
    allow_additive_material: bool,
    targets: Vec<Target>,
    shaft: Air,
    portal: Air,
}
#[derive(Clone)]
struct Child {
    object: String,
    name: String,
    source_part: String,
    cell: Cell,
}
struct PlannedTarget {
    control: Value,
    old: Cell,
    cells: Vec<(Part, Cell)>,
    children: Vec<Child>,
}
struct StoreyPlan {
    targets: Vec<PlannedTarget>,
    seed: Prepared,
    air: Vec<(String, Cell)>,
    shaft: Cell,
    portal: Cell,
    station_breaks: Vec<i64>,
}
fn box_cell(lo: Mm, size: Mm) -> Result<Cell> {
    from_bounds((lo, add(lo, size)?))
}
fn preimage(row: &Value) -> Result<Cell> {
    from_bounds((
        mm(&row["source_world_nominal_bounds_mm"]["min_mm"])?,
        mm(&row["source_world_nominal_bounds_mm"]["max_mm"])?,
    ))
}
fn through_core(
    floors: &[Cell; 2],
    core: Cell,
    new_floors: &[Cell],
    new_core: &[Cell],
    shaft: Cell,
    portal: Cell,
) -> Result<()> {
    let deck = envelope(floors)?;
    if floors
        .iter()
        .any(|f| f.lo[2] != deck.lo[2] || f.hi[2] != deck.hi[2])
        || !disjoint(floors)
        || core.lo[2] > deck.lo[2]
        || core.hi[2] <= deck.hi[2]
        || (0..2).any(|k| {
            core.lo[k] < deck.lo[k]
                || core.hi[k] > deck.hi[k]
                || shaft.lo[k] <= core.lo[k]
                || shaft.hi[k] >= core.hi[k]
        })
        || shaft.lo[2] != core.lo[2]
        || shaft.hi[2] != core.hi[2]
        || !core.contains(portal)
        || portal.lo[2] != deck.hi[2]
        || portal.hi[2] >= core.hi[2]
        || !shaft.face(portal)
        || shaft.intersection(portal).is_some()
    {
        return Err(bad(
            "through-core shaft, selected deck and floor-level portal relation differs",
        ));
    }
    if !(0..2).any(|k| {
        portal.lo[k] == core.lo[k] && portal.hi[k] == shaft.lo[k]
            || portal.hi[k] == core.hi[k] && portal.lo[k] == shaft.hi[k]
    }) {
        return Err(bad(
            "profile portal must cross actual core exterior to shaft",
        ));
    }
    if new_floors.is_empty()
        || !disjoint(new_floors)
        || !connected(new_floors)
        || new_floors.iter().any(|p| {
            !deck.contains(*p)
                || p.lo[2] != deck.lo[2]
                || p.hi[2] != deck.hi[2]
                || p.intersection(shaft).is_some()
        })
        || new_floors.iter().map(|c| c.area()).sum::<i128>() != deck.area() - shaft.area()
    {
        return Err(bad(
            "profile deck must form complete connected rectangle minus shaft at selected Z",
        ));
    }
    let old_core_at_deck = core
        .intersection(deck)
        .ok_or_else(|| bad("profile core must cross selected deck"))?;
    let shaft_at_deck = shaft
        .intersection(deck)
        .ok_or_else(|| bad("shaft must cross selected deck"))?;
    let deck_replaces_core = old_core_at_deck.volume() - shaft_at_deck.volume();
    if new_core.is_empty()
        || !disjoint(new_core)
        || new_core.iter().any(|p| {
            !core.contains(*p)
                || p.intersection(shaft).is_some()
                || p.intersection(portal).is_some()
                || new_floors.iter().any(|f| p.intersection(*f).is_some())
        })
        || new_core.iter().map(|c| c.volume()).sum::<i128>()
            != core.volume() - shaft.volume() - portal.volume() - deck_replaces_core
    {
        return Err(bad("profile core partition must exactly preserve old material outside shaft, portal and selected deck replacement"));
    }
    Ok(())
}
fn subdivide(cell: Cell, breaks: &[i64]) -> Result<Vec<Cell>> {
    let stations = breaks
        .iter()
        .copied()
        .filter(|z| cell.lo[2] <= *z && *z <= cell.hi[2])
        .collect::<Vec<_>>();
    if stations.first() != Some(&cell.lo[2]) || stations.last() != Some(&cell.hi[2]) {
        return Err(bad("profile common station cell endpoints missing"));
    }
    stations
        .windows(2)
        .map(|w| {
            from_bounds((
                [cell.lo[0], cell.lo[1], w[0]],
                [cell.hi[0], cell.hi[1], w[1]],
            ))
        })
        .collect()
}
fn prepare_storey(h: &VerifiedWorldProfile, r: &RequestProfile) -> Result<StoreyPlan> {
    if r.schema != "tomoai.profile-storey-core-revision/1"
        || r.receipt_sha256 != h.receipt_sha256
        || r.checkpoint_sha256 != h.checkpoint_sha256
        || h.current_cp["revision"] != r.revision
        || r.basis != "explicit_adjustable_concept"
        || r.scope != "selected_unique_profiled_definition"
        || !r.allow_additive_material
        || r.targets.len() != 3
    {
        return Err(bad(
            "explicit current profiled through-core additive concept required",
        ));
    }
    let g = graph(&h.current_cp)?;
    let mut targets = Vec::new();
    let mut selected = BTreeSet::new();
    let mut shared = None::<Value>;
    for t in &r.targets {
        if !selected.insert(t.part.clone()) || !(2..=16).contains(&t.parts.len()) {
            return Err(bad("three distinct profile storey targets required"));
        }
        let mut candidates = rows(&h.controls["members"])?.iter().filter(|m| {
            m["prototype"] == r.prototype
                && m["instance"] == r.instance
                && m["part"] == t.part
                && m["storey_partitioned"] != true
        });
        let c = candidates
            .next()
            .ok_or_else(|| bad("profile storey member missing"))?;
        if candidates.next().is_some() {
            return Err(bad("ambiguous profile storey member"));
        }
        let identity = json!({"root":c["root_id"],"definition":c["definition_id"],"root_translation_m":c["root_translation_m"],"sections":c["profile_station_mapping"]});
        if shared.as_ref().is_some_and(|x| x != &identity) {
            return Err(bad("selected storey members must share actual unique profile definition and station map"));
        }
        shared = Some(identity);
        let o = unique(&g["objects"], "id", str_key(c, "object_id")?)?;
        if o["owner"]["id"] != c["definition_id"] || body(o)?["id"] != c["body_id"] {
            return Err(bad("profile storey native ownership differs"));
        }
        let old = preimage(c)?;
        let mut nameset = BTreeSet::new();
        let mut cells = Vec::new();
        for part in &t.parts {
            if !names(&part.key) || !nameset.insert(part.key.clone()) {
                return Err(bad("profile replacement key collision"));
            }
            cells.push((
                part.clone(),
                box_cell(add(old.lo, part.origin_mm)?, part.size_mm)?,
            ));
        }
        targets.push(PlannedTarget {
            control: c.clone(),
            old,
            cells,
            children: Vec::new(),
        });
    }
    let floor = targets
        .iter()
        .filter(|t| t.control["role"] == "floor")
        .collect::<Vec<_>>();
    let core = targets
        .iter()
        .filter(|t| t.control["role"] == "core")
        .collect::<Vec<_>>();
    if floor.len() != 2 || core.len() != 1 {
        return Err(bad(
            "select two existing floor panels and one through-storey core",
        ));
    }
    let core = core[0];
    let shaft = box_cell(add(core.old.lo, r.shaft.origin_mm)?, r.shaft.size_mm)?;
    let portal = box_cell(add(core.old.lo, r.portal.origin_mm)?, r.portal.size_mm)?;
    let new_floor = floor
        .iter()
        .flat_map(|t| t.cells.iter().map(|(_, c)| *c))
        .collect::<Vec<_>>();
    let new_core = core.cells.iter().map(|(_, c)| *c).collect::<Vec<_>>();
    through_core(
        &[floor[0].old, floor[1].old],
        core.old,
        &new_floor,
        &new_core,
        shaft,
        portal,
    )?;
    let breaks = targets
        .iter()
        .flat_map(|t| t.cells.iter().flat_map(|(_, c)| [c.lo[2], c.hi[2]]))
        .chain([shaft.lo[2], shaft.hi[2], portal.lo[2], portal.hi[2]])
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let s = shared.ok_or_else(|| bad("profile storey identity"))?;
    let root = str_key(&s, "root")?.to_owned();
    let definition = str_key(&s, "definition")?.to_owned();
    let root_translation: [f64; 3] = serde_json::from_value(s["root_translation_m"].clone())
        .map_err(|_| bad("profile root translation"))?;
    let sections: Sections = serde_json::from_value(s["sections"].clone())
        .map_err(|_| bad("profile station mapping"))?;
    sections.validate()?;
    let def = unique(&g["definitions"], "id", &definition)?;
    if rows(&g["instances"])?
        .iter()
        .filter(|i| i["definition"] == definition)
        .count()
        != 1
        || unique(&g["instances"], "id", &root)?["definition"] != definition
    {
        return Err(bad("profile storey unique direct root differs"));
    }
    let mut seeds = Vec::new();
    let mut all_ids = BTreeSet::new();
    for t in &mut targets {
        let source = str_key(&t.control, "object_id")?;
        if !rows(&def["members"])?.iter().any(|m| m == source) {
            return Err(bad("profile storey membership missing"));
        }
        let mut labels = BTreeSet::new();
        for (j, (part, cell)) in t.cells.iter().enumerate() {
            let split = subdivide(*cell, &breaks)?;
            let n = split.len();
            for (k, c) in split.into_iter().enumerate() {
                let name = if n == 1 {
                    part.key.clone()
                } else {
                    format!("{}-s{:02}-{:02}", &part.key[..part.key.len().min(8)], j, k)
                };
                if !names(&name) || !labels.insert(name.clone()) {
                    return Err(bad("profile shared station part key collision"));
                }
                let recipe = Part {
                    key: name.clone(),
                    origin_mm: diff(c.lo, t.old.lo),
                    size_mm: diff(c.hi, c.lo),
                };
                let object = fresh(&h.checkpoint_sha256, source, &recipe)?;
                if rows(&h.current_cp["allocated_document"])?
                    .iter()
                    .any(|v| v == &object)
                    || !all_ids.insert(object.clone())
                {
                    return Err(bad("profile storey fresh identity collision"));
                }
                t.children.push(Child {
                    object: object.clone(),
                    name,
                    source_part: part.key.clone(),
                    cell: c,
                });
                seeds.push(Seed {
                    id: format!("replace-{object}"),
                    object: Some(object),
                    lo: c.lo,
                    hi: c.hi,
                });
            }
        }
        if t.children.len() > 64 {
            return Err(bad(
                "profile storey selected member exceeds bounded native replacement limit",
            ));
        }
    }
    let mut air = Vec::new();
    for (kind, c) in [("shaft", shaft), ("portal", portal)] {
        for (i, c) in subdivide(c, &breaks)?.into_iter().enumerate() {
            let id = format!("profile-private-{kind}-{i:02}");
            seeds.push(Seed {
                id: id.clone(),
                object: None,
                lo: c.lo,
                hi: c.hi,
            });
            air.push((id, c));
        }
    }
    if seeds.len() > 256 {
        return Err(bad("profile storey shared station seed budget"));
    }
    let seed = Prepared {
        root,
        definition,
        sections,
        seeds,
        old_error_upper: 0.,
        root_translation,
        root_nominal_error_upper: 0.,
    };
    Ok(StoreyPlan {
        targets,
        seed,
        air,
        shaft,
        portal,
        station_breaks: breaks,
    })
}
fn verify_air(
    h: &VerifiedWorldProfile,
    g: &Value,
    plan: &StoreyPlan,
    new_ids: &BTreeSet<String>,
    air: &[RawLoft],
) -> Result<Value> {
    let mut world = Vec::new();
    let mut used = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for i in rows(&g["instances"])? {
        let root = tx(i)?;
        let root_id = str_key(i, "id")?;
        let def = unique(&g["definitions"], "id", str_key(i, "definition")?)?;
        for m in rows(&def["members"])? {
            let id = m.as_str().ok_or_else(|| bad("profile world member"))?;
            let o = unique(&g["objects"], "id", id)?;
            if o["owner"]["id"] != def["id"] || !seen.insert((root_id, id)) {
                return Err(bad("profile storey world ownership"));
            }
            used.insert(id);
            world.push((new_ids.contains(id), from_native_archive(&body(o)?, root)?));
        }
    }
    let expected = h.controls["world_occurrences_checked"]
        .as_u64()
        .ok_or_else(|| bad("current world count"))? as usize;
    if used.len() != rows(&g["objects"])?.len()
        || Some(world.len())
            != expected
                .checked_sub(3)
                .and_then(|n| n.checked_add(new_ids.len()))
        || world.iter().filter(|x| x.0).count() != new_ids.len()
        || world.len() > 2048
    {
        return Err(bad("profile storey full actual world coverage differs"));
    }
    let mut pair_count = 0usize;
    let mut contacts = 0usize;
    let mut upper = 0f64;
    // Visit only changed-vs-current pairs; do not scan all untouched pairs.
    for (i, a) in world.iter().enumerate().filter(|(_, a)| a.0) {
        for (j, b) in world.iter().enumerate() {
            if i == j || (b.0 && j > i) {
                continue;
            }
            pair_count += 1;
            match a.1.concept_interference(&b.1) {
                ConceptInterference::Disjoint => {}
                ConceptInterference::NumericalContact { thickness_upper_mm } => {
                    contacts += 1;
                    upper = upper.max(thickness_upper_mm);
                }
                ConceptInterference::Penetration => {
                    return Err(bad("profile storey actual material penetration"))
                }
            }
        }
    }
    let mut air_pairs = 0usize;
    for v in h.protected_voids.iter().chain(air.iter()) {
        for (_, b) in &world {
            air_pairs += 1;
            if v.overlaps(b) {
                return Err(bad(
                    "profile storey actual material intrudes old or new protected air",
                ));
            }
        }
    }
    Ok(
        json!({"actual_world_occurrences":world.len(),"changed_material_pairs_checked":pair_count,"raw_material_numerical_contact_count":contacts,"max_material_contact_thickness_mm_upper_bound":upper,"concept_contact_threshold_mm":0.000001,"strict_zero_raw_changed_material_overlap":contacts==0,"strict_protected_air":true,"protected_air_pairs_checked":air_pairs,"old_protected_void_count":h.protected_voids.len(),"new_air_interval_count":air.len(),"connected_nominal_deck_verified":true,"through_core_partition_verified":true,"shared_station_z_breaks_mm":plan.station_breaks,"physical_circulation_verified":false,"structural_verified":false}),
    )
}
pub(crate) fn run_profile_storey_verified(
    raw: &[u8],
    h: &VerifiedWorldProfile,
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
        return Err(bad("explicit isolated pinned profile-storey edit required"));
    }
    let r: RequestProfile = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("profile storey request JSON"))?,
    )
    .map_err(|_| bad("profile storey typed request"))?;
    let p = prepare_storey(h, &r)?;
    h.verify_pins()?;
    fs::create_dir(out).map_err(|_| bad("fresh profile storey output"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("profile storey output path"))?;
    write_new(&dir.join("request.json"), raw)?;
    let (archives, seed_receipt) = seed_report(&p.seed, native, pin, &dir.join("seed"))?;
    let proved = prove_storey(h, &p, &archives)?;
    h.verify_pins()?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("profile storey native changed"));
    }
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &h.current_cp_raw)?;
    let batch = dir.join("atomic.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[proved.command]}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    let report = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 1)?;
    let bytes = read_bounded(&successor, MAX_CP)?;
    let cp: Value =
        serde_json::from_slice(&bytes).map_err(|_| bad("profile storey successor checkpoint"))?;
    if report["ok"] != true || report["base_revision"] != r.revision || report["command_count"] != 1
    {
        return Err(bad("profile storey native atomic receipt"));
    }
    facade_pattern::verify_batch_successor(&h.current_cp, &proved.expected, &proved.ids, &cp)?;
    if verify_air(h, graph(&cp)?, &p, &proved.ids, &proved.air)? != proved.proof {
        return Err(bad("profile storey successor raw proof differs"));
    }
    h.verify_pins()?;
    let result = storey_receipt(
        h,
        &r,
        &p,
        &proved,
        &seed_receipt,
        &cp,
        &bytes,
        true,
        Some(&digest(raw)),
    );
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}

struct ProvedStorey {
    expected: Value,
    command: Value,
    ids: BTreeSet<String>,
    relation: Vec<Value>,
    proof: Value,
    endpoint_upper: f64,
    air: Vec<RawLoft>,
    air_rows: Vec<Value>,
}
fn prove_storey(
    h: &VerifiedWorldProfile,
    p: &StoreyPlan,
    archives: &BTreeMap<String, String>,
) -> Result<ProvedStorey> {
    let mut endpoint_upper = 0f64;
    let mut air = Vec::new();
    for s in &p.seed.seeds {
        let a = archives
            .get(&s.id)
            .ok_or_else(|| bad("profile storey native seed absent"))?;
        let b: Value = serde_json::from_str(a).map_err(|_| bad("profile storey seed archive"))?;
        if b["id"] != s.id {
            return Err(bad("profile storey seed identity"));
        }
        endpoint_upper = endpoint_upper.max(endpoint_error(&p.seed, s, &b)?);
        if s.object.is_none() {
            air.push(from_native_archive(&b, p.seed.root_translation)?);
        }
    }
    let g = graph(&h.current_cp)?;
    let mut expected = g.clone();
    let mut edits = Vec::new();
    let mut ids = BTreeSet::new();
    let mut relation = Vec::new();
    for t in &p.targets {
        let source = str_key(&t.control, "object_id")?;
        let old = unique(&g["objects"], "id", source)?;
        let mut replacements = Vec::new();
        let mut new_rows = Vec::new();
        let mut target_ids = Vec::new();
        for c in &t.children {
            let bid = format!("replace-{}", c.object);
            let text = archives
                .get(&bid)
                .ok_or_else(|| bad("profile storey changed seed missing"))?;
            let entity = json!({"kind":"body","archive":text});
            replacements.push(json!({"new_object":c.object,"name":c.name,"replacement":entity}));
            let mut row = old.clone();
            row["id"] = json!(c.object);
            row["name"] = json!(c.name);
            row["geometry"]["entity"] = entity;
            new_rows.push(row);
            ids.insert(c.object.clone());
            target_ids.push(c.object.clone());
            relation.push(json!({"source_part":c.source_part,"new_part":c.name,"source_member":t.control["part"],"object":c.object,"source_world_preimage_bounds_mm":{"min_mm":c.cell.lo,"max_mm":c.cell.hi}}));
        }
        facade_pattern::merge_replacement_rows(
            &mut expected,
            source,
            &p.seed.definition,
            &target_ids,
            new_rows,
        )?;
        edits.push(json!({"definition":p.seed.definition,"source_object":source,"expected_entity":t.control["body_id"],"replacements":replacements}));
    }
    let proof = verify_air(h, &expected, p, &ids, &air)?;
    let command = facade_pattern::atomic_command_rows(g, &edits)?;
    let air_rows=p.air.iter().map(|(id,c)|json!({"private_witness":id,"source_world_preimage_bounds_mm":{"min_mm":c.lo,"max_mm":c.hi},"archive_sha256":digest(archives[id].as_bytes())})).collect::<Vec<_>>();
    Ok(ProvedStorey {
        expected,
        command,
        ids,
        relation,
        proof,
        endpoint_upper,
        air,
        air_rows,
    })
}
fn storey_receipt(
    h: &VerifiedWorldProfile,
    r: &RequestProfile,
    p: &StoreyPlan,
    proved: &ProvedStorey,
    seed_receipt: &Value,
    cp: &Value,
    bytes: &[u8],
    continuation: bool,
    request_sha: Option<&str>,
) -> Value {
    let mut result = json!({"schema":"tomoai.profile-storey-core-revision-result/1","state":"isolated_same_history_profile_storey_core_verified","source_receipt_sha256":h.receipt_sha256,"source_checkpoint_sha256":h.checkpoint_sha256,"source_revision":r.revision,"successor_checkpoint_sha256":digest(&bytes),"successor_revision":cp["revision"],"world_occurrences_checked":proved.proof["actual_world_occurrences"],"new_material_explicitly_authorized":true,"new_material_relations":proved.relation,"raw_world_proof":proved.proof,"seed":seed_receipt,"native_parameter_endpoint_deviation_mm_upper_bound":proved.endpoint_upper,"new_protected_air_private_intervals":proved.air_rows,"source_preimage_shaft":{"min_mm":p.shaft.lo,"max_mm":p.shaft.hi},"source_preimage_portal":{"min_mm":p.portal.lo,"max_mm":p.portal.hi},"profile_station_mapping":p.seed.sections,"native_undo_steps":1,"single_undo":true,"all_unselected_native_rows_preserved":true,"profile_storey_continuation_supported":continuation,"project_write_authorized":false,"source_fidelity_verified":false,"structural_verified":false,"circulation_verified":false});

    if let Some(sha) = request_sha {
        result["request_sha256"] = json!(sha);
    }
    result
}

/// Cold continuation from a completed actual storey revision. Reuse the
/// real seed carrier and exact graph/air verifier, do not replay modeling.
pub(crate) fn replay_profile_storey_successor(
    mut h: VerifiedWorldProfile,
    prior: &Path,
) -> Result<VerifiedWorldProfile> {
    let dir = fs::canonicalize(prior).map_err(|_| bad("profile storey prior directory"))?;
    let result_raw = h.pin_local(&dir.join("result.json"), 4 * 1024 * 1024, None)?;
    let stored: Value = serde_json::from_slice(&result_raw)
        .map_err(|_| bad("profile storey prior receipt JSON"))?;
    if stored["schema"] != "tomoai.profile-storey-core-revision-result/1"
        || stored["state"] != "isolated_same_history_profile_storey_core_verified"
        || stored["source_checkpoint_sha256"] != h.checkpoint_sha256
        || stored["source_receipt_sha256"] != h.receipt_sha256
    {
        return Err(bad(
            "profile storey prior does not name current verified head",
        ));
    }
    let source = h.pin_local(
        &dir.join("source.checkpoint.json"),
        MAX_CP,
        Some(&h.checkpoint_sha256.clone()),
    )?;
    if source != h.current_cp_raw {
        return Err(bad("prior profile storey source differs"));
    }
    let raw = h.pin_local(
        &dir.join("request.json"),
        32768,
        stored["request_sha256"].as_str(),
    )?;
    let r: RequestProfile = serde_json::from_value(
        crate::request::strict_json_bounded(&raw, 32768)
            .map_err(|_| bad("prior profile storey request JSON"))?,
    )
    .map_err(|_| bad("prior typed profile storey request"))?;
    let p = prepare_storey(&h, &r)?;
    let seed_sha = str_key(&stored["seed"], "checkpoint_sha256")?.to_owned();
    let seed_dir = dir.join("seed");
    let (archives, seed_receipt) = nominal_recovery::replay_seed_set(&p.seed, |file, cap| {
        let pin = (file == "master.checkpoint.json").then_some(seed_sha.as_str());
        h.pin_local(&seed_dir.join(file), cap, pin)
    })?;
    if seed_receipt != stored["seed"] {
        return Err(bad("prior actual seed proof differs"));
    }
    let proved = prove_storey(&h, &p, &archives)?;
    let batch: Value = serde_json::from_slice(&h.pin_local(
        &dir.join("atomic.batch.json"),
        16 * 1024 * 1024,
        None,
    )?)
    .map_err(|_| bad("prior profile storey batch JSON"))?;
    if batch
        != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[proved.command]})
    {
        return Err(bad("prior profile storey native batch differs"));
    }
    let successor_sha = str_key(&stored, "successor_checkpoint_sha256")?.to_owned();
    let bytes = h.pin_local(
        &dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(&successor_sha),
    )?;
    let cp: Value = serde_json::from_slice(&bytes)
        .map_err(|_| bad("prior profile storey successor checkpoint"))?;
    let carrier: Value =
        serde_json::from_slice(&h.pin_local(&dir.join("stage-001.stdout.json"), 65536, None)?)
            .map_err(|_| bad("prior profile storey native receipt"))?;
    if carrier["ok"] != true
        || carrier["base_revision"] != r.revision
        || carrier["command_count"] != 1
        || carrier["revision"] != cp["revision"]
    {
        return Err(bad("prior profile storey native command receipt differs"));
    }
    facade_pattern::verify_batch_successor(&h.current_cp, &proved.expected, &proved.ids, &cp)?;
    if verify_air(&h, graph(&cp)?, &p, &proved.ids, &proved.air)? != proved.proof {
        return Err(bad("prior profile storey raw proof differs"));
    }
    let continuation = stored["profile_storey_continuation_supported"]
        .as_bool()
        .ok_or_else(|| bad("prior profile storey continuation declaration"))?;
    let raw_sha = digest(&raw);
    let request_sha = stored.get("request_sha256").map(|_| raw_sha.as_str());
    if storey_receipt(
        &h,
        &r,
        &p,
        &proved,
        &seed_receipt,
        &cp,
        &bytes,
        continuation,
        request_sha,
    ) != stored
    {
        return Err(bad("prior profile storey result receipt differs"));
    }
    let retired = p
        .targets
        .iter()
        .map(|t| str_key(&t.control, "object_id").map(str::to_owned))
        .collect::<Result<BTreeSet<_>>>()?;
    let mut members = rows(&h.controls["members"])?
        .iter()
        .filter(|m| {
            !m["object_id"]
                .as_str()
                .is_some_and(|id| retired.contains(id))
        })
        .cloned()
        .collect::<Vec<_>>();
    let g = graph(&cp)?;
    for t in &p.targets {
        for c in &t.children {
            let mut row = t.control.clone();
            let o = unique(&g["objects"], "id", &c.object)?;
            let b = body(o)?;
            let raw = str_key(&o["geometry"]["entity"], "archive")?;
            row["part"] = json!(format!("{}/{}", str_key(&t.control, "part")?, c.name));
            row["body_id"] = b["id"].clone();
            row["object_id"] = json!(c.object);
            row["source_world_nominal_bounds_mm"] = json!({"min_mm":c.cell.lo,"max_mm":c.cell.hi});
            row["raw_world_stations"] =
                VerifiedWorldProfile::profile_raw_stations(&b, p.seed.root_translation)?;
            row["native_archive_sha256"] = json!(digest(raw.as_bytes()));
            row["storey_partitioned"] = json!(true);
            members.push(row);
        }
    }
    h.protected_voids.extend(proved.air);
    if !h.controls.get("profile_raw_material_proof").is_some() {
        h.controls["profile_raw_material_proof"] = h.controls["raw_material_proof"].clone();
    }
    h.controls["raw_material_proof"] = proved.proof;
    h.controls["members"] = json!(members);
    h.controls["world_occurrences_checked"] = stored["world_occurrences_checked"].clone();
    h.controls["world_protected_void_count"] = json!(h.protected_voids.len());
    h.controls["revision"] = cp["revision"].clone();
    h.receipt_sha256 = digest(&result_raw);
    h.checkpoint_sha256 = successor_sha;
    h.controls["source_receipt_sha256"] = json!(h.receipt_sha256);
    h.controls["checkpoint_sha256"] = json!(h.checkpoint_sha256);
    h.current_cp = cp;
    h.current_cp_raw = bytes;
    h.verify_pins()?;
    Ok(h)
}
/// Model-visible candidates: two real original floor panels and an actual
/// through-storey core in one current unique profile definition. Source
/// parameter coordinates are exposed; UUIDs, paths, raw geometry and hashes
/// are not.
fn floor_axis(a: Cell, b: Cell) -> Option<usize> {
    (0..2).find(|&k| {
        let j = 1 - k;
        (a.hi[k] <= b.lo[k] || b.hi[k] <= a.lo[k])
            && a.lo[j] == b.lo[j]
            && a.hi[j] == b.hi[j]
            && a.lo[2] == b.lo[2]
            && a.hi[2] == b.hi[2]
    })
}
fn eligible_floor_pair(a: Cell, b: Cell, core: Cell) -> Result<Option<(usize, Cell)>> {
    let Some(axis) = floor_axis(a, b) else {
        return Ok(None);
    };
    let deck = envelope(&[a, b])?;
    if core.lo[2] > deck.lo[2]
        || core.hi[2] <= deck.hi[2]
        || (0..2).any(|k| core.lo[k] < deck.lo[k] || core.hi[k] > deck.hi[k])
    {
        return Ok(None);
    }
    Ok(Some((axis, deck)))
}
fn public_member(row: &Value, c: Cell) -> Value {
    json!({"part":row["part"],"origin_mm":c.lo,"size_mm":diff(c.hi,c.lo)})
}
pub(crate) fn profile_storey_agent_controls(h: &VerifiedWorldProfile) -> Result<Value> {
    let members = rows(&h.controls["members"])?;
    let mut groups = Vec::new();
    for core in members
        .iter()
        .filter(|m| m["role"] == "core" && m["storey_partitioned"] != true)
    {
        let co = preimage(core)?;
        let floors = members
            .iter()
            .filter(|m| {
                m["role"] == "floor"
                    && m["storey_partitioned"] != true
                    && m["instance"] == core["instance"]
                    && m["prototype"] == core["prototype"]
            })
            .collect::<Vec<_>>();
        let mut pairs = Vec::new();
        for (i, a) in floors.iter().enumerate() {
            let ac = preimage(a)?;
            for b in &floors[..i] {
                let bc = preimage(b)?;
                if let Some((axis, deck)) = eligible_floor_pair(ac, bc, co)? {
                    let (low, hi, lc, hc) = if ac.lo[axis] < bc.lo[axis] {
                        (*a, *b, ac, bc)
                    } else {
                        (*b, *a, bc, ac)
                    };
                    pairs.push(json!({"parts":[public_member(low,lc),public_member(hi,hc)],"deck_origin_mm":deck.lo,"deck_size_mm":diff(deck.hi,deck.lo)}));
                }
            }
        }
        if !pairs.is_empty() {
            groups.push(json!({"prototype":core["prototype"],"instance":core["instance"],"core":public_member(core,co),"floor_pairs":pairs}));
        }
    }
    let count = groups
        .iter()
        .map(|g| rows(&g["floor_pairs"]).map(|v| v.len()))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .sum::<usize>();
    let v = json!({"schema":"tomoai.profile-storey-controls/1","admitted":count>0,"floor_pair_count":count,"groups":groups,
         "coordinate_basis":"original_member_world_nominal_parameter_mm_before_existing_profile","scope":"selected_unique_profiled_definition_only_explicit_additive_concept"});
    if encode(&v)?.len() > 64 * 1024 {
        return Err(bad(
            "profile storey candidate frame exceeds bounded provider input",
        ));
    }
    Ok(v)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    #[serde(rename = "type")]
    kind: String,
    prototype: String,
    instance: String,
    floor_parts: [String; 2],
    core_part: String,
    shaft: ShaftChoice,
    portal: PortalChoice,
    allow_additive_material: Option<bool>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum ShaftChoice {
    Semantic(ShaftIntent),
    Legacy(Air),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShaftIntent {
    width_mm: u64,
    depth_mm: u64,
    center_x_mm: Option<i64>,
    center_y_mm: Option<i64>,
}
fn resolve_shaft(choice: ShaftChoice, core: Cell) -> Result<(Air, Cell)> {
    let air = match choice {
        ShaftChoice::Legacy(air) => air,
        ShaftChoice::Semantic(p) => {
            let mut lo = core.lo;
            let mut hi = core.hi;
            for (axis, (width, offset)) in [
                (p.width_mm, p.center_x_mm.unwrap_or(0)),
                (p.depth_mm, p.center_y_mm.unwrap_or(0)),
            ]
            .into_iter()
            .enumerate()
            {
                let width = i128::from(width);
                let center2 =
                    i128::from(core.lo[axis]) + i128::from(core.hi[axis]) + 2 * i128::from(offset);
                let lo2 = center2 - width;
                let hi2 = center2 + width;
                if width == 0 || lo2 % 2 != 0 || hi2 % 2 != 0 {
                    return Err(bad("shaft width/depth must be positive and center offsets yield integer-mm boundaries"));
                }
                if lo2 <= 2 * i128::from(core.lo[axis]) || hi2 >= 2 * i128::from(core.hi[axis]) {
                    return Err(bad("shaft clear width/depth and center offsets must fit strictly inside selected core"));
                }
                lo[axis] = i64::try_from(lo2 / 2).map_err(|_| bad("shaft boundary range"))?;
                hi[axis] = i64::try_from(hi2 / 2).map_err(|_| bad("shaft boundary range"))?;
            }
            let cell = from_bounds((lo, hi))?;
            Air {
                origin_mm: diff(cell.lo, core.lo),
                size_mm: diff(cell.hi, cell.lo),
            }
        }
    };
    let cell = box_cell(add(core.lo, air.origin_mm)?, air.size_mm)?;
    Ok((air, cell))
}
#[derive(Deserialize)]
#[serde(untagged)]
enum PortalChoice {
    Semantic(PortalIntent),
    Legacy(Air),
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PortalSide {
    NegativeX,
    PositiveX,
    NegativeY,
    PositiveY,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PortalIntent {
    side: PortalSide,
    width_mm: u64,
    height_mm: u64,
    center_mm: Option<i64>,
}
fn resolve_portal(
    choice: PortalChoice,
    core: Cell,
    deck: Cell,
    shaft: Cell,
) -> Result<(Air, Cell)> {
    let air = match choice {
        PortalChoice::Legacy(air) => air,
        PortalChoice::Semantic(p) => {
            let (axis, positive) = match p.side {
                PortalSide::NegativeX => (0, false),
                PortalSide::PositiveX => (0, true),
                PortalSide::NegativeY => (1, false),
                PortalSide::PositiveY => (1, true),
            };
            let j = 1 - axis;
            let width = i128::from(p.width_mm);
            let height = i128::from(p.height_mm);
            let twice_center = p
                .center_mm
                .map_or(i128::from(shaft.lo[j]) + i128::from(shaft.hi[j]), |c| {
                    2 * (i128::from(core.lo[j]) + i128::from(c))
                });
            let twice_lo = twice_center - width;
            let twice_hi = twice_center + width;
            // No grid snapping: even a half-mm jamb is not silently rounded.
            if width == 0 || height == 0 || twice_lo % 2 != 0 || twice_hi % 2 != 0 {
                return Err(bad(
                    "portal width/height must be positive and center/width yield integer-mm jambs",
                ));
            }
            let z_hi = i128::from(deck.hi[2]) + height;
            if twice_lo < 2 * i128::from(shaft.lo[j])
                || twice_hi > 2 * i128::from(shaft.hi[j])
                || z_hi >= i128::from(core.hi[2])
            {
                return Err(bad(
                    "portal clear width must fit the shaft face and height below the core top",
                ));
            }
            let mut lo = core.lo;
            let mut hi = core.hi;
            if positive {
                lo[axis] = shaft.hi[axis];
            } else {
                hi[axis] = shaft.lo[axis];
            }
            lo[j] = i64::try_from(twice_lo / 2).map_err(|_| bad("portal jamb range"))?;
            hi[j] = i64::try_from(twice_hi / 2).map_err(|_| bad("portal jamb range"))?;
            lo[2] = deck.hi[2];
            hi[2] = i64::try_from(z_hi).map_err(|_| bad("portal height range"))?;
            let cell = from_bounds((lo, hi))?;
            Air {
                origin_mm: diff(cell.lo, core.lo),
                size_mm: diff(cell.hi, cell.lo),
            }
        }
    };
    let cell = box_cell(add(core.lo, air.origin_mm)?, air.size_mm)?;
    Ok((air, cell))
}
fn set_interval(c: Cell, axis: usize, lo: i64, hi: i64) -> Result<Cell> {
    let mut a = c.lo;
    let mut b = c.hi;
    a[axis] = lo;
    b[axis] = hi;
    from_bounds((a, b))
}
fn to_parts(cells: Vec<(String, Cell)>, old: Cell) -> Vec<Part> {
    cells
        .into_iter()
        .map(|(key, c)| Part {
            key,
            origin_mm: diff(c.lo, old.lo),
            size_mm: diff(c.hi, c.lo),
        })
        .collect()
}
/// Generic orthogonal arrangement compiler: caller chooses the existing
/// members and explicit air rectangles, not prewritten wall/floor pieces.
fn deck_parts(deck: Cell, shaft: Cell, axis: usize) -> Result<[Vec<(String, Cell)>; 2]> {
    let j = 1 - axis;
    let mid = shaft.lo[axis] + (shaft.hi[axis] - shaft.lo[axis]) / 2;
    if mid <= shaft.lo[axis] || mid >= shaft.hi[axis] {
        return Err(bad("shaft must allow two positive bridge halves"));
    }
    let left = set_interval(deck, axis, deck.lo[axis], shaft.lo[axis])?;
    let right = set_interval(deck, axis, shaft.hi[axis], deck.hi[axis])?;
    let lmid = set_interval(deck, axis, shaft.lo[axis], mid)?;
    let rmid = set_interval(deck, axis, mid, shaft.hi[axis])?;
    Ok([
        vec![
            ("deck-main".into(), left),
            (
                "deck-join-a".into(),
                set_interval(lmid, j, deck.lo[j], shaft.lo[j])?,
            ),
            (
                "deck-join-b".into(),
                set_interval(lmid, j, shaft.hi[j], deck.hi[j])?,
            ),
        ],
        vec![
            ("deck-main".into(), right),
            (
                "deck-join-a".into(),
                set_interval(rmid, j, deck.lo[j], shaft.lo[j])?,
            ),
            (
                "deck-join-b".into(),
                set_interval(rmid, j, shaft.hi[j], deck.hi[j])?,
            ),
        ],
    ])
}
fn ring_parts(core: Cell, deck: Cell, shaft: Cell, portal: Cell) -> Result<Vec<(String, Cell)>> {
    let mut side = None;
    for k in 0..2 {
        let j = 1 - k;
        if portal.lo[j] >= shaft.lo[j] && portal.hi[j] <= shaft.hi[j] {
            if portal.lo[k] == core.lo[k] && portal.hi[k] == shaft.lo[k] {
                side = Some((k, 0));
                break;
            }
            if portal.lo[k] == shaft.hi[k] && portal.hi[k] == core.hi[k] {
                side = Some((k, 1));
                break;
            }
        }
    }
    let (axis, index) = side.ok_or_else(|| {
        bad("profile portal must be fully within one exterior reach to the shaft")
    })?;
    let j = 1 - axis;
    let middle = set_interval(core, axis, shaft.lo[axis], shaft.hi[axis])?;
    let walls = [
        set_interval(core, axis, core.lo[axis], shaft.lo[axis])?,
        set_interval(core, axis, shaft.hi[axis], core.hi[axis])?,
        set_interval(middle, j, core.lo[j], shaft.lo[j])?,
        set_interval(middle, j, shaft.hi[j], core.hi[j])?,
    ];
    let mut cells = Vec::new();
    for (i, wall) in walls.into_iter().enumerate() {
        if core.lo[2] < deck.lo[2] {
            cells.push((
                format!("lower-{i}"),
                set_interval(wall, 2, core.lo[2], deck.lo[2])?,
            ));
        }
        let upper = set_interval(wall, 2, deck.hi[2], core.hi[2])?;
        if i != index {
            cells.push((format!("upper-{i}"), upper));
            continue;
        }
        let span = set_interval(upper, 2, deck.hi[2], portal.hi[2])?;
        cells.push((
            "portal-left".into(),
            set_interval(span, j, upper.lo[j], portal.lo[j])?,
        ));
        cells.push((
            "portal-right".into(),
            set_interval(span, j, portal.hi[j], upper.hi[j])?,
        ));
        cells.push((
            "portal-head".into(),
            set_interval(upper, 2, portal.hi[2], upper.hi[2])?,
        ));
    }
    Ok(cells)
}
pub(crate) fn bind_profile_storey_choice(
    value: Value,
    h: &VerifiedWorldProfile,
) -> Result<Vec<u8>> {
    let c: Choice = serde_json::from_value(value).map_err(|_| {
        bad("invalid profile storey choice; choose two floor parts, core part, shaft and portal")
    })?;
    // Legacy coordinate choices retain their old explicit opt-in.
    // Semantic choices are bound only as a plan; the actual local runner
    // still requires the independent host's explicit additive edit grant.
    let semantic = matches!(&c.shaft, ShaftChoice::Semantic(_))
        && matches!(&c.portal, PortalChoice::Semantic(_));
    if c.kind != "storey_core_revision"
        || c.allow_additive_material == Some(false)
        || (!semantic && c.allow_additive_material != Some(true))
        || c.floor_parts[0] == c.floor_parts[1]
    {
        return Err(bad("explicit through-core concept choice required"));
    }
    let get = |part: &str, role: &str| -> Result<(&Value, Cell)> {
        let mut it = rows(&h.controls["members"])?.iter().filter(|v| {
            v["prototype"] == c.prototype
                && v["instance"] == c.instance
                && v["role"] == role
                && v["storey_partitioned"] != true
                && v["part"] == part
        });
        let v = it
            .next()
            .ok_or_else(|| bad("selected current profile logical part absent"))?;
        if it.next().is_some() {
            return Err(bad("ambiguous current profile logical part"));
        }
        Ok((v, preimage(v)?))
    };
    let (a, ac) = get(&c.floor_parts[0], "floor")?;
    let (b, bc) = get(&c.floor_parts[1], "floor")?;
    let (_, core) = get(&c.core_part, "core")?;
    let (axis, deck) = eligible_floor_pair(ac, bc, core)?.ok_or_else(|| {
        bad("selected floor pair and core do not form a supported through-core deck")
    })?;
    let (low, hi, lc, hc) = if ac.lo[axis] < bc.lo[axis] {
        (a, b, ac, bc)
    } else {
        (b, a, bc, ac)
    };
    let (shaft_air, shaft) = resolve_shaft(c.shaft, core)?;
    let (portal_air, portal) = resolve_portal(c.portal, core, deck, shaft)?;
    let [left, right] = deck_parts(deck, shaft, axis)?;
    let core_cells = ring_parts(core, deck, shaft, portal)?;
    let r = RequestProfile {
        schema: "tomoai.profile-storey-core-revision/1".into(),
        receipt_sha256: h.receipt_sha256.clone(),
        checkpoint_sha256: h.checkpoint_sha256.clone(),
        revision: h.current_cp["revision"]
            .as_u64()
            .ok_or_else(|| bad("current profile revision"))?,
        prototype: c.prototype,
        instance: c.instance,
        basis: "explicit_adjustable_concept".into(),
        scope: "selected_unique_profiled_definition".into(),
        allow_additive_material: true,
        targets: vec![
            Target {
                part: str_key(low, "part")?.into(),
                parts: to_parts(left, lc),
            },
            Target {
                part: str_key(hi, "part")?.into(),
                parts: to_parts(right, hc),
            },
            Target {
                part: c.core_part,
                parts: to_parts(core_cells, core),
            },
        ],
        shaft: shaft_air,
        portal: portal_air,
    };
    prepare_storey(h, &r)?;
    encode(&json!(r))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn profile_storey_fixture() -> Value {
        let part = |key: &str, role: &str, o: Mm, s: Mm| json!({"key":key,"role":role,"rect":{"origin_mm":o,"size_mm":s},"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"Generic adjustable concept","repeats":[]});
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"profile-storey","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[170,170,160]}],
            "prototypes":[{"key":"base","extent_mm":[8000,8000,1000],"parts":[part("base","floor",[0,0,0],[8000,8000,1000])],"protected_voids":[]},
            {"key":"storey","extent_mm":[8000,8000,4000],"parts":[part("west","floor",[0,0,1000],[2750,8000,250]),part("east","floor",[5250,0,1000],[2750,8000,250]),part("core","core",[2750,2750,0],[2500,2500,4000]),part("column","pilotis",[0,0,0],[250,250,1000])],"protected_voids":[]}],
            "instances":[{"key":"base-a","prototype":"base","group":"base-group","origin_mm":[0,0,0]},{"key":"storey-a","prototype":"storey","group":"storey-group","origin_mm":[0,0,1000]}]})
    }
    #[test]
    #[ignore = "actual native profile mapped through-core deck and private air, one edit"]
    fn actual_profile_storey_through_core_connected_deck() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_STOREY_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let layout = profile_storey_fixture();
        let raw = encode(&layout).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::super::super::run_agent_draft(
            &candidate, &binding, &native, &pin, &draft,
        )
        .unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let request = json!({"schema":PROFILE_SCHEMA,"receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"instances":["base-a","storey-a"],"stations":[{"z_mm":0,"origin_xy_mm":[0,0],"size_xy_mm":[8000,8000]},{"z_mm":1000,"origin_xy_mm":[0,0],"size_xy_mm":[8000,8000]},{"z_mm":5000,"origin_xy_mm":[2000,2000],"size_xy_mm":[4000,4000]}],"deform_owned_voids":true,"selected_nominal_concept_reconstruction":true});
        let profile: Profile = serde_json::from_value(request.clone()).unwrap();
        let prepared = prepare_profile(&h, &profile).unwrap();
        assert_eq!(prepared.changed.len(), 1);
        let attempt = root.join("retained");
        fs::create_dir(&attempt).unwrap();
        let bytes = encode(&request).unwrap();
        write_new(&attempt.join("request.json"), &bytes).unwrap();
        let mut files = Vec::new();
        for (i, (_, p)) in prepared.changed.iter().enumerate() {
            let dir = attempt.join(format!("seed-{i:02}"));
            seed_report(p, &native, &pin, &dir).unwrap();
            for (j, _) in planned_seed_batches(p).unwrap().iter().enumerate() {
                for file in [
                    format!("nominal-{j:03}.batch.json"),
                    format!("nominal-{j:03}.checkpoint.json"),
                    format!("stage-{j:03}.stdout.json"),
                ] {
                    let path = dir.join(&file);
                    files.push(json!({"path":format!("seed-{i:02}/{file}"),"sha256":digest_file(&path,MAX_CP as u64).unwrap()}));
                }
            }
            files.push(json!({"path":format!("seed-{i:02}/master.checkpoint.json"),"sha256":digest_file(&dir.join("master.checkpoint.json"),MAX_CP as u64).unwrap()}));
        }
        let manifest=encode(&json!({"schema":"tomoai.world-profile-seed-recovery/1","request_sha256":digest(&bytes),"seed_files":files})).unwrap();
        let profile_dir = root.join("profile");
        recover_world_profile(
            &draft,
            &[],
            &attempt,
            &manifest,
            &digest(&manifest),
            &native,
            &pin,
            &profile_dir,
            true,
        )
        .unwrap();
        let current = load_world_profile_successor(
            &draft,
            &[],
            &attempt,
            &profile_dir,
            &manifest,
            &digest(&manifest),
        )
        .unwrap();
        let p =
            |key: &str, origin: Mm, size: Mm| json!({"key":key,"origin_mm":origin,"size_mm":size});
        let req = json!({"schema":"tomoai.profile-storey-core-revision/1","receipt_sha256":current.receipt_sha256,"checkpoint_sha256":current.checkpoint_sha256,"revision":current.current_cp["revision"],"prototype":"storey","instance":"storey-a","basis":"explicit_adjustable_concept","scope":"selected_unique_profiled_definition","allow_additive_material":true,
            "targets":[{"part":"west","parts":[p("west-main",[0,0,0],[3000,8000,250]),p("west-south",[3000,0,0],[1000,3000,250]),p("west-north",[3000,5000,0],[1000,3000,250])]},
            {"part":"east","parts":[p("east-main",[-250,0,0],[3000,8000,250]),p("east-south",[-1250,0,0],[1000,3000,250]),p("east-north",[-1250,5000,0],[1000,3000,250])]},
            {"part":"core","parts":[p("lower-west",[0,0,0],[250,2500,1000]),p("lower-east",[2250,0,0],[250,2500,1000]),p("lower-north",[250,2250,0],[2000,250,1000]),p("lower-south",[250,0,0],[2000,250,1000]),
                p("upper-west",[0,0,1250],[250,2500,2750]),p("upper-east",[2250,0,1250],[250,2500,2750]),p("upper-north",[250,2250,1250],[2000,250,2750]),p("door-left",[250,0,1250],[375,250,2250]),p("door-right",[1875,0,1250],[375,250,2250]),p("door-head",[250,0,3500],[2000,250,500])]}],
            "shaft":{"origin_mm":[250,250,0],"size_mm":[2000,2000,4000]},"portal":{"origin_mm":[625,0,1250],"size_mm":[1250,250,2250]}});
        let mut wrong = req.clone();
        wrong["portal"]["origin_mm"][2] = json!(1000);
        assert!(prepare_storey(&current, &serde_json::from_value(wrong).unwrap()).is_err());
        let out = root.join("edited");
        let result = run_profile_storey_verified(
            &encode(&req).unwrap(),
            &current,
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(result["native_undo_steps"], 1);
        assert_eq!(result["world_occurrences_checked"], 21);
        assert_eq!(result["raw_world_proof"]["new_air_interval_count"], 5);
        assert_eq!(result["raw_world_proof"]["strict_protected_air"], true);
        assert_eq!(
            result["raw_world_proof"]["protected_air_pairs_checked"],
            105
        );
        let cp: Value = serde_json::from_slice(
            &read_bounded(&out.join("successor.checkpoint.json"), MAX_CP).unwrap(),
        )
        .unwrap();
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
        assert_eq!(graph(&u).unwrap(), graph(&current.current_cp).unwrap());
        let redo = out.join("redo.batch.json");
        json_new(&redo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":u["revision"],"commands":[{"type":"redo"}]})).unwrap();
        let redone = out.join("redo.checkpoint.json");
        execute_stage(&native, &out, &redo, Some(&undone), &redone, 11).unwrap();
        let v: Value = serde_json::from_slice(&read_bounded(&redone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&v).unwrap(), graph(&cp).unwrap());
        current.verify_pins().unwrap();
        println!(
            "{}",
            json!({"source_revision":result["source_revision"],"successor_revision":result["successor_revision"],"world_occurrences":result["world_occurrences_checked"],"raw_world_proof":result["raw_world_proof"]})
        );
    }

    #[test]
    #[ignore = "actual local compact model choice from existing native profile; no provider"]
    fn actual_profile_storey_compact_choice_native() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let prior = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_STOREY_SOURCE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_STOREY_COMPACT_OUT").unwrap());
        let manifest = fs::read(prior.join("profile/seed-manifest.json")).unwrap();
        let head = load_world_profile_successor(
            &prior.join("original"),
            &[],
            &prior.join("retained"),
            &prior.join("profile"),
            &manifest,
            &digest(&manifest),
        )
        .unwrap();
        let public = profile_storey_agent_controls(&head).unwrap();
        assert_eq!(public["floor_pair_count"], 1);
        let text = serde_json::to_string(&public).unwrap();
        for key in [
            "object_id",
            "body_id",
            "definition_id",
            "raw_world_stations",
            "checkpoint_sha256",
            "source_receipt_sha256",
            "native_archive_sha256",
            "root_translation_m",
        ] {
            assert!(!text.contains(key));
        }
        let choice = json!({"type":"storey_core_revision","prototype":"storey","instance":"storey-a","floor_parts":["west","east"],"core_part":"core","shaft":{"origin_mm":[250,250,0],"size_mm":[2000,2000,4000]},"portal":{"origin_mm":[625,0,1250],"size_mm":[1250,250,2250]},"allow_additive_material":true});
        let mut invalid = choice.clone();
        invalid["checkpoint_sha256"] = json!("not model authority");
        assert!(bind_profile_storey_choice(invalid, &head).is_err());
        let mut denied = choice.clone();
        denied["allow_additive_material"] = json!(false);
        assert!(bind_profile_storey_choice(denied, &head).is_err());
        let mut wrong = choice.clone();
        wrong["portal"]["origin_mm"][2] = json!(1000);
        assert!(bind_profile_storey_choice(wrong, &head).is_err());
        let legacy = bind_profile_storey_choice(choice.clone(), &head).unwrap();
        let mut semantic = choice;
        semantic["portal"] = json!({"side":"negative_y","width_mm":1250,"height_mm":2250});
        let portal_only = bind_profile_storey_choice(semantic.clone(), &head).unwrap();
        assert_eq!(portal_only, legacy);
        semantic["shaft"] = json!({"width_mm":2000,"depth_mm":2000});
        semantic
            .as_object_mut()
            .unwrap()
            .remove("allow_additive_material");
        let request = bind_profile_storey_choice(semantic.clone(), &head).unwrap();
        assert_eq!(request, legacy);
        let mut denied_semantic = semantic.clone();
        denied_semantic["allow_additive_material"] = json!(false);
        assert!(bind_profile_storey_choice(denied_semantic, &head).is_err());
        let mut out_of_core = semantic.clone();
        out_of_core["shaft"]["center_x_mm"] = json!(250);
        assert!(bind_profile_storey_choice(out_of_core, &head).is_err());
        semantic["portal"]["center_mm"] = json!(1250);
        assert_eq!(
            bind_profile_storey_choice(semantic.clone(), &head).unwrap(),
            legacy
        );
        semantic["portal"]["width_mm"] = json!(2500);
        assert!(bind_profile_storey_choice(semantic, &head).is_err());
        let result =
            run_profile_storey_verified(&request, &head, &native, &pin, &out, true).unwrap();
        assert_eq!(result["world_occurrences_checked"], 21);
        assert_eq!(result["native_undo_steps"], 1);
        assert_eq!(result["raw_world_proof"]["strict_protected_air"], true);
        assert_eq!(
            result["raw_world_proof"]["protected_air_pairs_checked"],
            105
        );
        assert_eq!(
            result["raw_world_proof"]["raw_material_numerical_contact_count"],
            0
        );
        head.verify_pins().unwrap();
        println!(
            "{}",
            json!({"model_control_bytes":text.len(),"current_profile_receipt":head.receipt_sha256,"successor_sha":result["successor_checkpoint_sha256"],"raw_proof":result["raw_world_proof"]})
        );
    }

    #[test]
    #[ignore = "actual current post-profile facade cold chain, read-only compact storey selectors"]
    fn actual_current_profile_storey_selectors_after_facade() {
        let path = |key: &str| PathBuf::from(std::env::var_os(key).unwrap());
        let draft = path("TOMOAI_PROFILE_COLD_DRAFT");
        let attempt = path("TOMOAI_PROFILE_COLD_ATTEMPT");
        let recovered = path("TOMOAI_PROFILE_COLD_RECOVERED");
        let previous = vec![path("TOMOAI_PROFILE_COLD_PREVIOUS")];
        let profile_edits = vec![path("TOMOAI_PROFILE_COLD_FACADE")];
        let manifest = fs::read(recovered.join("seed-manifest.json")).unwrap();
        let sha = std::env::var("TOMOAI_PROFILE_COLD_MANIFEST_SHA").unwrap();
        let expected_cp = std::env::var("TOMOAI_PROFILE_COLD_EXPECTED_CP").unwrap();
        let h = super::super::super::super::load_profile_storey_head(
            &draft,
            &previous,
            &attempt,
            &recovered,
            &manifest,
            &sha,
            &profile_edits,
        )
        .unwrap();
        assert_eq!(h.checkpoint_sha256, expected_cp);
        let controls = profile_storey_agent_controls(&h).unwrap();
        let bytes = encode(&controls).unwrap();
        assert_eq!(controls["floor_pair_count"], 108);
        assert_eq!(h.controls["world_occurrences_checked"], 1019);
        assert!(bytes.len() < 64 * 1024);
        let s = std::str::from_utf8(&bytes).unwrap();
        for k in [
            "object_id",
            "body_id",
            "definition_id",
            "checkpoint_sha256",
            "source_receipt_sha256",
            "raw_world_stations",
            "native_archive_sha256",
        ] {
            assert!(!s.contains(k));
        }
        h.verify_pins().unwrap();
        println!(
            "{}",
            json!({"actual_revision":h.controls["revision"],"world_occurrences":h.controls["world_occurrences_checked"],"floor_pairs":controls["floor_pair_count"],"core_groups":rows(&controls["groups"]).unwrap().len(),"model_frame_bytes":bytes.len(),"checkpoint_sha256":h.checkpoint_sha256,"read_only":true})
        );
    }

    #[test]
    #[ignore = "actual retained profile storey successor cold replay; preserves genuine new private air"]
    fn actual_replay_profile_storey_successor_preserves_raw_air() {
        let prior = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_STOREY_SOURCE").unwrap());
        let edit = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_STOREY_COMPACT_OUT").unwrap());
        let manifest = fs::read(prior.join("profile/seed-manifest.json")).unwrap();
        let h = super::super::super::super::load_profile_storey_head(
            &prior.join("original"),
            &[],
            &prior.join("retained"),
            &prior.join("profile"),
            &manifest,
            &digest(&manifest),
            &[edit.clone()],
        )
        .unwrap();
        assert_eq!(h.controls["world_occurrences_checked"], 21);
        assert_eq!(h.protected_voids.len(), 5);
        assert_eq!(h.controls["world_protected_void_count"], 5);
        assert_eq!(
            h.current_cp_raw,
            read_bounded(&edit.join("successor.checkpoint.json"), MAX_CP).unwrap()
        );
        assert_eq!(
            profile_storey_agent_controls(&h).unwrap()["admitted"],
            false
        );
        assert_eq!(
            rows(&h.controls["members"])
                .unwrap()
                .iter()
                .filter(|m| m["storey_partitioned"] == true)
                .count(),
            19
        );
        h.verify_pins().unwrap();
    }

    #[test]
    #[ignore = "actual two independent profiled storeys, second edit cold after first"]
    fn actual_second_profile_storey_preserves_first_air() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_STOREY_CHAIN_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let mut layout = profile_storey_fixture();
        let mut upper = layout["prototypes"][1].clone();
        upper["key"] = json!("upper");
        layout["prototypes"].as_array_mut().unwrap().push(upper);
        layout["instances"].as_array_mut().unwrap().push(json!({"key":"upper-a","prototype":"upper","group":"upper-group","origin_mm":[0,0,5000]}));
        let raw = encode(&layout).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::super::super::run_agent_draft(
            &candidate, &binding, &native, &pin, &draft,
        )
        .unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let request = json!({"schema":PROFILE_SCHEMA,"receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"instances":["base-a","storey-a","upper-a"],
            "stations":[{"z_mm":0,"origin_xy_mm":[0,0],"size_xy_mm":[8000,8000]},{"z_mm":1000,"origin_xy_mm":[0,0],"size_xy_mm":[8000,8000]},
            {"z_mm":5000,"origin_xy_mm":[1000,1000],"size_xy_mm":[6000,6000]},{"z_mm":9000,"origin_xy_mm":[2000,2000],"size_xy_mm":[4000,4000]}],"deform_owned_voids":true,"selected_nominal_concept_reconstruction":true});
        let p = prepare_profile(&h, &serde_json::from_value(request.clone()).unwrap()).unwrap();
        assert_eq!(p.changed.len(), 2);
        let attempt = root.join("retained");
        fs::create_dir(&attempt).unwrap();
        let bytes = encode(&request).unwrap();
        write_new(&attempt.join("request.json"), &bytes).unwrap();
        let mut files = Vec::new();
        for (i, (_, p)) in p.changed.iter().enumerate() {
            let d = attempt.join(format!("seed-{i:02}"));
            seed_report(p, &native, &pin, &d).unwrap();
            for (j, _) in planned_seed_batches(p).unwrap().iter().enumerate() {
                for file in [
                    format!("nominal-{j:03}.batch.json"),
                    format!("nominal-{j:03}.checkpoint.json"),
                    format!("stage-{j:03}.stdout.json"),
                ] {
                    files.push(json!({"path":format!("seed-{i:02}/{file}"),"sha256":digest_file(&d.join(file),MAX_CP as u64).unwrap()}));
                }
            }
            files.push(json!({"path":format!("seed-{i:02}/master.checkpoint.json"),"sha256":digest_file(&d.join("master.checkpoint.json"),MAX_CP as u64).unwrap()}));
        }
        let manifest=encode(&json!({"schema":"tomoai.world-profile-seed-recovery/1","request_sha256":digest(&bytes),"seed_files":files})).unwrap();
        let profile = root.join("profile");
        recover_world_profile(
            &draft,
            &[],
            &attempt,
            &manifest,
            &digest(&manifest),
            &native,
            &pin,
            &profile,
            true,
        )
        .unwrap();
        let mut head = load_world_profile_successor(
            &draft,
            &[],
            &attempt,
            &profile,
            &manifest,
            &digest(&manifest),
        )
        .unwrap();
        let choice = |prototype: &str, instance: &str| json!({"type":"storey_core_revision","prototype":prototype,"instance":instance,"floor_parts":["west","east"],"core_part":"core","shaft":{"origin_mm":[250,250,0],"size_mm":[2000,2000,4000]},"portal":{"origin_mm":[625,0,1250],"size_mm":[1250,250,2250]},"allow_additive_material":true});
        assert_eq!(
            profile_storey_agent_controls(&head).unwrap()["floor_pair_count"],
            2
        );
        let first = root.join("first");
        let first_req = bind_profile_storey_choice(choice("storey", "storey-a"), &head).unwrap();
        let a =
            run_profile_storey_verified(&first_req, &head, &native, &pin, &first, true).unwrap();
        assert_eq!(a["world_occurrences_checked"], 25);
        head = replay_profile_storey_successor(head, &first).unwrap();
        assert_eq!(head.protected_voids.len(), 5);
        assert_eq!(
            profile_storey_agent_controls(&head).unwrap()["floor_pair_count"],
            1
        );
        assert!(bind_profile_storey_choice(choice("storey", "storey-a"), &head).is_err());
        let second = root.join("second");
        let req = bind_profile_storey_choice(choice("upper", "upper-a"), &head).unwrap();
        let b = run_profile_storey_verified(&req, &head, &native, &pin, &second, true).unwrap();
        assert_eq!(b["world_occurrences_checked"], 41);
        assert_eq!(b["native_undo_steps"], 1);
        assert_eq!(b["raw_world_proof"]["old_protected_void_count"], 5);
        assert_eq!(b["raw_world_proof"]["protected_air_pairs_checked"], 410);
        let after = replay_profile_storey_successor(head, &second).unwrap();
        assert_eq!(after.protected_voids.len(), 10);
        assert_eq!(
            profile_storey_agent_controls(&after).unwrap()["admitted"],
            false
        );
        after.verify_pins().unwrap();
        println!(
            "{}",
            json!({"first_revision":a["successor_revision"],"second_revision":b["successor_revision"],"world_occurrences":b["world_occurrences_checked"],"strict_air_pairs":b["raw_world_proof"]["protected_air_pairs_checked"],"first_air_preserved":true})
        );
    }
}
