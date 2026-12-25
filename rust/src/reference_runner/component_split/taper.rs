//! Host-local one selected occurrence fork. Source/current rectangle chain is
//! retained; a nonrectangular successor has its own cold receipt and cannot be
//! claimed as a rectangular split-chain continuation.
use super::*;
use crate::{
    analytic_native_runner::{
        authored_commands, verify_analytic_checkpoint, AnalyticBody, AnalyticShape,
    },
    component_layout_analytic::{shapes_overlap, translate_shape},
};
const SCHEMA: &str = "tomoai.component-tier-taper/1";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    prototype: String,
    instance: String,
    source_extent_mm: Mm,
    bottom_offset_mm: [i64; 2],
    bottom_size_mm: [i64; 2],
    top_offset_mm: [i64; 2],
    top_size_mm: [i64; 2],
    deform_owned_voids: bool,
}
type BoxMm = (Mm, Mm);
fn grid(x: f64) -> Result<i64> {
    let n = x * 8.;
    if !n.is_finite() || n.fract() != 0. || n.abs() > 8_000_000. || n / 8. != x {
        return Err(bad(
            "tier deformation needs actual exact 125 mm lattice factors",
        ));
    }
    Ok(n as i64 * 125)
}
fn grid3(v: [f64; 3]) -> Result<Mm> {
    Ok([grid(v[0])?, grid(v[1])?, grid(v[2])?])
}
fn checked_grid(v: i64) -> Result<i64> {
    if v % 125 != 0 || v.unsigned_abs() > 1_000_000_000 {
        Err(bad(
            "tier mapped endpoint not on exact admitted integer lattice",
        ))
    } else {
        Ok(v)
    }
}
fn bounds(body: &Value) -> Result<BoxMm> {
    let (lo, hi) = old_bounds(body)?;
    let unpair = |p: [(f64, f64); 3]| -> Result<Mm> {
        if p.iter().any(|v| v.1 != 0.) {
            return Err(bad("tier source box endpoint not exactly representable"));
        }
        grid3(p.map(|v| v.0))
    };
    // The actual contributing placement and local point are independently
    // on the same exact grid, not merely a rounded world sum.
    grid3(xyz(&body["placement"]["origin"])?)?;
    for v in rows(&body["vertices"])? {
        grid3(xyz(&v["position"])?)?;
    }
    let lo = unpair(lo)?;
    let hi = unpair(hi)?;
    if (0..3).any(|i| lo[i] >= hi[i]) {
        return Err(bad("tier source box collapsed"));
    }
    Ok((lo, hi))
}
fn translation(i: &Value) -> Result<Mm> {
    if i["owner"]["kind"] != "model"
        || i["mode"] != "normal"
        || i["native_transform"] != i["metre_transform"]
    {
        return Err(bad("tier requires direct metric instances"));
    }
    let t = rows(&i["metre_transform"])?;
    if t.len() != 4
        || t.iter()
            .any(|r| !r.as_array().is_some_and(|a| a.len() == 4))
        || (0..4).any(|r| {
            (0..4).any(|c| {
                (c < 3 || r == 3) && t[r][c].as_f64() != Some(if r == c { 1. } else { 0. })
            })
        })
    {
        return Err(bad("tier requires actual translation-only root matrices"));
    }
    Ok([
        grid(t[0][3].as_f64().ok_or_else(|| bad("root X"))?)?,
        grid(t[1][3].as_f64().ok_or_else(|| bad("root Y"))?)?,
        grid(t[2][3].as_f64().ok_or_else(|| bad("root Z"))?)?,
    ])
}
fn diff(a: Mm, b: Mm) -> Mm {
    std::array::from_fn(|i| a[i] - b[i])
}
fn rect((lo, hi): BoxMm) -> AnalyticShape {
    AnalyticShape::RectPrism {
        origin_mm: lo,
        size_mm: diff(hi, lo),
    }
}
fn map_axis(r: &Request, datum: Mm, x: i64, z: i64, i: usize) -> Result<i64> {
    let h = r.source_extent_mm[2] as i128;
    let w = r.source_extent_mm[i] as i128;
    let t = (z - datum[2]) as i128;
    if t < 0 || t > h || w <= 0 || h <= 0 {
        return Err(bad("member/void outside complete tier height"));
    }
    let shift = r.bottom_offset_mm[i] as i128 * (h - t) + r.top_offset_mm[i] as i128 * t;
    let scale = r.bottom_size_mm[i] as i128 * (h - t) + r.top_size_mm[i] as i128 * t;
    let numer = datum[i] as i128 * w * h + shift * w + (x - datum[i]) as i128 * scale;
    let den = w * h;
    if numer % den != 0 {
        return Err(bad(
            "tier section maps a member endpoint to fractional millimetres",
        ));
    }
    checked_grid(i64::try_from(numer / den).map_err(|_| bad("tier mapped endpoint overflow"))?)
}
fn deform(r: &Request, datum: Mm, (lo, hi): BoxMm) -> Result<AnalyticShape> {
    let bottom = [
        map_axis(r, datum, lo[0], lo[2], 0)?,
        map_axis(r, datum, lo[1], lo[2], 1)?,
    ];
    let bottom_hi = [
        map_axis(r, datum, hi[0], lo[2], 0)?,
        map_axis(r, datum, hi[1], lo[2], 1)?,
    ];
    let top = [
        map_axis(r, datum, lo[0], hi[2], 0)?,
        map_axis(r, datum, lo[1], hi[2], 1)?,
    ];
    let top_hi = [
        map_axis(r, datum, hi[0], hi[2], 0)?,
        map_axis(r, datum, hi[1], hi[2], 1)?,
    ];
    Ok(AnalyticShape::RectangularLoft {
        origin_mm: [bottom[0], bottom[1], lo[2]],
        bottom_size_mm: [bottom_hi[0] - bottom[0], bottom_hi[1] - bottom[1]],
        top_offset_mm: [top[0] - bottom[0], top[1] - bottom[1]],
        top_size_mm: [top_hi[0] - top[0], top_hi[1] - top[1]],
        height_mm: hi[2] - lo[2],
    })
}
fn fresh_id(r: &Request, label: &str) -> Result<String> {
    let hash = digest(&encode(&json!([SCHEMA, r, label]))?);
    Ok(format!(
        "{}-{}-8{}-a{}-{}",
        &hash[..8],
        &hash[8..12],
        &hash[13..16],
        &hash[17..20],
        &hash[20..32]
    ))
}
struct Prepared {
    root: String,
    def: String,
    new_def: String,
    seed: Vec<AnalyticBody>,
    source_objects: Vec<String>,
    new_objects: Vec<String>,
    world: Vec<Value>,
    voids: Vec<Value>,
}
fn unique<'a>(v: &'a Value, key: &str, name: &str) -> Result<&'a Value> {
    let mut a = rows(v)?.iter().filter(|row| row[key] == name);
    let first = a.next().ok_or_else(|| bad("selected native row absent"))?;
    if a.next().is_some() {
        return Err(bad("ambiguous native row"));
    }
    Ok(first)
}
fn no_collision(solids: &[AnalyticShape], voids: &[AnalyticShape]) -> Result<()> {
    if solids.len() > 1024 || voids.len() > 1024 {
        return Err(bad("tier occurrence budget"));
    }
    for (i, &s) in solids.iter().enumerate() {
        for &p in &solids[..i] {
            if shapes_overlap(s, p)? {
                return Err(bad("tier positive-volume material overlap"));
            }
        }
        for &p in voids {
            if shapes_overlap(s, p)? {
                return Err(bad("tier protected void intrusion"));
            }
        }
    }
    Ok(())
}
fn prepare(h: &Head, r: &Request) -> Result<Prepared> {
    if r.schema != SCHEMA
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
        || !r.deform_owned_voids
        || r.source_extent_mm
            .iter()
            .chain(r.bottom_size_mm.iter())
            .chain(r.top_size_mm.iter())
            .any(|&v| v <= 0)
        || r.source_extent_mm
            .iter()
            .chain(r.bottom_size_mm.iter())
            .chain(r.top_size_mm.iter())
            .chain(r.bottom_offset_mm.iter())
            .chain(r.top_offset_mm.iter())
            .any(|&v| checked_grid(v).is_err())
    {
        return Err(bad(
            "tier needs explicit current pin, positive dimensions and owned void deformation",
        ));
    }
    if h.candidate.get("spatial_scope_receipt").is_some() {
        return Err(bad(
            "tier deformation does not revise an explicit spatial-scope certificate",
        ));
    }
    let g = graph(&h.cp)?;
    if g["unit_system"] != 4
        || g["metres_per_unit"] != 1.
        || !rows(&g["source_omissions"])?.is_empty()
    {
        return Err(bad("complete metric tier graph required"));
    }
    let root = unique(&g["instances"], "name", &r.instance)?;
    let def = unique(&g["definitions"], "id", str_key(root, "definition")?)?;
    if def["name"] != r.prototype {
        return Err(bad("selected instance prototype differs"));
    }
    let root_id = str_key(root, "id")?.to_owned();
    let def_id = str_key(def, "id")?.to_owned();
    let _ = translation(root)?;
    if !rows(&g["instances"])?
        .iter()
        .any(|i| i["definition"] == def_id && i["id"] != root_id && i["owner"]["kind"] == "model")
    {
        return Err(bad("tier fork requires an unselected sharing root"));
    }
    let member_ids = rows(&def["members"])?;
    if member_ids.is_empty() || member_ids.len() > 256 {
        return Err(bad("tier fork direct member count"));
    }
    let mut members = BTreeMap::new();
    for o in rows(&g["objects"])? {
        let id = str_key(o, "id")?;
        if o["mode"] != "definition_member"
            || o["owner"]["kind"] != "definition"
            || o["geometry"]["kind"] != "definition_entity"
            || o["geometry"]["entity"]["kind"] != "body"
        {
            return Err(bad(
                "tier proof needs complete direct rectangular definitions",
            ));
        }
        let b: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("tier source archive"))?;
        if members
            .insert(id, (str_key(&o["owner"], "id")?, bounds(&b)?))
            .is_some()
        {
            return Err(bad("duplicate native member"));
        }
    }
    let mut datum = [i64::MAX; 3];
    let mut high = [i64::MIN; 3];
    for id in member_ids {
        let id = id.as_str().ok_or_else(|| bad("member ID"))?;
        let (owner, (lo, hi)) = members
            .get(id)
            .ok_or_else(|| bad("nested/missing tier member"))?;
        if *owner != def_id {
            return Err(bad("tier member owner mismatch"));
        }
        for k in 0..3 {
            datum[k] = datum[k].min(lo[k]);
            high[k] = high[k].max(hi[k]);
        }
    }
    if diff(high, datum) != r.source_extent_mm {
        return Err(bad(
            "tier selected source extent differs from actual geometry",
        ));
    }
    if r.bottom_offset_mm == [0, 0]
        && r.top_offset_mm == [0, 0]
        && r.bottom_size_mm == r.source_extent_mm[..2]
        && r.top_size_mm == r.source_extent_mm[..2]
    {
        return Err(bad("tier deformation is a no-op"));
    }
    let mut source_objects = Vec::new();
    let mut new_objects = Vec::new();
    let mut seed = Vec::new();
    let mut mapped = BTreeMap::new();
    let new_def = fresh_id(r, "definition")?;
    for id in member_ids {
        let id = id.as_str().unwrap();
        let new = fresh_id(r, id)?;
        let shape = deform(r, datum, members[id].1)?;
        seed.push(AnalyticBody {
            id: format!("fork-{new}"),
            shape,
        });
        mapped.insert(id, shape);
        source_objects.push(id.to_owned());
        new_objects.push(new);
    }
    let ids: Vec<_> = std::iter::once(&new_def)
        .chain(new_objects.iter())
        .collect();
    if ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        || ids.iter().any(|id| {
            rows(&h.cp["allocated_document"])
                .is_ok_and(|a| a.iter().any(|v| v.as_str() == Some(id.as_str())))
        })
    {
        return Err(bad("tier fresh identities already reserved"));
    }
    let mut old_solids = Vec::new();
    let mut new_solids = Vec::new();
    let mut world = Vec::new();
    let mut root_trans = BTreeMap::new();
    for i in rows(&g["instances"])? {
        let name = str_key(i, "name")?;
        let id = str_key(i, "id")?;
        let t = translation(i)?;
        if root_trans.insert(name, t).is_some() {
            return Err(bad("duplicate root name"));
        }
        let d = unique(&g["definitions"], "id", str_key(i, "definition")?)?;
        for m in rows(&d["members"])? {
            let mid = m.as_str().ok_or_else(|| bad("member identity"))?;
            let (owner, b) = members
                .get(mid)
                .ok_or_else(|| bad("nested/missing world member"))?;
            if *owner != str_key(d, "id")? {
                return Err(bad("world definition membership"));
            }
            let s = rect(*b);
            let shape = if id == root_id {
                *mapped.get(mid).ok_or_else(|| bad("mapped tier member"))?
            } else {
                s
            };
            let old = translate_shape(s, t)?;
            let next = translate_shape(shape, t)?;
            old_solids.push(old);
            new_solids.push(next);
            world.push(json!({"instance":name,"source_object":mid,"changed_root":id==root_id,"shape":next}));
        }
    }
    let mut old_voids = Vec::new();
    let mut new_voids = Vec::new();
    let mut voids = Vec::new();
    for v in rows(&h.candidate["world_protected_voids"])? {
        let key = str_key(v, "instance")?;
        let lo = mm(&v["bounds_mm"]["origin_mm"])?;
        let size = mm(&v["bounds_mm"]["size_mm"])?;
        let hi = add(lo, size)?;
        for x in lo.into_iter().chain(hi) {
            checked_grid(x)?;
        }
        let old = rect((lo, hi));
        let next = if key == r.instance {
            let tr = *root_trans
                .get(key)
                .ok_or_else(|| bad("void owner absent"))?;
            translate_shape(deform(r, datum, (diff(lo, tr), diff(hi, tr)))?, tr)?
        } else {
            old
        };
        old_voids.push(old);
        new_voids.push(next);
        voids.push(json!({"instance":key,"deformed":key==r.instance,"shape":next}));
    }
    if old_solids.len() != h.placed {
        return Err(bad("tier current material coverage differs"));
    }
    no_collision(&old_solids, &old_voids)?;
    no_collision(&new_solids, &new_voids)?;
    Ok(Prepared {
        root: root_id,
        def: def_id,
        new_def,
        seed,
        source_objects,
        new_objects,
        world,
        voids,
    })
}
fn expected_graph(h: &Head, p: &Prepared, seed_raw: &[u8]) -> Result<(Value, Value)> {
    verify_analytic_checkpoint(seed_raw, &p.seed)?;
    let cp: Value = serde_json::from_slice(seed_raw).map_err(|_| bad("tier seed cp"))?;
    let archives = raw_archives(&cp)?;
    if archives.len() != p.seed.len() {
        return Err(bad("tier seed inventory differs"));
    }
    let mut g = graph(&h.cp)?.clone();
    let mut def = unique(&g["definitions"], "id", &p.def)?.clone();
    let new_name = format!("{}-taper", str_key(&def, "name")?);
    def["id"] = json!(p.new_def);
    def["name"] = json!(new_name);
    def["members"] = json!(p.new_objects);
    let mut records = Vec::new();
    let mut new_rows = Vec::new();
    for ((old, new), seed) in p.source_objects.iter().zip(&p.new_objects).zip(&p.seed) {
        let o = unique(&g["objects"], "id", old)?;
        let old_body: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("tier old archive"))?;
        let raw = archives
            .get(&seed.id)
            .ok_or_else(|| bad("tier seed missing"))?;
        let mut replacement: Value =
            serde_json::from_str(raw).map_err(|_| bad("tier seed archive"))?;
        replacement["id"] = old_body["id"].clone();
        if super::super::incidence(&old_body)? != super::super::incidence(&replacement)? {
            return Err(bad("tier seed changes source topology incidence"));
        }
        let entity = json!({"kind":"body","archive":raw});
        records.push(json!({"source_object":old,"expected_entity":old_body["id"],"new_object":new,"replacement":entity}));
        let mut object = o.clone();
        object["id"] = json!(new);
        object["owner"] = json!({"kind":"definition","id":p.new_def});
        object["geometry"]["entity"] = entity;
        new_rows.push(object);
    }
    let root = g["instances"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|i| i["id"] == p.root))
        .ok_or_else(|| bad("selected root missing"))?;
    root["definition"] = json!(p.new_def);
    g["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("object table"))?
        .extend(new_rows);
    g["definitions"]
        .as_array_mut()
        .ok_or_else(|| bad("definition table"))?
        .push(def);
    let command = json!({"type":"document_edit","edit":{"kind":"block","edit":{"operation":"fork_selected_instances","forks":[{"root":p.root,"expected_definition":p.def,"new_definition":p.new_def,"new_name":new_name,"members":records}]}}});
    Ok((g, command))
}
fn verify_successor(h: &Head, p: &Prepared, expected: &Value, b: &Value) -> Result<()> {
    if b["revision"].as_u64() != h.cp["revision"].as_u64().and_then(|r| r.checked_add(1))
        || graph(b)? != expected
    {
        return Err(bad("tier successor graph or revision differs"));
    }
    let mut old = h.cp.clone();
    let prior = rows(&old["allocated_document"])?;
    let mut ids = prior
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("reservation ID"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if ids.len() != prior.len() {
        return Err(bad("duplicate reserved ID"));
    }
    ids.insert(p.new_def.clone());
    ids.extend(p.new_objects.iter().cloned());
    old["allocated_document"] = json!(ids);
    super::super::component_refinement::verify_atomic_transition(&old, b, expected)
}

fn run_seed(bodies: &[AnalyticBody], native: &Path, pin: &str, out: &Path) -> Result<Value> {
    if bodies.is_empty() || bodies.len() > 256 || out.exists() {
        return Err(bad("bounded fresh tier seed required"));
    }
    // Native CLI's 256 command bound remains; keep one body creation and its
    // edits in the same private batch, never expose an unfinished geometry.
    let mut batches = Vec::<(Vec<Value>, usize)>::new();
    let mut cmds = Vec::new();
    let mut count = 0;
    for b in bodies {
        let c = authored_commands(b)?;
        if cmds.len() + c.len() > 256 {
            batches.push((std::mem::take(&mut cmds), count));
        }
        cmds.extend(c);
        count += 1;
    }
    if !cmds.is_empty() {
        batches.push((cmds, count));
    }
    fs::create_dir(out).map_err(|_| bad("fresh tier seed directory"))?;
    let mut prev = None::<PathBuf>;
    let mut revision = 0usize;
    let mut last_bytes = Vec::new();
    let mut actual = Vec::new();
    let mut prior_archives = BTreeMap::<String, String>::new();
    for (i, (cmd, count)) in batches.iter().enumerate() {
        let batch = out.join(format!("tier-seed-{i:03}.batch.json"));
        json_new(
            &batch,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":cmd}),
        )?;
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("native seed carrier changed"));
        }
        let next = out.join(format!("tier-seed-{i:03}.checkpoint.json"));
        let r = execute_stage(native, out, &batch, prev.as_deref(), &next, i)?;
        if r["ok"] != true
            || r["base_revision"] != revision
            || r["revision"] != revision + cmd.len()
            || r["body_count"] != *count
            || r["changed_count"] != cmd.len()
        {
            return Err(bad("native tier seed batch receipt differs"));
        }
        revision += cmd.len();
        last_bytes = read_bounded(&next, MAX_CP)?;
        actual = verify_analytic_checkpoint(&last_bytes, &bodies[..*count])?;
        let cp: Value =
            serde_json::from_slice(&last_bytes).map_err(|_| bad("tier seed checkpoint"))?;
        let now = raw_archives(&cp)?;
        if prior_archives.iter().any(|(k, v)| now.get(k) != Some(v)) {
            return Err(bad("previous tier seed archive changed"));
        }
        prior_archives = now;
        prev = Some(next);
    }
    write_new(&out.join("master.checkpoint.json"), &last_bytes)?;
    Ok(
        json!({"schema":"tomoai.analytic-native-run/1","checkpoint":"master.checkpoint.json","checkpoint_sha256":digest(&last_bytes),"native_revision":revision,"native_invocations":batches.len(),"actual_solids":actual,"actual_geometry_generated":true,"project_write_authorized":false,"verification_scope":"isolated_native_body_archives","model_calls":0}),
    )
}

