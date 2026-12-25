//! Explicit nominal concept reconstruction of a unique existing tier definition.
//! New raw geometry is verified before any native graph edit; unrelated graph
//! rows and historical source bytes are retained. Not a surveyed deformation.
use super::*;
use crate::{
    raw_rect_loft::{from_native_archive, integer_mm_error_upper, mapped_mm_error_upper, RawLoft},
    tier_nominal::Sections,
};
const SCHEMA: &str = "tomoai.component-tier-nominal-reconstruct/1";
const PROFILE_SCHEMA: &str = "tomoai.component-tier-world-profile/1";
#[path = "nominal_profile.rs"]
mod nominal_profile;
pub(super) use nominal_profile::run_profile;
pub(crate) use nominal_profile::{
    bind_profile_storey_choice, profile_storey_agent_controls, replay_profile_storey_successor,
    run_profile_storey_verified,
};
pub(crate) use nominal_profile::{
    inspect_world_profile_successor, load_world_profile_successor, recover_world_profile,
    VerifiedWorldProfile,
};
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
    selected_nominal_concept_reconstruction: bool,
}
#[derive(Clone)]
struct Seed {
    id: String,
    object: Option<String>,
    lo: Mm,
    hi: Mm,
}
struct Prepared {
    root: String,
    definition: String,
    sections: Sections,
    seeds: Vec<Seed>,
    old_error_upper: f64,
    root_translation: [f64; 3],
    root_nominal_error_upper: f64,
}
fn unique<'a>(v: &'a Value, k: &str, name: &str) -> Result<&'a Value> {
    let mut it = rows(v)?.iter().filter(|x| x[k] == name);
    let a = it.next().ok_or_else(|| bad("nominal tier row missing"))?;
    if it.next().is_some() {
        return Err(bad("ambiguous nominal tier row"));
    }
    Ok(a)
}
fn diff(a: Mm, b: Mm) -> Mm {
    std::array::from_fn(|k| a[k] - b[k])
}
fn tx(i: &Value) -> Result<[f64; 3]> {
    if i["owner"]["kind"] != "model"
        || i["mode"] != "normal"
        || i["native_transform"] != i["metre_transform"]
    {
        return Err(bad("nominal tier requires direct metric roots"));
    }
    let t = rows(&i["metre_transform"])?;
    if t.len() != 4
        || t.iter()
            .any(|r| !r.as_array().is_some_and(|a| a.len() == 4))
        || (0..4).any(|r| {
            (0..4).any(|c| {
                (c < 3 || r == 3) && t[r][c].as_f64() != Some(if c == r { 1. } else { 0. })
            })
        })
    {
        return Err(bad("nominal tier requires translation-only root"));
    }
    let f = |i: usize| {
        t[i][3]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| bad("nonfinite native root translation"))
    };
    Ok([f(0)?, f(1)?, f(2)?])
}
fn body(o: &Value) -> Result<Value> {
    if o["owner"]["kind"] != "definition"
        || o["mode"] != "definition_member"
        || o["geometry"]["kind"] != "definition_entity"
        || o["geometry"]["entity"]["kind"] != "body"
    {
        return Err(bad("nominal tier requires complete direct body leaves"));
    }
    serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
        .map_err(|_| bad("nominal tier body archive"))
}
/// Keep the approved recipe dimensions, not a new rounding of raw geometry.
/// Current rectangle successor controls supersede the original body rows.
fn nominal_bounds(h: &Head, id: &str) -> Result<(Mm, Mm)> {
    let (lo, size) = if let Some(c) = h.controls.iter().find(|c| c["body_id"] == id) {
        (mm(&c["staged_origin_mm"])?, mm(&c["size_mm"])?)
    } else {
        let c = unique(&h.candidate["assembly_plan"]["components"], "id", id)?;
        let mut sizes = rows(&h.candidate["world_components"])?
            .iter()
            .filter(|x| x["definition_body"] == id)
            .map(|x| mm(&x["bounds_mm"]["size_mm"]));
        let size = sizes
            .next()
            .ok_or_else(|| bad("source nominal size absent"))??;
        for s in sizes {
            if s? != size {
                return Err(bad("source member nominal size varies by occurrence"));
            }
        }
        (mm(&c["origin_mm"])?, size)
    };
    if size.iter().any(|&x| x <= 0) {
        return Err(bad("nominal source rectangle collapsed"));
    }
    Ok((lo, add(lo, size)?))
}
fn source_member(h: &Head, o: &Value) -> Result<(String, Mm, Mm, f64)> {
    let b = body(o)?;
    let id = str_key(&b, "id")?.to_owned();
    let (lo, hi) = nominal_bounds(h, &id)?;
    let (a, z) = old_bounds(&b)?;
    let mut error = 0f64;
    for k in 0..3 {
        error = error.max(integer_mm_error_upper([a[k].0, a[k].1, 0.], lo[k])?);
        error = error.max(integer_mm_error_upper([z[k].0, z[k].1, 0.], hi[k])?);
    }
    // load_chain already verifies source receipt and body archives; this
    // disclosure records the residual instead of declaring raw==nominal.
    from_native_archive(&b, [0.; 3])?;
    Ok((id, lo, hi, error))
}
fn prepare(h: &Head, r: &Request) -> Result<Prepared> {
    if r.schema != SCHEMA
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
        || !r.deform_owned_voids
        || !r.selected_nominal_concept_reconstruction
    {
        return Err(bad(
            "nominal reconstruction needs current pinned selected concept approval",
        ));
    }
    if h.candidate.get("spatial_scope_receipt").is_some() {
        return Err(bad(
            "nominal tier cannot silently revise a spatial-scope certificate",
        ));
    }
    let g = graph(&h.cp)?;
    if g["unit_system"] != 4
        || g["metres_per_unit"] != 1.
        || !rows(&g["source_omissions"])?.is_empty()
    {
        return Err(bad("nominal tier needs complete metre graph"));
    }
    let root = unique(&g["instances"], "name", &r.instance)?;
    let def = unique(&g["definitions"], "id", str_key(root, "definition")?)?;
    if def["name"] != r.prototype
        || rows(&g["instances"])?
            .iter()
            .filter(|i| i["definition"] == def["id"])
            .count()
            != 1
    {
        return Err(bad(
            "nominal edit requires selected unique current direct definition",
        ));
    }
    super::super::visible_layer(g, &root["layer"])?;
    let root_translation = tx(root)?;
    let p = unique(
        &h.candidate["document_manifest_template"]["prototypes"],
        "key",
        &r.prototype,
    )?;
    let original = unique(&p["instances"], "key", &r.instance)?;
    let nominal_translation = mm(&original["translation_mm"])?;
    if (0..3).any(|k| root_translation[k] != nominal_translation[k] as f64 / 1000.) {
        return Err(bad(
            "actual root translation differs from pinned nominal source",
        ));
    }
    let ids = rows(&def["members"])?;
    if ids.is_empty() || ids.len() > 256 {
        return Err(bad("bounded complete selected definition required"));
    }
    let mut datum = [i64::MAX; 3];
    let mut max = [i64::MIN; 3];
    let mut seeds = Vec::new();
    let mut error = 0f64;
    for id in ids {
        let id = id.as_str().ok_or_else(|| bad("member ID"))?;
        let o = unique(&g["objects"], "id", id)?;
        if o["owner"]["id"] != def["id"] {
            return Err(bad("foreign tier member"));
        }
        super::super::visible_layer(g, &o["layer"])?;
        let (body, lo, hi, e) = source_member(h, o)?;
        for k in 0..3 {
            datum[k] = datum[k].min(lo[k]);
            max[k] = max[k].max(hi[k]);
        }
        error = error.max(e);
        seeds.push(Seed {
            id: body,
            object: Some(id.into()),
            lo: add(lo, nominal_translation)?,
            hi: add(hi, nominal_translation)?,
        });
    }
    if diff(max, datum) != r.source_extent_mm {
        return Err(bad("nominal current tier extent changed"));
    }
    let sections = Sections {
        datum_mm: add(datum, nominal_translation)?,
        source_extent_mm: r.source_extent_mm,
        bottom_offset_mm: r.bottom_offset_mm,
        bottom_size_mm: r.bottom_size_mm,
        top_offset_mm: r.top_offset_mm,
        top_size_mm: r.top_size_mm,
    };
    sections.validate()?;
    if r.bottom_offset_mm == [0, 0]
        && r.top_offset_mm == [0, 0]
        && r.bottom_size_mm == r.source_extent_mm[..2]
        && r.top_size_mm == r.source_extent_mm[..2]
    {
        return Err(bad("nominal tier edit is a no-op"));
    }
    for (i, v) in rows(&h.candidate["world_protected_voids"])?
        .iter()
        .enumerate()
    {
        if v["instance"] != r.instance {
            continue;
        }
        let o = mm(&v["bounds_mm"]["origin_mm"])?;
        let hi = add(o, mm(&v["bounds_mm"]["size_mm"])?)?;
        let id = format!("tier-nominal-void-{i}");
        if seeds.iter().any(|s| s.id == id) {
            return Err(bad("private void seed ID collision"));
        }
        seeds.push(Seed {
            id,
            object: None,
            lo: o,
            hi,
        });
    }
    let root_error = (0..3)
        .map(|i| integer_mm_error_upper([root_translation[i], 0., 0.], nominal_translation[i]))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .fold(0., f64::max);
    Ok(Prepared {
        root: str_key(root, "id")?.into(),
        definition: str_key(def, "id")?.into(),
        sections,
        seeds,
        old_error_upper: error,
        root_translation,
        root_nominal_error_upper: root_error,
    })
}
fn planned_seed_batches(p: &Prepared) -> Result<Vec<(Vec<Value>, usize)>> {
    let mut batches = Vec::<(Vec<Value>, usize)>::new();
    let mut cmds = Vec::new();
    let mut count = 0;
    for s in &p.seeds {
        let mut c = p.sections.commands(&s.id, s.lo, s.hi)?;
        // Native root translation remains unchanged. Store new canonical world
        // station geometry in the local vertices and move body by exactly -R.
        // The two independent raw translation factors cancel in world proof.
        if p.root_translation != [0.; 3] {
            let [x, y, z] = p.root_translation.map(|x| -x);
            c.push(json!({"type":"move","body":s.id,"world_displacement":{"x":x,"y":y,"z":z}}));
        }
        if cmds.len() + c.len() > 256 {
            batches.push((std::mem::take(&mut cmds), count));
        }
        cmds.extend(c);
        count += 1;
    }
    if !cmds.is_empty() {
        batches.push((cmds, count));
    }
    Ok(batches)
}
fn seed_report(
    p: &Prepared,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<(BTreeMap<String, String>, Value)> {
    let batches = planned_seed_batches(p)?;
    fs::create_dir(out).map_err(|_| bad("fresh nominal tier seed directory"))?;
    let mut prev = None::<PathBuf>;
    let mut rev = 0usize;
    let mut raw = BTreeMap::<String, String>::new();
    let mut bytes = Vec::new();
    for (i, (cmd, count)) in batches.iter().enumerate() {
        let batch = out.join(format!("nominal-{i:03}.batch.json"));
        json_new(
            &batch,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":cmd}),
        )?;
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("nominal seed native carrier changed"));
        }
        let cp = out.join(format!("nominal-{i:03}.checkpoint.json"));
        let r = execute_stage(native, out, &batch, prev.as_deref(), &cp, i)?;
        if r["ok"] != true
            || r["base_revision"] != rev
            || r["revision"] != rev + cmd.len()
            || r["body_count"] != *count
            || r["changed_count"] != cmd.len()
        {
            return Err(bad("nominal seed carrier receipt mismatch"));
        }
        rev += cmd.len();
        bytes = read_bounded(&cp, MAX_CP)?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| bad("nominal seed cp"))?;
        let now = raw_archives(&v)?;
        if now.len() != *count
            || raw.iter().any(|(id, b)| now.get(id) != Some(b))
            || p.seeds[..*count].iter().any(|s| !now.contains_key(&s.id))
        {
            return Err(bad("nominal seed archive inventory changed"));
        }
        raw = now;
        prev = Some(cp);
    }
    write_new(&out.join("master.checkpoint.json"), &bytes)?;
    Ok((
        raw,
        json!({"checkpoint_sha256":digest(&bytes),"native_revision":rev,"native_invocations":batches.len(),"actual_body_count":p.seeds.len(),"material_bodies":p.seeds.iter().filter(|s|s.object.is_some()).count(),"private_void_witnesses":p.seeds.iter().filter(|s|s.object.is_none()).count()}),
    ))
}
fn endpoint_error(p: &Prepared, s: &Seed, b: &Value) -> Result<f64> {
    if xyz(&b["placement"]["origin"])? != p.root_translation.map(|x| -x) {
        return Err(bad(
            "nominal canonical world seed did not preserve exact cancelling root placement",
        ));
    }
    from_native_archive(b, [0.; 3])?;
    let mut error = 0f64;
    for &z in &[s.lo[2], s.hi[2]] {
        let ring = rows(&b["vertices"])?
            .iter()
            .filter(|p| p["position"]["z"].as_f64() == Some(z as f64 / 1000.))
            .collect::<Vec<_>>();
        if ring.len() != 4 {
            return Err(bad("nominal edit changed the declared z station"));
        }
        for axis in 0..2 {
            let key = if axis == 0 { "x" } else { "y" };
            let nums = ring
                .iter()
                .map(|v| {
                    v["position"][key]
                        .as_f64()
                        .ok_or_else(|| bad("native endpoint"))
                })
                .collect::<Result<Vec<_>>>()?;
            let lo = nums.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for (x, raw) in [(s.lo[axis], lo), (s.hi[axis], hi)] {
                let a = &p.sections;
                error = error.max(mapped_mm_error_upper(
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
    // This is the existing native metre modelling tolerance, expressed in
    // mm. It bounds fidelity to an explicitly nominal conceptual recipe;
    // it is NOT used to admit an actual material overlap or alter any point.
    if error > 1e-6 {
        return Err(bad(
            "native nominal endpoint deviation exceeds representation allowance",
        ));
    }
    Ok(error)
}
fn raw_void(lo: Mm, hi: Mm) -> Result<RawLoft> {
    let f = |x: i64| [x as f64 / 1000., 0., 0.];
    let z = [f(lo[2]), f(hi[2])];
    let a = [[f(lo[0]), f(hi[0])], [f(lo[1]), f(hi[1])]];
    RawLoft::new(z, [a, a])
}
fn prove(
    h: &Head,
    r: &Request,
    p: &Prepared,
    raw: &BTreeMap<String, String>,
) -> Result<(Value, Value, Value)> {
    prove_many(h, &[(r, p, raw)], false, false)
}
fn prove_many(
    h: &Head,
    selected: &[(&Request, &Prepared, &BTreeMap<String, String>)],
    multi: bool,
    concept_contact: bool,
) -> Result<(Value, Value, Value)> {
    let mut new_shapes = BTreeMap::<String, RawLoft>::new();
    let mut voids = Vec::new();
    let mut error = 0f64;
    let mut g = graph(&h.cp)?.clone();
    let mut definitions = Vec::new();
    let mut selected_roots = BTreeSet::new();
    let mut selected_names = BTreeSet::new();
    let mut selected_defs = BTreeSet::new();
    let mut old_error = 0f64;
    let mut root_error = 0f64;
    for (r, p, raw) in selected {
        if !selected_roots.insert(p.root.as_str())
            || !selected_defs.insert(p.definition.as_str())
            || !selected_names.insert(r.instance.as_str())
        {
            return Err(bad("duplicate selected profile root or definition"));
        }
        old_error = old_error.max(p.old_error_upper);
        root_error = root_error.max(p.root_nominal_error_upper);
        let mut edits = Vec::new();
        for s in &p.seeds {
            let archive = raw.get(&s.id).ok_or_else(|| bad("nominal seed absent"))?;
            let b: Value =
                serde_json::from_str(archive).map_err(|_| bad("nominal seed archive"))?;
            if b["id"] != s.id {
                return Err(bad("nominal seed identity"));
            }
            error = error.max(endpoint_error(p, s, &b)?);
            let shape = from_native_archive(&b, p.root_translation)?;
            if let Some(id) = &s.object {
                let o = g["objects"]
                    .as_array_mut()
                    .and_then(|a| a.iter_mut().find(|o| o["id"] == *id))
                    .ok_or_else(|| bad("nominal object absent"))?;
                let old = body(o)?;
                if super::super::incidence(&old)? != super::super::incidence(&b)? {
                    return Err(bad("nominal seed changes native body/topology identity"));
                }
                let replacement = json!({"kind":"body","archive":archive});
                edits.push(json!({"object":id,"expected_entity":s.id,"replacement":replacement}));
                o["geometry"]["entity"] = replacement;
                if new_shapes.insert(id.clone(), shape).is_some() {
                    return Err(bad("duplicate selected native member"));
                }
            } else {
                voids.push(shape);
            }
        }
        definitions
            .push(json!({"definition":p.definition,"expected_instances":[p.root],"members":edits}));
    }
    let source = graph(&h.cp)?;
    let mut others = Vec::new();
    let mut void_count = 0usize;
    for i in rows(&source["instances"])? {
        let id = str_key(i, "id")?;
        if selected_roots.contains(id) {
            continue;
        }
        let t = tx(i)?;
        let d = unique(&source["definitions"], "id", str_key(i, "definition")?)?;
        for m in rows(&d["members"])? {
            let mid = m.as_str().ok_or_else(|| bad("native world member"))?;
            let o = unique(&source["objects"], "id", mid)?;
            if o["owner"]["id"] != d["id"] {
                return Err(bad("native world membership differs"));
            }
            others.push((
                str_key(i, "name")?.to_owned(),
                mid.to_owned(),
                from_native_archive(&body(o)?, t)?,
            ));
        }
    }
    let new = new_shapes.iter().collect::<Vec<_>>();
    if new.len() + others.len() != h.placed {
        return Err(bad("nominal tier world occurrence coverage differs"));
    }
    for v in rows(&h.candidate["world_protected_voids"])? {
        void_count += 1;
        if selected_names.contains(str_key(v, "instance")?) {
            continue;
        }
        let lo = mm(&v["bounds_mm"]["origin_mm"])?;
        let hi = add(lo, mm(&v["bounds_mm"]["size_mm"])?)?;
        let shape = raw_void(lo, hi)?;
        for (_, s) in &new {
            if s.overlaps(&shape) {
                return Err(bad(
                    "nominal selected material intrudes fixed protected void",
                ));
            }
        }
    }
    let mut raw_positive_count = 0usize;
    let mut numerical_thickness_upper = 0f64;
    let mut classify = |a: &RawLoft, b: &RawLoft| -> bool {
        if !concept_contact {
            return a.overlaps(b);
        }
        match a.concept_interference(b) {
            crate::raw_rect_loft::ConceptInterference::Disjoint => false,
            crate::raw_rect_loft::ConceptInterference::NumericalContact { thickness_upper_mm } => {
                raw_positive_count += 1;
                numerical_thickness_upper = numerical_thickness_upper.max(thickness_upper_mm);
                false
            }
            crate::raw_rect_loft::ConceptInterference::Penetration => true,
        }
    };
    for i in 0..new.len() {
        let (_, s) = new[i];
        for (_, b) in &new[..i] {
            if classify(s, b) {
                return Err(bad(
                    "nominal selected native material overlaps another selected member",
                ));
            }
        }
        for (name, _, b) in &others {
            if classify(s, b) {
                return Err(bad(&format!(
                    "nominal selected native material overlaps untouched logical root {name}"
                )));
            }
        }
        for v in &voids {
            if s.overlaps(v) {
                return Err(bad(
                    "nominal selected material intrudes transformed protected void",
                ));
            }
        }
    }
    for (_, _, s) in &others {
        for v in &voids {
            if s.overlaps(v) {
                return Err(bad(
                    "untouched native material intrudes transformed protected void",
                ));
            }
        }
    }
    let operation = if multi {
        json!({"operation":"edit_definitions_geometries","definitions":definitions})
    } else {
        let mut row = definitions
            .pop()
            .ok_or_else(|| bad("selected definition absent"))?;
        row["operation"] = json!("edit_definition_geometries");
        row
    };
    let command = json!({"type":"document_edit","edit":{"kind":"block","edit":operation}});
    let proof = json!({"scope":"all actual selected materials and affected voids against actual current unselected rectangular leaves","method":"exact_binary64_expansion_open_z_interval","selected_member_count":new.len(),"untouched_occurrences":others.len(),"world_occurrences_checked":new.len()+others.len(),"selected_root_count":selected.len(),"protected_void_count":void_count,"positive_intersection_involving_selected":raw_positive_count,"concept_numerical_contact_enabled":concept_contact,"concept_numerical_contact_threshold_mm":if concept_contact {json!(0.000001)}else{Value::Null},"raw_positive_overlap_pair_count":raw_positive_count,"max_proven_interference_thickness_mm_upper_bound":numerical_thickness_upper,"material_overlap_above_concept_threshold_count":0,"strict_exact_zero_raw_overlap":raw_positive_count==0,"protected_void_raw_overlap_strict":true,"unchanged_unselected_pairs_not_recertified":true,"source_definition_nominal_endpoint_deviation_mm_upper_bound":old_error,"original_root_translation_nominal_deviation_mm_upper_bound":root_error,"new_world_nominal_endpoint_deviation_mm_upper_bound":error,"world_factorization":"native_local_world_station_vertices_plus_negative_root_placement_plus_original_root","nominal_reencoding_exact_claimed":false,"untouched_root_placement_unchanged":true});
    Ok((g, command, proof))
}

pub(super) fn inspect(h: &Head) -> Result<Value> {
    let g = graph(&h.cp)?;
    let mut result = Vec::new();
    if h.candidate.get("spatial_scope_receipt").is_none()
        && g["unit_system"] == 4
        && g["metres_per_unit"] == 1.
        && rows(&g["source_omissions"])?.is_empty()
    {
        let roots = rows(&g["instances"])?;
        for root in roots {
            let row = (|| -> Result<Option<Value>> {
                let def = unique(&g["definitions"], "id", str_key(root, "definition")?)?;
                if roots
                    .iter()
                    .filter(|i| i["definition"] == def["id"])
                    .count()
                    != 1
                {
                    return Ok(None);
                }
                let _ = tx(root)?;
                super::super::visible_layer(g, &root["layer"])?;
                let ids = rows(&def["members"])?;
                if ids.is_empty() || ids.len() > 256 {
                    return Ok(None);
                }
                let mut lo = [i64::MAX; 3];
                let mut hi = [i64::MIN; 3];
                let mut e = 0f64;
                for id in ids {
                    let id = id.as_str().ok_or_else(|| bad("tier member ID"))?;
                    let o = unique(&g["objects"], "id", id)?;
                    if o["owner"]["id"] != def["id"] {
                        return Ok(None);
                    }
                    super::super::visible_layer(g, &o["layer"])?;
                    let (_, a, b, error) = source_member(h, o)?;
                    for k in 0..3 {
                        lo[k] = lo[k].min(a[k]);
                        hi[k] = hi[k].max(b[k]);
                    }
                    e = e.max(error);
                }
                let proto = str_key(def, "name")?;
                let name = str_key(root, "name")?;
                let orig = unique(
                    &h.candidate["document_manifest_template"]["prototypes"],
                    "key",
                    proto,
                )?;
                let ir = unique(&orig["instances"], "key", name)?;
                let tr = mm(&ir["translation_mm"])?;
                let actual = tx(root)?;
                if (0..3).any(|k| actual[k] != tr[k] as f64 / 1000.) {
                    return Ok(None);
                }
                let vc = rows(&h.candidate["world_protected_voids"])?
                    .iter()
                    .filter(|v| v["instance"] == name)
                    .count();
                Ok(Some(
                    json!({"prototype":proto,"instance":name,"source_extent_mm":diff(hi,lo),"member_count":ids.len(),"owned_void_count":vc,"world_nominal_origin_mm":add(lo,tr)?,"world_nominal_bounds_mm":{"min_mm":add(lo,tr)?,"max_mm":add(hi,tr)?},"source_nominal_endpoint_deviation_mm_upper_bound":e,"selected_nominal_concept_reconstruction_required":true}),
                ))
            })();
            if let Ok(Some(row)) = row {
                result.push(row);
            }
        }
    }
    Ok(
        json!({"schema":"tomoai.component-tier-nominal-controls/1","receipt_sha256":h.receipt_sha,"checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"admitted":!result.is_empty(),"tier_nominal_controls":result,"full_raw_geometry_validation_required_before_edit":true,"execution_authorized":false}),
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
    let r: Request =
        serde_json::from_value(value).map_err(|_| bad("typed nominal tier request"))?;
    let h = load_chain(draft, previous)?;
    let p = prepare(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh nominal tier output"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("nominal tier output path"))?;
    json_new(&dir.join("request.json"), &json!(r))?;
    let (archive, seeds) = seed_report(&p, native, pin, &dir.join("seed"))?;
    let (expected, command, proof) = prove(&h, &r, &p, &archive)?;
    json_new(&dir.join("raw-proof.json"), &proof)?;
    let source = dir.join("source.checkpoint.json");
    write_new(&source, &h.cp_raw)?;
    let batch = dir.join("nominal-tier.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]}),
    )?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native atomic nominal carrier changed"));
    }
    let successor = dir.join("successor.checkpoint.json");
    let carrier = execute_stage(native, &dir, &batch, Some(&source), &successor, 1)?;
    if carrier["ok"] != true
        || carrier["base_revision"] != r.revision
        || carrier["revision"].as_u64() != r.revision.checked_add(1)
    {
        return Err(bad("nominal atomic tier carrier receipt differs"));
    }
    let bytes = read_bounded(&successor, MAX_CP)?;
    let cp: Value =
        serde_json::from_slice(&bytes).map_err(|_| bad("nominal successor checkpoint"))?;
    if graph(&cp)? != &expected || cp["revision"].as_u64() != r.revision.checked_add(1) {
        return Err(bad("nominal native successor graph differs"));
    }
    super::super::component_refinement::verify_atomic_transition(&h.cp, &cp, &expected)?;
    verify_all_pins(&h.pins)?;
    let receipt = json!({"schema":"tomoai.component-tier-nominal-reconstruct-result/1","state":"isolated_same_history_nominal_tier_verified","request":r,"source_binding":h.binding,"source_receipt_sha256":h.receipt_sha,"source_checkpoint_sha256":h.cp_sha,"successor_checkpoint_sha256":digest(&bytes),"source_revision":r.revision,"successor_revision":cp["revision"],"native_cli_sha256":pin,"seed":seeds,"raw_material_proof":proof,"world_occurrences_checked":proof["world_occurrences_checked"],"selected_root_id":p.root,"selected_definition_id":p.definition,"selected_identity_preserved":true,"all_other_native_rows_preserved":true,"native_undo_steps":1,"single_undo":true,"old_rectangle_chain_continuation_supported":false,"new_full_document_generated":false,"project_write_authorized":false,"source_fidelity_verified":false,"structural_verified":false,"support_contacts_verified":false});
    json_new(&dir.join("result.json"), &receipt)?;
    Ok(receipt)
}
#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> Value {
        let p = |key: &str, role: &str, o: Mm, s: Mm| json!({"key":key,"role":role,"rect":{"origin_mm":o,"size_mm":s},"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"Generic concept, not measured.","repeats":[]});
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"decimal-tier","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,180,170]}],
            "prototypes":[{"key":"tier","extent_mm":[4000,3000,4000],"parts":[p("deck","floor",[0,0,0],[4000,3000,240]),p("col","pilotis",[0,0,240],[240,240,3760]),p("glass","glazing",[240,0,240],[3520,240,3760])],"protected_voids":[{"origin_mm":[240,240,240],"size_mm":[3520,2520,3760]}]},
            {"key":"other","extent_mm":[1000,1000,1000],"parts":[p("body","wall",[0,0,0],[1000,1000,1000])],"protected_voids":[]}],
            "instances":[{"key":"tier-a","prototype":"tier","group":"tier-group","origin_mm":[0,0,0]},{"key":"other-a","prototype":"other","group":"other-group","origin_mm":[6000,0,0]}]})
    }
    fn request(h: &Head) -> Request {
        Request {
            schema: SCHEMA.into(),
            receipt_sha256: h.receipt_sha.clone(),
            checkpoint_sha256: h.cp_sha.clone(),
            revision: h.cp["revision"].as_u64().unwrap(),
            prototype: "tier".into(),
            instance: "tier-a".into(),
            source_extent_mm: [4000, 3000, 4000],
            bottom_offset_mm: [0, 0],
            bottom_size_mm: [4000, 3000],
            top_offset_mm: [500, 300],
            top_size_mm: [3000, 2400],
            deform_owned_voids: true,
            selected_nominal_concept_reconstruction: true,
        }
    }
    fn native() -> (PathBuf, String) {
        (
            PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap()),
            std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap(),
        )
    }
    #[test]
    #[ignore = "actual native nominal proof before atomic carrier, no model"]
    fn actual_unique_nominal_tier_prepares_complete_raw_verified_replacements() {
        let (native, pin) = native();
        let root = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_TIER_PREP_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&fixture()).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::run_agent_draft(&candidate, &binding, &native, &pin, &draft).unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let r = request(&h);
        let controls = inspect(&h).unwrap();
        assert_eq!(controls["admitted"], true);
        assert_eq!(
            controls["tier_nominal_controls"].as_array().unwrap().len(),
            2
        );
        let p = prepare(&h, &r).unwrap();
        assert_eq!(p.seeds.len(), 4);
        let mut denied = r.clone();
        denied.selected_nominal_concept_reconstruction = false;
        assert!(prepare(&h, &denied).is_err());
        let (archives, report) = seed_report(&p, &native, &pin, &root.join("seed")).unwrap();
        let (expected, command, proof) = prove(&h, &r, &p, &archives).unwrap();
        assert_eq!(proof["world_occurrences_checked"], 4);
        assert_eq!(proof["protected_void_count"], 1);
        assert_eq!(proof["positive_intersection_involving_selected"], 0);
        assert_eq!(
            command["edit"]["edit"]["members"].as_array().unwrap().len(),
            3
        );
        assert_eq!(expected["instances"], graph(&h.cp).unwrap()["instances"]);
        assert_eq!(
            expected["definitions"],
            graph(&h.cp).unwrap()["definitions"]
        );
        json_new(&root.join("request.json"), &json!(r)).unwrap();
        json_new(&root.join("seed-report.json"), &report).unwrap();
        json_new(&root.join("raw-proof.json"), &proof).unwrap();
        json_new(&root.join("atomic.batch.json"),&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":h.cp["revision"],"commands":[command]})).unwrap();
    }
    #[test]
    #[ignore = "requires new pinned native same-ID atomic definition geometry edit"]
    fn actual_unique_nominal_tier_same_ids_one_undo_redo() {
        let (native, pin) = native();
        let pre = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_TIER_PREP_OUT").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_TIER_FINAL_OUT").unwrap());
        let source = pre.join("original");
        let h = load_chain(&source, &[]).unwrap();
        let r = request(&h);
        let result = super::super::run_chain_local(
            &encode(&json!(r)).unwrap(),
            &source,
            &[],
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(result["selected_identity_preserved"], true);
        assert_eq!(result["native_undo_steps"], 1);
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
        assert_eq!(graph(&u).unwrap(), graph(&h.cp).unwrap());
        let redo = out.join("redo.batch.json");
        json_new(&redo,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":u["revision"],"commands":[{"type":"redo"}]})).unwrap();
        let redone = out.join("redo.checkpoint.json");
        execute_stage(&native, &out, &redo, Some(&undone), &redone, 11).unwrap();
        let v: Value = serde_json::from_slice(&read_bounded(&redone, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&v).unwrap(), graph(&cp).unwrap());
    }
    #[test]
    #[ignore = "read-only operator-selected existing nominal draft, no native mutation"]
    fn inspect_operator_selected_nominal_tiers_without_writes() {
        let source = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_EXISTING_DRAFT").unwrap());
        let cp = source.join("document/master.checkpoint.json");
        let before = digest(&read_bounded(&cp, MAX_CP).unwrap());
        let previous = std::env::var_os("TOMOAI_NOMINAL_EXISTING_PREVIOUS")
            .map(PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let previous_before = previous
            .iter()
            .map(|p| digest(&read_bounded(&p.join("successor.checkpoint.json"), MAX_CP).unwrap()))
            .collect::<Vec<_>>();
        let report = super::super::inspect_nominal_taper_tiers(&source, &previous).unwrap();
        for (p, pin) in previous.iter().zip(previous_before) {
            assert_eq!(
                digest(&read_bounded(&p.join("successor.checkpoint.json"), MAX_CP).unwrap()),
                pin
            );
        }
        assert_eq!(report["schema"], "tomoai.component-tier-nominal-controls/1");
        assert_eq!(digest(&read_bounded(&cp, MAX_CP).unwrap()), before);
        println!("{}", serde_json::to_string(&report).unwrap());
    }
    #[test]
    #[ignore = "actual native geometrically valid replacement, exact raw collision must reject before edit"]
    fn actual_nominal_seed_overlap_refuses_valid_native_shape() {
        let (native, pin) = native();
        let pre = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_TIER_PREP_OUT").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_TIER_NEG_OUT").unwrap());
        let h = load_chain(&pre.join("original"), &[]).unwrap();
        let mut r = request(&h);
        r.bottom_offset_mm = [6000, 0];
        r.top_offset_mm = [6500, 300];
        let p = prepare(&h, &r).unwrap();
        let (archives, report) = seed_report(&p, &native, &pin, &out).unwrap();
        assert_eq!(report["actual_body_count"], 4);
        let err = prove(&h, &r, &p, &archives).unwrap_err();
        assert!(err.message.contains("overlap"), "{}", err.message);
        assert!(!out.join("successor.checkpoint.json").exists());
    }
}
