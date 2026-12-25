//! Explicitly additive, orthogonal storey/core revision. The new air regions
//! are caller-authored concept relations, not inferred from an empty picture.
use super::*;
use resize_world::{add3, local, q3, translate, Span};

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
struct Request {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    prototype: String,
    basis: String,
    scope: String,
    allow_additive_material: bool,
    targets: Vec<Target>,
    shaft: Air,
    portal: Air,
}
#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub(super) lo: Mm,
    pub(super) hi: Mm,
}
impl Cell {
    fn new(origin: Mm, size: Mm) -> Result<Self> {
        let hi = add(origin, size)?;
        if size.iter().any(|v| *v <= 0)
            || origin
                .iter()
                .chain(&hi)
                .any(|v| !(-(1_i64 << 26)..=(1_i64 << 26)).contains(v) || v % 125 != 0)
        {
            return Err(bad(
                "storey revision requires positive exact 125 mm box cells",
            ));
        }
        Ok(Self { lo: origin, hi })
    }
    fn span(self) -> Result<Span> {
        Span::checked(q3(self.lo)?, q3(self.hi)?)
    }
    pub(super) fn area(self) -> i128 {
        (self.hi[0] - self.lo[0]) as i128 * (self.hi[1] - self.lo[1]) as i128
    }
    pub(super) fn volume(self) -> i128 {
        self.area() * (self.hi[2] - self.lo[2]) as i128
    }
    pub(super) fn contains(self, b: Self) -> bool {
        (0..3).all(|k| self.lo[k] <= b.lo[k] && self.hi[k] >= b.hi[k])
    }
    pub(super) fn intersection(self, b: Self) -> Option<Self> {
        let lo = std::array::from_fn(|k| self.lo[k].max(b.lo[k]));
        let hi = std::array::from_fn(|k| self.hi[k].min(b.hi[k]));
        (0..3).all(|k| lo[k] < hi[k]).then_some(Self { lo, hi })
    }
    pub(super) fn face(self, b: Self) -> bool {
        let dx: Mm = std::array::from_fn(|k| self.hi[k].min(b.hi[k]) - self.lo[k].max(b.lo[k]));
        dx.iter().filter(|v| **v == 0).count() == 1 && dx.iter().filter(|v| **v > 0).count() == 2
    }
}
pub(super) fn envelope(cells: &[Cell]) -> Result<Cell> {
    if cells.is_empty() {
        return Err(bad("no storey cells"));
    }
    Ok(Cell {
        lo: std::array::from_fn(|k| cells.iter().map(|c| c.lo[k]).min().unwrap()),
        hi: std::array::from_fn(|k| cells.iter().map(|c| c.hi[k]).max().unwrap()),
    })
}
pub(super) fn disjoint(cells: &[Cell]) -> bool {
    cells
        .iter()
        .enumerate()
        .all(|(i, a)| cells[..i].iter().all(|b| a.intersection(*b).is_none()))
}
pub(super) fn connected(cells: &[Cell]) -> bool {
    let mut seen = BTreeSet::from([0usize]);
    loop {
        let before = seen.len();
        for i in 0..cells.len() {
            if seen.iter().any(|j| cells[i].face(cells[*j])) {
                seen.insert(i);
            }
        }
        if seen.len() == before {
            break;
        }
    }
    seen.len() == cells.len()
}
fn same_span(a: Span, b: Span) -> bool {
    a.lo == b.lo && a.hi == b.hi
}
fn body(o: &Value) -> Result<Value> {
    if o["owner"]["kind"] != "definition"
        || o["mode"] != "definition_member"
        || o["geometry"]["kind"] != "definition_entity"
        || o["geometry"]["entity"]["kind"] != "body"
    {
        return Err(bad("storey revision requires flat closed box members"));
    }
    serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
        .map_err(|_| bad("storey body archive"))
}