pub(super) fn inspect(h: &Head) -> Result<Value> {
    let g = graph(&h.cp)?;
    let inventory = (|| -> Result<Vec<Value>> {
        if h.candidate.get("spatial_scope_receipt").is_some()
            || g["unit_system"] != 4
            || g["metres_per_unit"] != 1.
            || !rows(&g["source_omissions"])?.is_empty()
        {
            return Err(bad("requires complete metric rectangular tier scope"));
        }
        let mut members = BTreeMap::new();
        for o in rows(&g["objects"])? {
            if o["owner"]["kind"] != "definition"
                || o["mode"] != "definition_member"
                || o["geometry"]["kind"] != "definition_entity"
                || o["geometry"]["entity"]["kind"] != "body"
            {
                return Err(bad("tier inspection needs direct rectangular leaves"));
            }
            let body: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
                .map_err(|_| bad("tier body archive"))?;
            let id = str_key(o, "id")?;
            if members
                .insert(id, (str_key(&o["owner"], "id")?, bounds(&body)?, o))
                .is_some()
            {
                return Err(bad("duplicate tier member"));
            }
        }
        let roots = rows(&g["instances"])?;
        for root in roots {
            translation(root)?;
        }
        for v in rows(&h.candidate["world_protected_voids"])? {
            let lo = mm(&v["bounds_mm"]["origin_mm"])?;
            let hi = add(lo, mm(&v["bounds_mm"]["size_mm"])?)?;
            for x in lo.into_iter().chain(hi) {
                checked_grid(x)?;
            }
        }
        let mut result = Vec::new();
        for root in roots {
            let id = str_key(root, "id")?;
            let name = str_key(root, "name")?;
            let d = unique(&g["definitions"], "id", str_key(root, "definition")?)?;
            if !roots
                .iter()
                .any(|i| i["id"] != id && i["definition"] == d["id"])
            {
                continue;
            }
            if super::super::visible_layer(g, &root["layer"]).is_err() {
                continue;
            }
            let m = rows(&d["members"])?;
            if m.is_empty() || m.len() > 256 {
                continue;
            }
            let mut lo = [i64::MAX; 3];
            let mut hi = [i64::MIN; 3];
            let mut allowed = true;
            for v in m {
                let obj = v.as_str().ok_or_else(|| bad("tier member ID"))?;
                let (owner, (a, b), o) =
                    members.get(obj).ok_or_else(|| bad("tier member absent"))?;
                if *owner != str_key(d, "id")?
                    || super::super::visible_layer(g, &o["layer"]).is_err()
                {
                    allowed = false;
                    break;
                }
                for k in 0..3 {
                    lo[k] = lo[k].min(a[k]);
                    hi[k] = hi[k].max(b[k]);
                }
            }
            if !allowed {
                continue;
            }
            let origin = add(lo, translation(root)?)?;
            let end = add(hi, translation(root)?)?;
            let voids = rows(&h.candidate["world_protected_voids"])?
                .iter()
                .filter(|v| v["instance"] == name)
                .count();
            result.push(json!({"prototype":str_key(d,"name")?,"instance":name,"source_extent_mm":diff(hi,lo),"member_count":m.len(),"owned_void_count":voids,"world_origin_mm":origin,"world_bounds_mm":{"min_mm":origin,"max_mm":end}}));
        }
        Ok(result)
    })();
    let (admitted, reason, tiers) = match inventory {
        Ok(a) => (!a.is_empty(), None, a),
        Err(e) => (false, Some(e.message), Vec::new()),
    };
    Ok(
        json!({"schema":"tomoai.component-tier-controls/1","receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"admitted":admitted,"reason":reason,"tier_taper_controls":tiers,"native_grid_mm":125,"execution_authorized":false}),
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
    let r: Request = serde_json::from_value(value).map_err(|_| bad("typed tier taper request"))?;
    let h = load_chain(draft, previous)?;
    let p = prepare(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh tier successor directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("tier destination"))?;
    json_new(&dir.join("request.json"), &json!(r))?;
    let seed_report = run_seed(&p.seed, native, pin, &dir.join("seed"))?;
    let seed_raw = read_bounded(&dir.join("seed/master.checkpoint.json"), MAX_CP)?;
    let (expected, command) = expected_graph(&h, &p, &seed_raw)?;
    let source = dir.join("source.checkpoint.json");
    write_new(&source, &h.cp_raw)?;
    let batch = dir.join("tier-fork.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]}),
    )?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("tier carrier changed"));
    }
    let successor = dir.join("successor.checkpoint.json");
    let native_report = execute_stage(native, &dir, &batch, Some(&source), &successor, 1)?;
    if native_report["ok"] != true
        || native_report["base_revision"] != r.revision
        || native_report["revision"].as_u64() != r.revision.checked_add(1)
    {
        return Err(bad("native tier fork receipt differs"));
    }
    let bytes = read_bounded(&successor, MAX_CP)?;
    let cp: Value = serde_json::from_slice(&bytes).map_err(|_| bad("tier successor cp"))?;
    verify_successor(&h, &p, &expected, &cp)?;
    verify_all_pins(&h.pins)?;
    let receipt = json!({"schema":"tomoai.component-tier-taper-result/1","state":"isolated_same_history_tier_fork_verified",
        "request":r,"source_receipt_sha256":h.receipt_sha,"source_checkpoint_sha256":h.cp_sha,"source_revision":r.revision,"successor_revision":cp["revision"],"successor_checkpoint_sha256":digest(&bytes),"native_cli_sha256":pin,
        "selected_root_id":p.root,"original_definition_id":p.def,"new_definition_id":p.new_def,
        "source_member_ids":p.source_objects,"new_member_ids":p.new_objects,"seed":seed_report,
        "world_occurrences_checked":p.world.len(),"protected_voids_checked":p.voids.len(),"world_components":p.world,"world_protected_voids":p.voids,
        "world_material_method":"exact_integer_convex_polyhedron_sat_on_native_lattice","no_positive_material_overlap_verified":true,"protected_void_coverage_verified":true,
        "unselected_roots_and_original_geometry_preserved":true,"native_undo_steps":1,"single_undo":true,
        "native_group_and_material_preserved":true,"old_rectangle_chain_continuation_supported":false,"new_full_document_generated":false,
        "source_binding":h.binding,"structural_verified":false,"support_contacts_verified":false,"source_fidelity_verified":false,"project_write_authorized":false});
    json_new(&dir.join("result.json"), &receipt)?;
    Ok(receipt)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let p = |key: &str, role: &str, origin: Mm, size: Mm, material: &str| json!({"key":key,"role":role,"rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"material":material,"basis":"explicit_concept_assumption","photo_region_note":"Generic conceptual component; not measured."});
        json!({"schema":"tomoai.component-layout/1","units":"mm","destination":"new_isolated_checkpoint","building_key":"tier-fixture","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,170,160]},{"key":"glass","rgb":[100,155,190]}],
            "prototypes":[{"key":"tier","extent_mm":[4000,4000,4000],"parts":[
            p("deck","floor",[0,0,0],[4000,4000,1000],"stone"),
            p("col-a","pilotis",[0,0,1000],[1000,1000,3000],"stone"),
            p("col-b","pilotis",[3000,0,1000],[1000,1000,3000],"stone"),
            p("col-c","pilotis",[0,3000,1000],[1000,1000,3000],"stone"),
            p("col-d","pilotis",[3000,3000,1000],[1000,1000,3000],"stone"),
            p("glass","glazing",[1000,0,1000],[2000,1000,2000],"glass")],
            "protected_voids":[{"origin_mm":[1000,1000,1000],"size_mm":[2000,2000,3000]}]}],
            "instances":[{"key":"tier-a","prototype":"tier","group":"level-a","origin_mm":[0,0,0]},{"key":"tier-b","prototype":"tier","group":"level-b","origin_mm":[6000,0,0]}]})
    }
    #[test]
    fn common_section_mapping_exact_and_rejects_fractional_lattice() {
        let r = Request {
            schema: SCHEMA.into(),
            receipt_sha256: String::new(),
            checkpoint_sha256: String::new(),
            revision: 0,
            prototype: "tier".into(),
            instance: "tier-a".into(),
            source_extent_mm: [4000; 3],
            bottom_offset_mm: [0; 2],
            bottom_size_mm: [4000; 2],
            top_offset_mm: [1000; 2],
            top_size_mm: [2000; 2],
            deform_owned_voids: true,
        };
        assert_eq!(
            deform(&r, [0; 3], ([0, 0, 1000], [1000, 1000, 4000])).unwrap(),
            AnalyticShape::RectangularLoft {
                origin_mm: [250, 250, 1000],
                bottom_size_mm: [875, 875],
                top_offset_mm: [750, 750],
                top_size_mm: [500, 500],
                height_mm: 3000
            }
        );
        assert!(deform(&r, [0; 3], ([0, 0, 500], [500, 500, 4000])).is_err());
        assert!(deform(&r, [0; 3], ([0, 0, -125], [1000, 1000, 4000])).is_err());
    }
    #[test]
    #[ignore = "requires pinned actual native CLI and fresh root, no provider"]
    fn actual_selected_tier_fork_keeps_sibling_and_undo_redo() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let dir = PathBuf::from(std::env::var_os("TOMOAI_TIER_TAPER_OUT").unwrap());
        fs::create_dir(&dir).unwrap();
        let raw = encode(&fixture()).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let source = dir.join("original");
        super::super::super::run_agent_draft(&candidate, &binding, &native, &pin, &source).unwrap();
        let h = load_chain(&source, &[]).unwrap();
        let r = Request {
            schema: SCHEMA.into(),
            receipt_sha256: h.receipt_sha.clone(),
            checkpoint_sha256: h.cp_sha.clone(),
            revision: h.cp["revision"].as_u64().unwrap(),
            prototype: "tier".into(),
            instance: "tier-a".into(),
            source_extent_mm: [4000; 3],
            bottom_offset_mm: [0; 2],
            bottom_size_mm: [4000; 2],
            top_offset_mm: [1000; 2],
            top_size_mm: [2000; 2],
            deform_owned_voids: true,
        };
        let prepared = prepare(&h, &r).unwrap();
        assert_eq!(prepared.seed.len(), 6);
        assert_eq!(prepared.world.len(), 12);
        assert_eq!(prepared.voids.len(), 2);
        let mut wrong = r.clone();
        wrong.top_size_mm[0] = 1875;
        assert!(prepare(&h, &wrong).is_err());
        let mut wrong = r.clone();
        wrong.top_offset_mm = [6000, 0];
        assert!(prepare(&h, &wrong).is_err());
        let mut stale = r.clone();
        stale.revision += 1;
        assert!(prepare(&h, &stale).is_err());
        let out = dir.join("successor");
        let receipt = super::super::run_chain_local(
            &encode(&json!(r)).unwrap(),
            &source,
            &[],
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(receipt["native_undo_steps"], 1);
        assert_eq!(receipt["world_occurrences_checked"], 12);
        let cp: Value = serde_json::from_slice(
            &read_bounded(&out.join("successor.checkpoint.json"), MAX_CP).unwrap(),
        )
        .unwrap();
        let undo = dir.join("undo.batch.json");
        json_new(&undo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":cp["revision"],"commands":[{"type":"undo"}]})).unwrap();
        let undone = dir.join("undo.checkpoint.json");
        execute_stage(
            &native,
            &dir,
            &undo,
            Some(&out.join("successor.checkpoint.json")),
            &undone,
            10,
        )
        .unwrap();
        let u: Value = serde_json::from_slice(&read_bounded(&undone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&u).unwrap(), graph(&h.cp).unwrap());
        let redo = dir.join("redo.batch.json");
        json_new(&redo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":u["revision"],"commands":[{"type":"redo"}]})).unwrap();
        let redone = dir.join("redo.checkpoint.json");
        execute_stage(&native, &dir, &redo, Some(&undone), &redone, 11).unwrap();
        let v: Value = serde_json::from_slice(&read_bounded(&redone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&v).unwrap(), graph(&cp).unwrap());
        assert_eq!(
            read_bounded(&source.join("document/master.checkpoint.json"), MAX_CP).unwrap(),
            h.cp_raw
        );
    }
    fn many_fixture() -> Value {
        let mut v = fixture();
        let p = |key: &str, role: &str, origin: Mm, size: Mm, material: &str, repeats: Value| json!({"key":key,"role":role,"rect":{"origin_mm":origin,"size_mm":size},"repeats":repeats,"material":material,"basis":"explicit_concept_assumption","photo_region_note":"Generic conceptual repeated tier member; not measured."});
        v["prototypes"][0]["extent_mm"] = json!([24000, 24000, 4000]);
        v["prototypes"][0]["parts"] = json!([
            p(
                "deck",
                "floor",
                [0, 0, 0],
                [24000, 24000, 1000],
                "stone",
                json!([])
            ),
            p(
                "columns",
                "pilotis",
                [2000, 2000, 1000],
                [1000, 1000, 3000],
                "stone",
                json!([{"axis":0,"count":11,"pitch_mm":2000},{"axis":1,"count":11,"pitch_mm":2000}])
            ),
            p(
                "glass-a",
                "glazing",
                [2000, 0, 1000],
                [8000, 1000, 2000],
                "glass",
                json!([])
            ),
            p(
                "glass-b",
                "glazing",
                [14000, 0, 1000],
                [8000, 1000, 2000],
                "glass",
                json!([])
            ),
            p(
                "rear-beam",
                "other",
                [0, 23000, 3000],
                [24000, 1000, 1000],
                "stone",
                json!([])
            )
        ]);
        v["prototypes"][0]["protected_voids"] =
            json!([{"origin_mm":[0,1000,1000],"size_mm":[1000,1000,3000]}]);
        v["instances"][1]["origin_mm"] = json!([30000, 0, 0]);
        v
    }
    #[test]
    #[ignore = "125 member actual native selected fork, requires pinned CLI"]
    fn actual_125_member_tier_fork_batches_seeds_one_history() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_TIER_MANY_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&many_fixture()).unwrap();
        let plan = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&plan).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::run_agent_draft(&plan, &binding, &native, &pin, &draft).unwrap();
        let controls = super::super::inspect_taper_tiers(&draft, &[]).unwrap();
        assert_eq!(controls["admitted"], true);
        assert_eq!(controls["tier_taper_controls"].as_array().unwrap().len(), 2);
        assert_eq!(controls["tier_taper_controls"][0]["member_count"], 125);
        let r = json!({"schema":SCHEMA,"receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"prototype":"tier","instance":"tier-a","source_extent_mm":[24000,24000,4000],"bottom_offset_mm":[0,0],"bottom_size_mm":[24000,24000],"top_offset_mm":[6000,6000],"top_size_mm":[12000,12000],"deform_owned_voids":true});
        let out = root.join("successor");
        let receipt = super::super::run_chain_local(
            &encode(&r).unwrap(),
            &draft,
            &[],
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(receipt["source_member_ids"].as_array().unwrap().len(), 125);
        assert_eq!(receipt["world_occurrences_checked"], 250);
        assert_eq!(receipt["protected_voids_checked"], 2);
        assert!(receipt["seed"]["native_invocations"].as_u64().unwrap() > 1);
        assert_eq!(receipt["native_undo_steps"], 1);
        let h = load_chain(&draft, &[]).unwrap();
        let cp: Value = serde_json::from_slice(
            &read_bounded(&out.join("successor.checkpoint.json"), MAX_CP).unwrap(),
        )
        .unwrap();
        let undo = root.join("undo.batch.json");
        json_new(&undo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":cp["revision"],"commands":[{"type":"undo"}]})).unwrap();
        let undone = root.join("undo.checkpoint.json");
        execute_stage(
            &native,
            &root,
            &undo,
            Some(&out.join("successor.checkpoint.json")),
            &undone,
            10,
        )
        .unwrap();
        let u: Value = serde_json::from_slice(&read_bounded(&undone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&u).unwrap(), graph(&h.cp).unwrap());
        let redo = root.join("redo.batch.json");
        json_new(&redo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":u["revision"],"commands":[{"type":"redo"}]})).unwrap();
        let redone = root.join("redo.checkpoint.json");
        execute_stage(&native, &root, &redo, Some(&undone), &redone, 11).unwrap();
        let v: Value = serde_json::from_slice(&read_bounded(&redone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&v).unwrap(), graph(&cp).unwrap());
    }
}