struct Planned {
    control: Value,
    old: Cell,
    cells: Vec<Cell>,
    ids: Vec<String>,
}
struct Plan {
    targets: Vec<Planned>,
    definition: String,
    shaft: Cell,
    portal: Cell,
}
fn prepare(h: &Head, r: &Request) -> Result<Plan> {
    if r.schema != "tomoai.storey-core-revision/1"
        || r.basis != "explicit_adjustable_concept"
        || r.scope != "selected_definition_all_instances"
        || !r.allow_additive_material
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
        || r.targets.len() != 3
        || h.candidate.get("spatial_scope_receipt").is_some()
    {
        return Err(bad(
            "explicit current flat-storey additive concept and fresh binding required",
        ));
    }
    let g = graph(&h.cp)?;
    let mut selected = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut targets = Vec::new();
    let mut def = None;
    for t in &r.targets {
        if !selected.insert(t.part.clone()) || !(2..=16).contains(&t.parts.len()) {
            return Err(bad(
                "three distinct selected members with bounded replacement cells",
            ));
        }
        let c = h
            .controls
            .iter()
            .find(|c| c["prototype"] == r.prototype && c["part"] == t.part)
            .ok_or_else(|| bad("storey selected logical member absent"))?;
        let did = str_key(c, "definition_id")?.to_owned();
        if def.as_ref().is_some_and(|d| d != &did) {
            return Err(bad("storey selected members must share one definition"));
        }
        def = Some(did);
        let o = rows(&g["objects"])?
            .iter()
            .find(|o| o["id"] == c["object_id"])
            .ok_or_else(|| bad("storey object missing"))?;
        let b = body(o)?;
        let old = Cell::new(mm(&c["staged_origin_mm"])?, mm(&c["size_mm"])?)?;
        if b["id"] != c["body_id"] || !same_span(local(&b)?, old.span()?) {
            return Err(bad("current raw member differs from exact vertical cell"));
        }
        let mut nameset = BTreeSet::new();
        let mut cells = Vec::new();
        let mut newids = Vec::new();
        for p in &t.parts {
            if !names(&p.key) || !nameset.insert(p.key.clone()) {
                return Err(bad("replacement key collision"));
            }
            let c = Cell::new(add(old.lo, p.origin_mm)?, p.size_mm)?;
            let id = fresh(&h.cp_sha, str_key(o, "id")?, p)?;
            if rows(&h.cp["allocated_document"])?.iter().any(|v| v == &id)
                || !ids.insert(id.clone())
            {
                return Err(bad("replacement ID collision"));
            }
            cells.push(c);
            newids.push(id);
        }
        if !disjoint(&cells) {
            return Err(bad("replacement cells overlap"));
        }
        targets.push(Planned {
            control: c.clone(),
            old,
            cells,
            ids: newids,
        });
    }
    let floor: Vec<_> = targets
        .iter()
        .filter(|t| t.control["role"] == "floor")
        .collect();
    let core: Vec<_> = targets
        .iter()
        .filter(|t| t.control["role"] == "core")
        .collect();
    if floor.len() != 2 || core.len() != 1 {
        return Err(bad(
            "select two existing floor members and one existing solid core",
        ));
    }
    let core = core[0];
    let shaft = Cell::new(add(core.old.lo, r.shaft.origin_mm)?, r.shaft.size_mm)?;
    let portal = Cell::new(add(core.old.lo, r.portal.origin_mm)?, r.portal.size_mm)?;
    let bounds = |c: Cell| (c.lo, c.hi);
    validate_storey_cells(
        [bounds(floor[0].old), bounds(floor[1].old)],
        bounds(core.old),
        [
            floor[0].cells.iter().copied().map(bounds).collect(),
            floor[1].cells.iter().copied().map(bounds).collect(),
        ],
        core.cells.iter().copied().map(bounds).collect(),
        bounds(shaft),
        bounds(portal),
    )?;
    Ok(Plan {
        targets,
        definition: def.unwrap(),
        shaft,
        portal,
    })
}
pub(super) fn from_bounds((lo, hi): (Mm, Mm)) -> Result<Cell> {
    if (0..3).any(|k| {
        lo[k] >= hi[k]
            || !(-(1_i64 << 26)..=(1_i64 << 26)).contains(&lo[k])
            || !(-(1_i64 << 26)..=(1_i64 << 26)).contains(&hi[k])
    }) {
        return Err(bad("positive bounded integer preimage cell required"));
    }
    Ok(Cell { lo, hi })
}

/// Pure preimage topology and occupancy partition; no native admission or
/// coordinate-lattice assertion. Vertical and actual sloped station mapping
/// must independently prove their material/void geometry after this check.
pub(crate) fn validate_storey_cells(
    old_floors: [(Mm, Mm); 2],
    old_core: (Mm, Mm),
    new_floors: [Vec<(Mm, Mm)>; 2],
    new_core: Vec<(Mm, Mm)>,
    shaft: (Mm, Mm),
    portal: (Mm, Mm),
) -> Result<()> {
    let [a, b] = old_floors;
    let old_floors = [from_bounds(a)?, from_bounds(b)?];
    let old_core = from_bounds(old_core)?;
    let [a, b] = new_floors;
    let new_floors = [
        a.into_iter().map(from_bounds).collect::<Result<Vec<_>>>()?,
        b.into_iter().map(from_bounds).collect::<Result<Vec<_>>>()?,
    ];
    let new_core = new_core
        .into_iter()
        .map(from_bounds)
        .collect::<Result<Vec<_>>>()?;
    let shaft = from_bounds(shaft)?;
    let portal = from_bounds(portal)?;
    let deck = envelope(&old_floors)?;
    let floor_cells = new_floors.into_iter().flatten().collect::<Vec<_>>();
    if old_floors
        .iter()
        .any(|p| p.lo[2] != deck.lo[2] || p.hi[2] != deck.hi[2])
        || old_core.lo[2] != deck.hi[2]
        || shaft.lo[2] != deck.lo[2]
        || shaft.hi[2] != old_core.hi[2]
        || (0..2).any(|k| {
            shaft.lo[k] <= old_core.lo[k]
                || shaft.hi[k] >= old_core.hi[k]
                || shaft.lo[k] <= deck.lo[k]
                || shaft.hi[k] >= deck.hi[k]
        })
        || !old_core.contains(portal)
        || portal.lo[2] != old_core.lo[2]
        || portal.hi[2] >= old_core.hi[2]
        || !shaft.face(portal)
        || shaft.intersection(portal).is_some()
    {
        return Err(bad(
            "shaft must pierce full deck and core; portal must meet shaft at floor level",
        ));
    }
    // Portal reaches one exterior core side through its wall, not merely an inner pocket.
    if !(0..2).any(|k| {
        portal.lo[k] == old_core.lo[k] && portal.hi[k] == shaft.lo[k]
            || portal.hi[k] == old_core.hi[k] && portal.lo[k] == shaft.hi[k]
    }) {
        return Err(bad("portal does not cross an exterior core wall"));
    }
    if !disjoint(&floor_cells)
        || !connected(&floor_cells)
        || floor_cells.iter().any(|p| {
            !deck.contains(*p)
                || p.lo[2] != deck.lo[2]
                || p.hi[2] != deck.hi[2]
                || p.intersection(shaft).is_some()
        })
        || floor_cells.iter().map(|c| c.area()).sum::<i128>() != deck.area() - shaft.area()
    {
        return Err(bad(
            "deck must form connected complete rectangle minus the declared shaft at original Z",
        ));
    }
    let shaft_core = shaft
        .intersection(old_core)
        .ok_or_else(|| bad("shaft missing original core"))?;
    if !disjoint(&new_core)
        || new_core.iter().any(|p| {
            !old_core.contains(*p)
                || p.intersection(shaft).is_some()
                || p.intersection(portal).is_some()
        })
        || new_core.iter().map(|p| p.volume()).sum::<i128>()
            != old_core.volume() - shaft_core.volume() - portal.volume()
    {
        return Err(bad(
            "core cells must preserve all material outside shaft and portal",
        ));
    }
    Ok(())
}
fn verify_world_air(h: &Head, g: &Value, p: &Plan) -> Result<Value> {
    if g["unit_system"] != 4
        || g["metres_per_unit"] != 1.
        || !rows(&g["source_omissions"])?.is_empty()
    {
        return Err(bad("storey revision requires complete direct metric graph"));
    }
    let new_ids = p
        .targets
        .iter()
        .flat_map(|t| t.ids.iter())
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut members = BTreeMap::new();
    for o in rows(&g["objects"])? {
        let id = str_key(o, "id")?;
        if members
            .insert(id, (str_key(&o["owner"], "id")?, local(&body(o)?)?))
            .is_some()
        {
            return Err(bad("duplicate actual member"));
        }
    }
    let mut world = Vec::new();
    let mut seen = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut new_air = Vec::new();
    let mut air_rows = Vec::new();
    for i in rows(&g["instances"])? {
        let id = str_key(i, "id")?;
        let did = str_key(i, "definition")?;
        let tr = translate(i)?;
        let def = rows(&g["definitions"])?
            .iter()
            .find(|d| d["id"] == did)
            .ok_or_else(|| bad("definition missing"))?;
        for row in rows(&def["members"])? {
            let oid = row.as_str().ok_or_else(|| bad("member id"))?;
            let (owner, span) = members
                .get(oid)
                .ok_or_else(|| bad("actual member missing"))?;
            if *owner != did || !seen.insert((id, oid)) {
                return Err(bad("world membership mismatch"));
            }
            used.insert(oid);
            world.push((new_ids.contains(oid), span.translate(tr)?));
        }
        if did == p.definition {
            for (kind, cell) in [("shaft", p.shaft), ("portal", p.portal)] {
                let air = cell.span()?.translate(tr)?;
                new_air.push(air);
                air_rows.push(json!({"kind":kind,"definition_id":did,"instance_id":id,"definition_chart_min_mm":cell.lo,"definition_chart_max_mm":cell.hi,"native_metres_translation":i["metre_transform"]}));
            }
        }
    }
    if used.len() != members.len() || world.len() > 1024 || new_air.is_empty() {
        return Err(bad("storey complete occurrence inventory or budget"));
    }
    let mut pairs = 0;
    for (i, a) in world.iter().enumerate() {
        for b in &world[..i] {
            if a.0 || b.0 {
                pairs += 1;
                if a.1.positive_intersection(b.1).is_some() {
                    return Err(bad("new storey material positive overlap"));
                }
            }
        }
    }
    let mut protected = new_air;
    let new_count = protected.len();
    for v in rows(&h.candidate["world_protected_voids"])? {
        let lo = q3(mm(&v["bounds_mm"]["origin_mm"])?)?;
        let size = q3(mm(&v["bounds_mm"]["size_mm"])?)?;
        protected.push(Span::checked(lo, add3(lo, size)?)?);
    }
    let mut void_pairs = 0;
    for air in protected {
        for (_, material) in &world {
            void_pairs += 1;
            if air.positive_intersection(*material).is_some() {
                return Err(bad(
                    "actual material intrudes declared old or new protected void",
                ));
            }
        }
    }
    Ok(
        json!({"actual_world_occurrences":world.len(),"new_material_pairs_checked":pairs,"new_and_old_void_pairs_checked":void_pairs,"new_protected_void_count":new_count,"new_protected_void_relations":air_rows,"old_protected_void_count":rows(&h.candidate["world_protected_voids"])?.len(),"strict_zero_new_material_overlap":true,"strict_protected_air":true,"connected_deck_verified":true,"structural_verified":false,"circulation_verified":false}),
    )
}

pub fn run_local(
    raw: &[u8],
    draft: &Path,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed
        || !out.is_absolute()
        || out.exists()
        || !native.is_absolute()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "explicit fresh isolated storey revision and pinned native required",
        ));
    }
    let v =
        crate::request::strict_json_bounded(raw, 32768).map_err(|_| bad("storey revision JSON"))?;
    let r: Request = serde_json::from_value(v).map_err(|_| bad("storey revision fields"))?;
    let h = load(draft, Some((&r.receipt_sha256, &r.checkpoint_sha256)))?;
    let p = prepare(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh storey revision directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("storey revision output"))?;
    write_new(&dir.join("request.json"), raw)?;
    let g = graph(&h.cp)?;
    let mut expected = g.clone();
    let mut commands = Vec::new();
    let mut all_ids = BTreeSet::new();
    for t in &p.targets {
        for (id, cell) in t.ids.iter().zip(&t.cells) {
            commands.push(json!({"type":"box_bounds_mm","id":format!("replace-{id}"),"min_mm":cell.lo,"max_mm":cell.hi}));
            all_ids.insert(id.clone());
        }
    }
    let seed_batch = dir.join("seed.batch.json");
    json_new(
        &seed_batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}),
    )?;
    let seed = dir.join("seed.checkpoint.json");
    let seed_report = execute_stage(native, &dir, &seed_batch, None, &seed, 0)?;
    if seed_report["ok"] != true || seed_report["revision"] != commands.len() {
        return Err(bad("storey native seed receipt"));
    }
    let seed_raw = read_bounded(&seed, MAX_CP)?;
    let (seed_sha, _, bounds) = archive(&seed, commands.len())?;
    if seed_sha != digest(&seed_raw) {
        return Err(bad("storey seed changed"));
    }
    let scp: Value = serde_json::from_slice(&seed_raw).map_err(|_| bad("storey seed JSON"))?;
    let archives = raw_archives(&scp)?;
    let expected_seed_ids = all_ids
        .iter()
        .map(|id| format!("replace-{id}"))
        .collect::<BTreeSet<_>>();
    if archives.keys().cloned().collect::<BTreeSet<_>>() != expected_seed_ids
        || bounds.keys().cloned().collect::<BTreeSet<_>>() != expected_seed_ids
    {
        return Err(bad("storey seed inventory differs"));
    }
    let mut edits = Vec::new();
    for (t, requested) in p.targets.iter().zip(&r.targets) {
        let source = str_key(&t.control, "object_id")?;
        let old = rows(&g["objects"])?
            .iter()
            .find(|o| o["id"] == source)
            .ok_or_else(|| bad("storey source member"))?;
        let mut replacements = Vec::new();
        let mut new_rows = Vec::new();
        for ((id, cell), part) in t.ids.iter().zip(&t.cells).zip(&requested.parts) {
            let bid = format!("replace-{id}");
            let text = &archives[&bid];
            let b: Value = serde_json::from_str(text).map_err(|_| bad("storey seed body"))?;
            if b["id"] != bid || !same_span(local(&b)?, cell.span()?) {
                return Err(bad("actual seed box endpoints differ"));
            }
            let entity = json!({"kind":"body","archive":text});
            replacements.push(json!({"new_object":id,"name":part.key,"replacement":entity}));
            let mut row = old.clone();
            row["id"] = json!(id);
            row["name"] = json!(part.key);
            row["geometry"]["entity"] = entity;
            new_rows.push(row);
        }
        facade_pattern::merge_replacement_rows(
            &mut expected,
            source,
            &p.definition,
            &t.ids,
            new_rows,
        )?;
        edits.push(json!({"definition":p.definition,"source_object":source,"expected_entity":t.control["body_id"],"replacements":replacements}));
    }
    let proof = verify_world_air(&h, &expected, &p)?;
    let command = facade_pattern::atomic_command_rows(g, &edits)?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &h.cp_raw)?;
    let batch = dir.join("atomic.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    let report = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 1)?;
    let after_raw = read_bounded(&successor, MAX_CP)?;
    let after: Value =
        serde_json::from_slice(&after_raw).map_err(|_| bad("storey successor JSON"))?;
    if report["ok"] != true || report["base_revision"] != r.revision || report["command_count"] != 1
    {
        return Err(bad("storey atomic native receipt"));
    }
    facade_pattern::verify_batch_successor(&h.cp, &expected, &all_ids, &after)?;
    if verify_world_air(&h, graph(&after)?, &p)? != proof {
        return Err(bad("cold native storey proof differs"));
    }
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let result = json!({"schema":"tomoai.storey-core-revision-result/1","state":"isolated_same_history_storey_core_verified","source_receipt_sha256":h.receipt_sha,"source_checkpoint_sha256":h.cp_sha,"source_revision":r.revision,"successor_checkpoint_sha256":digest(&after_raw),"successor_revision":after["revision"],"world_occurrences_checked":proof["actual_world_occurrences"],"new_protected_void_relations":proof["new_protected_void_relations"],"raw_world_proof":proof,"new_material_explicitly_authorized":true,"request_sha256":digest(raw),"seed_checkpoint_sha256":seed_sha,"native_undo_steps":1,"single_undo":true,"all_unselected_native_rows_preserved":true,"old_rectangle_chain_continuation_supported":false,"project_write_authorized":false,"new_full_document_generated":false,"source_binding":h.binding,"survey_verified":false,"structural_verified":false,"circulation_verified":false});
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}
/// Local verified binding; only the logical controls are sent to the model.
pub(crate) fn agent_controls(draft: &Path) -> Result<Value> {
    let h = load(draft, None)?;
    if h.candidate.get("spatial_scope_receipt").is_some() {
        return Err(bad(
            "flat storey revision cannot consume an existing spatial revision",
        ));
    }
    let mut groups = BTreeMap::<String, Vec<Value>>::new();
    for c in &h.controls {
        if !matches!(c["role"].as_str(), Some("floor" | "core")) {
            continue;
        }
        if Cell::new(mm(&c["staged_origin_mm"])?, mm(&c["size_mm"])?).is_err() {
            continue;
        }
        groups.entry(str_key(c, "prototype")?.to_owned()).or_default().push(json!({
            "part":c["part"],"role":c["role"],"size_mm":c["size_mm"],
            "first_world_origin_mm":c["first_world_origin_mm"],"occurrence_count":c["occurrence_count"]
        }));
    }
    groups.retain(|_, rows| {
        rows.iter().filter(|c| c["role"] == "floor").count() >= 2
            && rows.iter().any(|c| c["role"] == "core")
    });
    if groups.is_empty() {
        return Err(bad("no eligible flat shared floor and core controls"));
    }
    Ok(
        json!({"receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"prototypes":groups}),
    )
}

pub(crate) fn bind_agent_choice(choice: Value, controls: &Value) -> Result<Vec<u8>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Choice {
        #[serde(rename = "type")]
        kind: String,
        prototype: String,
        allow_additive_material: bool,
        targets: Vec<Target>,
        shaft: Air,
        portal: Air,
    }
    let c: Choice =
        serde_json::from_value(choice).map_err(|_| bad("storey revision decision fields"))?;
    if c.kind != "storey_core_revision" || !c.allow_additive_material {
        return Err(bad("explicit selected concept material revision required"));
    }
    let offered = rows(&controls["prototypes"][&c.prototype])?;
    if c.targets
        .iter()
        .any(|t| !offered.iter().any(|o| o["part"] == t.part))
    {
        return Err(bad("storey control was not offered"));
    }
    let r = Request {
        schema: "tomoai.storey-core-revision/1".into(),
        receipt_sha256: str_key(controls, "receipt_sha256")?.into(),
        checkpoint_sha256: str_key(controls, "checkpoint_sha256")?.into(),
        revision: controls["revision"]
            .as_u64()
            .ok_or_else(|| bad("revision"))?,
        prototype: c.prototype,
        basis: "explicit_adjustable_concept".into(),
        scope: "selected_definition_all_instances".into(),
        allow_additive_material: c.allow_additive_material,
        targets: c.targets,
        shaft: c.shaft,
        portal: c.portal,
    };
    // Canonical ordering as in the local input fixture.
    serde_json::to_vec(&serde_json::to_value(r).map_err(|_| bad("storey request value"))?)
        .map_err(|_| bad("storey request encoding"))
}
