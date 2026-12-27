//! Local, same-history revision of selected rectangular logical members.
//! Native seed archives are authoritative; model arguments contain only logical controls.
use super::*;
use resize_world::{add3, local, q3, translate, Span};

const SCHEMA: &str = "tomoai.grouped-member-revision/1";
const RESULT: &str = "tomoai.grouped-member-revision-result/1";
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    prototype: String,
    part: String,
    repeat_indices: Vec<usize>,
    // For each selected member; offsets relative to its current minimum.
    replacements: Vec<Part>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    #[serde(rename = "type")]
    kind: String,
    targets: Vec<Target>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    targets: Vec<Target>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    room_parameter_transition: Option<Value>,
}

fn box_archive(o: &Value) -> Result<Value> {
    if o["owner"]["kind"] != "definition"
        || o["mode"] != "definition_member"
        || o["geometry"]["kind"] != "definition_entity"
        || o["geometry"]["entity"]["kind"] != "body"
    {
        return Err(bad(
            "grouped revision requires editable direct rectangular definition members",
        ));
    }
    serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
        .map_err(|_| bad("grouped revision body archive"))
}
fn object<'a>(g: &'a Value, id: &str) -> Result<&'a Value> {
    rows(&g["objects"])?
        .iter()
        .find(|o| o["id"] == id)
        .ok_or_else(|| bad("current grouped member absent"))
}
fn current_row(
    g: &Value,
    o: &Value,
    proto: &str,
    part: &str,
    index: usize,
    role: &Value,
) -> Result<Value> {
    let b = box_archive(o)?;
    let (lo, hi) = local_box_bounds(&b)?;
    let frame = xyz(&b["placement"]["origin"])?;
    let mut l = [0; 3];
    let mut u = [0; 3];
    let mut f = [0; 3];
    for k in 0..3 {
        l[k] = canonical_mm_factor(lo[k])?;
        u[k] = canonical_mm_factor(hi[k])?;
        f[k] = canonical_mm_factor(frame[k])?;
    }
    let origin = add(l, f)?;
    let size = std::array::from_fn::<_, 3, _>(|k| u[k] - l[k]);
    let def = str_key(&o["owner"], "id")?;
    let roots = rows(&g["instances"])?
        .iter()
        .filter(|i| i["definition"] == def)
        .collect::<Vec<_>>();
    let first = roots
        .first()
        .ok_or_else(|| bad("grouped definition has no root"))?;
    translate(first)?;
    let mut tr = [0; 3];
    for k in 0..3 {
        tr[k] = canonical_mm_factor(
            first["metre_transform"][k][3]
                .as_f64()
                .ok_or_else(|| bad("root translation"))?,
        )?;
    }
    let instance_keys = roots
        .iter()
        .map(|i| str_key(i, "name"))
        .collect::<Result<Vec<_>>>()?;
    let groups = rows(&g["groups"])?
        .iter()
        .filter(|g| {
            g["members"]
                .as_array()
                .is_some_and(|m| roots.iter().any(|i| m.contains(&i["id"])))
        })
        .map(|g| str_key(g, "name"))
        .collect::<Result<Vec<_>>>()?;
    let palette = material::palette(g)?;
    let mat = palette
        .iter()
        .find(|m| m["id"] == o["material"])
        .ok_or_else(|| bad("grouped material missing"))?;
    Ok(
        json!({"prototype":proto,"part":part,"repeat_index":index,"role":role,"body_id":b["id"],"object_id":o["id"],"definition_id":def,"staged_origin_mm":origin,"size_mm":size,"first_world_origin_mm":add(origin,tr)?,"occurrence_count":roots.len(),"instance_keys":instance_keys,"groups":groups,"material":mat["name"]}),
    )
}
// Original order and claim IDs identify every repeat including ones omitted by
// the old single-member selector. Current archive, not old nominal size, is used.
pub(super) fn controls(h: &Head) -> Result<Vec<Value>> {
    let g = graph(&h.cp)?;
    let mut by_body = BTreeMap::new();
    for o in rows(&g["objects"])? {
        if let Ok(b) = box_archive(o) {
            by_body.insert(str_key(&b, "id")?.to_owned(), o);
        }
    }
    let components = rows(&h.candidate["assembly_plan"]["components"])?;
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for p in rows(&h.candidate["document_manifest_template"]["prototypes"])? {
        let proto = str_key(p, "key")?;
        let prefix = format!("p{}-{proto}-", proto.len());
        let mut by_part = BTreeMap::<String, Vec<&Value>>::new();
        for id in rows(&p["members"])? {
            let Some(c) = components.iter().find(|v| &v["id"] == id) else {
                continue;
            };
            let claims = rows(&c["claims"])?;
            if claims.len() != 1 {
                continue;
            }
            if let Some(part) = claims[0].as_str().and_then(|s| s.strip_prefix(&prefix)) {
                by_part.entry(part.to_owned()).or_default().push(c);
            }
        }
        for (part, cs) in by_part {
            for (idx, c) in cs.into_iter().enumerate() {
                if let Some(o) = by_body.get(str_key(c, "id")?) {
                    if let Ok(row) = current_row(g, o, proto, &part, idx, &c["role"]) {
                        seen.insert(str_key(&row, "object_id")?.to_owned());
                        result.push(row);
                    }
                }
            }
        }
    }
    // Earlier verified edits may have introduced new logical children.
    for c in &h.controls {
        let id = str_key(c, "object_id")?;
        if seen.contains(id) {
            continue;
        }
        if let Ok(o) = object(g, id) {
            if let Ok(row) = current_row(
                g,
                o,
                str_key(c, "prototype")?,
                str_key(c, "part")?,
                0,
                &c["role"],
            ) {
                result.push(row);
            }
        }
    }
    Ok(result)
}
pub(super) fn public_groups(rows: &[Value]) -> Vec<Value> {
    let mut groups = BTreeMap::<(String, String), (Value, Value, Vec<Value>)>::new();
    for r in rows {
        let key = (
            r["prototype"].as_str().unwrap_or("").to_owned(),
            r["part"].as_str().unwrap_or("").to_owned(),
        );
        groups.entry(key).or_insert_with(||(r["instance_keys"].clone(),r["groups"].clone(),Vec::new())).2.push(json!({"i":r["repeat_index"],"origin_mm":r["first_world_origin_mm"],"size_mm":r["size_mm"],"material":r["material"],"role":r["role"]}));
    }
    groups.into_iter().map(|((prototype,part),(instances,groups,members))|json!({"prototype":prototype,"part":part,"instances":instances,"groups":groups,"members":members})).collect()
}
fn bound_room_members(family: &Value, members: &[Value]) -> Option<Vec<Value>> {
    let proto = &family["prototype"];
    let mut out = Vec::new();
    let mut shift = None;
    for part in family["boundary_wall_members"].as_array()? {
        let key = part["part"].as_str()?;
        let matching = members
            .iter()
            .filter(|m| {
                m["prototype"] == *proto
                    && m["part"]
                        .as_str()
                        .is_some_and(|s| s.split('/').next() == Some(key))
            })
            .collect::<Vec<_>>();
        if matching.len() != 1 {
            return None;
        }
        let m = matching[0];
        let actual = mm(&m["staged_origin_mm"]).ok()?;
        let local = mm(&part["rect"]["origin_mm"]).ok()?;
        let delta = std::array::from_fn::<_, 3, _>(|k| actual[k] - local[k]);
        // TOMO stages each prototype in a disjoint native seed chart. All
        // members must retain the identical chart offset and local sizes.
        if shift.is_some_and(|x| x != delta) || m["size_mm"] != part["rect"]["size_mm"] {
            return None;
        }
        shift = Some(delta);
        out.push(m.clone());
    }
    (out.len() == members.iter().filter(|m| m["prototype"] == *proto).count()).then_some(out)
}
pub(super) fn room_controls(families: &Value, members: &[Value]) -> Vec<Value> {
    families
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| bound_room_members(r, members).is_some())
        .cloned()
        .collect()
}
fn room_transition(family: &Value, changes: &Value, members: &[Value]) -> Result<(Value, Value)> {
    let current = bound_room_members(family, members)
        .ok_or_else(|| bad("current room walls differ from retained parameter recipe"))?;
    let (_, after) = crate::room_enclosure_family::changed(&family["parameter_recipe"], changes)?;
    let mut targets = Vec::new();
    for new in rows(&after["boundary_wall_members"])? {
        let key = str_key(new, "part")?;
        let m = current
            .iter()
            .find(|v| {
                v["part"]
                    .as_str()
                    .is_some_and(|s| s.split('/').next() == Some(key))
            })
            .ok_or_else(|| bad("room member control disappeared"))?;
        let origin = mm(&new["rect"]["origin_mm"])?;
        let previous = rows(&family["boundary_wall_members"])?
            .iter()
            .find(|v| v["part"] == key)
            .ok_or_else(|| bad("old room member recipe"))?;
        let old = mm(&previous["rect"]["origin_mm"])?;
        let size = mm(&new["rect"]["size_mm"])?;
        if origin == old && m["size_mm"] == new["rect"]["size_mm"] {
            continue;
        }
        targets.push(json!({"prototype":family["prototype"],"part":m["part"],"repeat_indices":[m["repeat_index"]],"replacements":[{"key":key,"origin_mm":std::array::from_fn::<_,3,_>(|k|origin[k]-old[k]),"size_mm":size}]}));
    }
    if targets.is_empty() {
        return Err(bad("room parameter change has no native member effect"));
    }
    let proof = json!({"schema":"tomoai.room-parameter-transition/1","prototype":family["prototype"],"changes":changes,"before":family,"after":after,"net_space_preserved":family["space_annotation"]==after["space_annotation"],"classification":"adjustable_assumption","confirmation_required":true});
    Ok((json!(targets), proof))
}
pub(super) fn model_frame(packet: &mut Value, controls: &Value) -> Result<()> {
    if let Some(families) = controls["room_parameter_controls"].as_array() {
        if !families.is_empty() {
            packet["room_parameter_controls"] = json!(families);
            packet["offers"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!("revise_room_parameters"));
            packet["reply_contract"]["exactly_one_json_object"].as_array_mut().unwrap().insert(0,json!({"type":"revise_room_parameters","prototype":"exact offered room family","changes":{"thickness_mm":"optional whole mm","entry_width_mm":"optional whole mm; increase only"}}));
            packet["room_parameter_scope"]=json!("Prefer the typed room family edit for changing wall thickness or widening the existing entry. The net room boundary and all unrelated geometry remain fixed; the host checks native walls and clear entry.");
        }
    }

    if let Some(v) = controls.get("grouped_member_controls") {
        let groups = public_groups(rows(v)?);
        if groups.is_empty() {
            return Ok(());
        }
        packet["grouped_members"] = json!(groups);
        packet["offers"]
            .as_array_mut()
            .unwrap()
            .push(json!("revise_grouped_members"));
        packet["grouped_member_scope"]=json!("Revise selected existing logical member indices, including repeats. Each target applies its replacement list to every listed index. [] deletes; one replaces; more split/adds. Signed origin offsets are relative to each OLD member minimum, positive integer-mm size. Explicitly keep other members; all shares of selected Block change together. New parts inherit selected member material. Choose disjoint solids with face contact allowed; no model UUIDs or project writes. Existing native raw material, protected clear space, and graph checks decide feasibility.");
        packet["reply_contract"]["exactly_one_json_object"].as_array_mut().unwrap().push(json!({"type":"revise_grouped_members","targets":[{"prototype":"listed key","part":"listed key","repeat_indices":[0,1],"replacements":[{"key":"new short part label","origin_mm":[0,0,0],"size_mm":["positive mm","positive mm","positive mm"]}]}]}));
    }
    Ok(())
}
fn selected<'a, 'b>(
    targets: &'b [Target],
    controls: &'a [Value],
) -> Result<Vec<(&'a Value, &'b [Part])>> {
    let mut out = Vec::new();
    let mut ids = BTreeSet::new();
    if targets.is_empty() || targets.len() > 256 {
        return Err(bad("choose 1..256 grouped target rows"));
    }
    for t in targets {
        if t.repeat_indices.is_empty() || t.replacements.len() > 64 {
            return Err(bad(
                "explicit repeat indices and at most 64 replacement parts required",
            ));
        }
        let mut names_seen = BTreeSet::new();
        for p in &t.replacements {
            if !names(&p.key) || !names_seen.insert(&p.key) || p.size_mm.iter().any(|v| *v <= 0) {
                return Err(bad("replacement keys must be unique and sizes positive"));
            }
            add(p.origin_mm, p.size_mm)?;
        }
        for i in &t.repeat_indices {
            let c = controls
                .iter()
                .find(|c| {
                    c["prototype"] == t.prototype && c["part"] == t.part && c["repeat_index"] == *i
                })
                .ok_or_else(|| bad("selected grouped logical member not offered"))?;
            if !ids.insert(str_key(c, "object_id")?) {
                return Err(bad("duplicate selected grouped native member"));
            }
            out.push((c, t.replacements.as_slice()));
        }
    }
    if out.len() > 1024 {
        return Err(bad("grouped target count exceeds native scope"));
    }
    Ok(out)
}
pub(super) fn bind(raw: &[u8], controls: &Value) -> Result<Vec<u8>> {
    let value = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict room/grouped decision"))?;
    if value["type"] == "revise_room_parameters" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RoomChoice {
            #[serde(rename = "type")]
            _kind: String,
            prototype: String,
            changes: Value,
        }
        let choice: RoomChoice =
            serde_json::from_value(value).map_err(|_| bad("room parameter decision"))?;
        let family = rows(&controls["room_parameter_controls"])?
            .iter()
            .find(|v| v["prototype"] == choice.prototype)
            .ok_or_else(|| bad("room parameter prototype not offered"))?;
        let (targets, transition) = room_transition(
            family,
            &choice.changes,
            rows(&controls["grouped_member_controls"])?,
        )?;
        return encode(
            &json!({"schema":SCHEMA,"receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"targets":targets,"room_parameter_transition":transition}),
        );
    }

    let c: Choice = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict grouped edit decision"))?,
    )
    .map_err(|_| bad("grouped edit decision shape"))?;
    if c.kind != "revise_grouped_members" {
        return Err(bad("grouped decision kind"));
    }
    selected(&c.targets, rows(&controls["grouped_member_controls"])?)?;
    encode(
        &json!({"schema":SCHEMA,"receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"targets":c.targets}),
    )
}
struct New {
    id: String,
    part: Part,
    placement: Value,
    lo: Mm,
    hi: Mm,
}
struct Edit {
    control: Value,
    new: Vec<New>,
}
struct Planned {
    edits: Vec<Edit>,
    commands: Vec<Value>,
    ids: BTreeSet<String>,
    room_parameter_transition: Option<Value>,
}
fn plan(h: &Head, r: &Request) -> Result<Planned> {
    if r.schema != SCHEMA
        || r.receipt_sha256 != h.receipt_sha
        || r.checkpoint_sha256 != h.cp_sha
        || h.cp["revision"] != r.revision
    {
        return Err(bad("grouped source changed"));
    }
    if h.candidate.get("spatial_scope_receipt").is_some() {
        return Err(bad("scope-certified source needs scope-aware revision"));
    }
    let c = controls(h)?;
    if let Some(transition) = &r.room_parameter_transition {
        let family = rows(&h.room_families)?
            .iter()
            .find(|v| v["prototype"] == transition["prototype"])
            .ok_or_else(|| bad("room parameter family changed"))?;
        let (expected_targets, expected_transition) =
            room_transition(family, &transition["changes"], &c)?;
        if expected_transition != *transition || json!(r.targets) != expected_targets {
            return Err(bad(
                "room parameter transition differs from canonical native controls",
            ));
        }
    }
    let targets = selected(&r.targets, &c)?;
    let g = graph(&h.cp)?;
    let mut edits = Vec::new();
    let mut commands = Vec::new();
    let mut ids = BTreeSet::new();
    let mut count = h.placed as i128;
    for (c, parts) in targets {
        let oid = str_key(c, "object_id")?;
        let o = object(g, oid)?;
        let body = box_archive(o)?;
        let chart = split_chart(&body, mm(&c["staged_origin_mm"])?, mm(&c["size_mm"])?)?;
        count += (parts.len() as i128 - 1)
            * c["occurrence_count"]
                .as_u64()
                .ok_or_else(|| bad("occurrence count"))? as i128;
        let mut new = Vec::new();
        for p in parts {
            let id = fresh(&h.cp_sha, oid, p)?;
            if rows(&h.cp["allocated_document"])?.iter().any(|v| v == &id)
                || !ids.insert(id.clone())
            {
                return Err(bad("grouped replacement ID collision"));
            }
            let lo = add(chart.local_origin_mm, p.origin_mm)?;
            let hi = add(lo, p.size_mm)?;
            let bid = format!("replace-{id}");
            commands.push(json!({"type":"box_bounds_mm","id":bid,"min_mm":lo,"max_mm":hi}));
            commands.push(json!({"type":"set_placement","entity":bid,"placement":chart.placement}));
            new.push(New {
                id,
                part: p.clone(),
                placement: chart.placement.clone(),
                lo,
                hi,
            });
        }
        edits.push(Edit {
            control: c.clone(),
            new,
        });
    }
    if count <= 0 || count > 1024 || commands.len() > 2048 {
        return Err(bad("grouped successor occurrence/seed budget"));
    }
    Ok(Planned {
        edits,
        commands,
        ids,
        room_parameter_transition: r.room_parameter_transition.clone(),
    })
}
// Exact factorized raw spans and integer-mm nominal endpoints. A nominal
// face, edge or point contact may be represented by a microscopic positive native residual.
// Admit it only when the exact two endpoint errors explain the entire overlap
// and both the overlap and endpoint errors are <= 1 nm (not design tolerance).
#[derive(Clone, Copy)]
struct WorldBox {
    raw: Span,
    lo: Mm,
    hi: Mm,
}
const Q_SCALE: i128 = 1i128 << 62;
const ONE_NM_Q_MM: i128 = Q_SCALE / 1_000_000;
fn actual_world_box(b: &Value, i: &Value) -> Result<WorldBox> {
    let (lo, hi) = local_box_bounds(b)?;
    let o = xyz(&b["placement"]["origin"])?;
    let mut l = [0; 3];
    let mut h = [0; 3];
    for k in 0..3 {
        let root = canonical_mm_factor(
            i["metre_transform"][k][3]
                .as_f64()
                .ok_or_else(|| bad("root translation"))?,
        )?;
        let frame = canonical_mm_factor(o[k])?;
        l[k] = canonical_mm_factor(lo[k])? + frame + root;
        h[k] = canonical_mm_factor(hi[k])? + frame + root;
    }
    Ok(WorldBox {
        raw: local(b)?.translate(translate(i)?)?,
        lo: l,
        hi: h,
    })
}
// Read-only advisory display of an already admitted exact rectangle's
// factorized bounds. The nominal endpoints are recognized, not geometry edits.
pub(super) fn review_world_rect_bounds(
    body: &Value,
    instance: &Value,
) -> Result<([[i64; 3]; 2], [[f64; 3]; 2])> {
    let b = actual_world_box(body, instance)?;
    let raw_mm = |q: crate::architectural_dyadic::Q| -> Result<f64> {
        Ok(q.error_numerator(0)
            .ok_or_else(|| bad("review bound magnitude"))? as f64
            / Q_SCALE as f64)
    };
    let mut raw = [[0.; 3]; 2];
    for k in 0..3 {
        raw[0][k] = raw_mm(b.raw.lo[k])?;
        raw[1][k] = raw_mm(b.raw.hi[k])?;
    }
    Ok(([b.lo, b.hi], raw))
}

fn raw_overlap_mm(n: Span) -> Result<[i128; 3]> {
    let mut dim = [0; 3];
    for k in 0..3 {
        dim[k] = n.hi[k]
            .checked_sub(n.lo[k])
            .and_then(|q| q.error_numerator(0))
            .ok_or_else(|| bad("raw overlap magnitude"))?;
    }
    Ok(dim)
}
fn contact_residual(a: WorldBox, b: WorldBox, n: Span) -> Result<Option<i128>> {
    let dim = raw_overlap_mm(n)?;
    let mut max_residual = 0;
    for k in 0..3 {
        let lo = a.lo[k].max(b.lo[k]);
        let hi = a.hi[k].min(b.hi[k]);
        if hi < lo {
            return Ok(None);
        }
        if hi > lo {
            continue;
        }
        let (first, second) = if a.hi[k] == b.lo[k] {
            (a, b)
        } else if b.hi[k] == a.lo[k] {
            (b, a)
        } else {
            return Ok(None);
        };
        let plane = first.hi[k];
        let e1 = first.raw.hi[k]
            .error_numerator(plane)
            .ok_or_else(|| bad("contact endpoint error"))?
            .abs();
        let e2 = second.raw.lo[k]
            .error_numerator(plane)
            .ok_or_else(|| bad("contact endpoint error"))?
            .abs();
        if dim[k] <= 0
            || dim[k] > ONE_NM_Q_MM
            || e1 > ONE_NM_Q_MM
            || e2 > ONE_NM_Q_MM
            || dim[k] > e1 + e2
        {
            return Ok(None);
        }
        max_residual = max_residual.max(dim[k]);
    }
    Ok((max_residual > 0).then_some(max_residual))
}
fn rooms_after(h: &Head, transition: Option<&Value>) -> Value {
    let mut families = h.room_families.clone();
    if let Some(t) = transition {
        if let Some(r) = families
            .as_array_mut()
            .and_then(|rs| rs.iter_mut().find(|r| r["prototype"] == t["prototype"]))
        {
            *r = t["after"].clone();
        }
    }
    families
}
fn verify_world_revision(
    h: &Head,
    expected: &Value,
    lineage: &BTreeMap<String, String>,
    labels: &BTreeMap<String, String>,
    room_transition: Option<&Value>,
) -> Result<(Value, Option<Fault>)> {
    let old = graph(&h.cp)?;
    let mut old_spans = BTreeMap::new();
    let mut new_spans = BTreeMap::new();
    let mut instance_names = BTreeMap::new();
    for (g, out) in [(old, &mut old_spans), (expected, &mut new_spans)] {
        for i in rows(&g["instances"])? {
            let iid = str_key(i, "id")?;
            instance_names.insert(iid.to_owned(), str_key(i, "name")?.to_owned());
            let d = rows(&g["definitions"])?
                .iter()
                .find(|d| d["id"] == i["definition"])
                .ok_or_else(|| bad("definition absent"))?;
            for oid in rows(&d["members"])? {
                let oid = oid.as_str().ok_or_else(|| bad("member id"))?;
                let b = box_archive(object(g, oid)?)?;
                if out
                    .insert((iid.to_owned(), oid.to_owned()), actual_world_box(&b, i)?)
                    .is_some()
                {
                    return Err(bad("duplicate occurrence"));
                }
            }
        }
    }
    if old_spans.len() != h.placed || new_spans.len() > 1024 {
        return Err(bad("grouped actual occurrence coverage"));
    }
    let mut voids = Vec::new();
    for v in rows(&h.candidate["world_protected_voids"])? {
        let l = q3(mm(&v["bounds_mm"]["origin_mm"])?)?;
        let sz = mm(&v["bounds_mm"]["size_mm"])?;
        voids.push(Span::checked(l, add3(l, q3(sz)?)?)?);
    }
    let placed: Vec<_> = new_spans.iter().collect();
    let (mut pairs, mut void_pairs, mut contacts) = (0, 0, 0);
    let mut max_thickness = 0i128;
    let mut volume = 0f64;
    let mut conflicts = Vec::new();
    let mut conflict_count = 0usize;
    let describe = |i: &String, o: &String| {
        format!(
            "{}/{}",
            instance_names
                .get(i)
                .map(String::as_str)
                .unwrap_or("current-instance"),
            labels
                .get(o)
                .map(String::as_str)
                .unwrap_or("current-member")
        )
    };
    for (idx, ((ia, oa), a)) in placed.iter().enumerate() {
        let pa = lineage.get(oa).unwrap_or(oa);
        let olda = old_spans
            .get(&(ia.clone(), pa.clone()))
            .ok_or_else(|| bad("new member lineage absent"))?;
        for ((ib, ob), b) in placed.iter().skip(idx + 1) {
            if !lineage.contains_key(oa) && !lineage.contains_key(ob) {
                continue;
            }
            pairs += 1;
            if let Some(n) = a.raw.positive_intersection(b.raw) {
                let pb = lineage.get(ob).unwrap_or(ob);
                let oldb = old_spans
                    .get(&(ib.clone(), pb.clone()))
                    .ok_or_else(|| bad("new member lineage absent"))?;
                if !(ia == ib && pa == pb)
                    && olda
                        .raw
                        .positive_intersection(oldb.raw)
                        .is_some_and(|o| o.contains(n))
                {
                    continue;
                }
                if let Some(t) = contact_residual(**a, **b, n)? {
                    contacts += 1;
                    max_thickness = max_thickness.max(t);
                    let d = raw_overlap_mm(n)?.map(|v| v as f64 / Q_SCALE as f64 / 1000.);
                    volume += d[0] * d[1] * d[2];
                    continue;
                }
                conflict_count += 1;
                if conflicts.len() < 8 {
                    let d = raw_overlap_mm(n)?.map(|v| v as f64 / Q_SCALE as f64);
                    conflicts.push(json!({"first":describe(ia,oa),"second":describe(ib,ob),"first_nominal_world_mm":[a.lo,a.hi],"second_nominal_world_mm":[b.lo,b.hi],"actual_overlap_size_mm":d,"kind":"added_positive_material_overlap"}));
                }
            }
        }
        if lineage.contains_key(oa) {
            for (j, v) in voids.iter().enumerate() {
                void_pairs += 1;
                if let Some(n) = a.raw.positive_intersection(*v) {
                    let original = &h.candidate["world_protected_voids"][j]["bounds_mm"];
                    let vlo = mm(&original["origin_mm"])?;
                    let vhi = add(vlo, mm(&original["size_mm"])?)?;
                    if contact_residual(
                        **a,
                        WorldBox {
                            raw: *v,
                            lo: vlo,
                            hi: vhi,
                        },
                        n,
                    )?
                    .is_some()
                    {
                        continue;
                    }
                    if !olda
                        .raw
                        .positive_intersection(*v)
                        .is_some_and(|o| o.contains(n))
                    {
                        conflict_count += 1;
                        if conflicts.len() < 8 {
                            conflicts.push(json!({"first":describe(ia,oa),"protected_void_index":j,"protected_void_bounds_mm":h.candidate["world_protected_voids"][j]["bounds_mm"],"first_nominal_world_mm":[a.lo,a.hi],"actual_overlap_size_mm":raw_overlap_mm(n)?.map(|v|v as f64/Q_SCALE as f64),"kind":"added_protected_void_intrusion"}));
                        }
                    }
                }
            }
        }
    }
    let mut updated_room_entry_world = Vec::new();
    let current_room_families = rooms_after(h, room_transition);
    for family in current_room_families.as_array().into_iter().flatten() {
        let prototype = &family["prototype"];
        let proto = rows(&h.candidate["document_manifest_template"]["prototypes"])?
            .iter()
            .find(|v| v["key"] == *prototype)
            .ok_or_else(|| bad("room prototype binding"))?;
        let instance_rows = rows(&proto["instances"])?;
        // Candidate template translations are native seed-chart translations,
        // not the semantic family origin. Recover the actual common offset
        // from the admitted pre-edit member controls.
        let before = rows(&h.room_families)?
            .iter()
            .find(|v| v["prototype"] == *prototype)
            .ok_or_else(|| bad("room predecessor recipe"))?;
        let members = controls(h)?;
        let original = rows(&before["boundary_wall_members"])?
            .first()
            .ok_or_else(|| bad("room member recipe"))?;
        let bound_member = members
            .iter()
            .find(|m| {
                m["prototype"] == *prototype
                    && m["part"]
                        .as_str()
                        .is_some_and(|s| s.split('/').next() == original["part"].as_str())
            })
            .ok_or_else(|| bad("room native chart binding"))?;
        let staged = mm(&bound_member["staged_origin_mm"])?;
        let local = mm(&original["rect"]["origin_mm"])?;
        let shift = std::array::from_fn::<_, 3, _>(|k| staged[k] - local[k]);

        let rect = &family["entrance_clear_volume_mm"];
        let local_lo = mm(&rect["origin_mm"])?;
        let size = mm(&rect["size_mm"])?;
        for row in instance_rows {
            if !rows(&expected["instances"])?
                .iter()
                .any(|i| i["name"] == row["key"])
            {
                return Err(bad("room root missing after revision"));
            }
            // The native graph has already bound the initial nominal world
            // occurrence and grouped revision cannot move any instance.
            let origin = add(mm(&row["translation_mm"])?, shift)?;
            let lo = add(origin, local_lo)?;
            let hi = add(lo, size)?;
            let v = WorldBox {
                raw: Span::checked(q3(lo)?, q3(hi)?)?,
                lo,
                hi,
            };
            for ((i, o), a) in &new_spans {
                if let Some(intersection) = a.raw.positive_intersection(v.raw) {
                    if contact_residual(*a, v, intersection)?.is_some() {
                        continue;
                    }
                    conflict_count += 1;
                    if conflicts.len() < 8 {
                        conflicts.push(json!({"kind":"updated_room_entrance_intrusion","first":describe(i,o),"first_nominal_world_mm":[a.lo,a.hi],"protected_void_bounds_mm":{"origin_mm":lo,"size_mm":size},"actual_overlap_size_mm":raw_overlap_mm(intersection)?.map(|v|v as f64/Q_SCALE as f64)}));
                    }
                }
            }
            updated_room_entry_world.push(json!({"origin_mm":lo,"size_mm":size}));
        }
        if updated_room_entry_world.is_empty() {
            return Err(bad("updated room entrance has no actual instance"));
        }
    }
    let mut check = json!({"world_occurrences":new_spans.len(),"changed_body_pairs_checked":pairs,"changed_void_pairs_checked":void_pairs,"protected_voids":voids.len(),"no_added_positive_intersections":conflict_count==0&&contacts==0,"no_added_design_material_overlap":conflict_count==0,"concept_contact_raw_positive_pair_count":contacts,"max_contact_raw_overlap_thickness_mm":max_thickness as f64/Q_SCALE as f64,"max_contact_raw_overlap_mm_numerator":max_thickness.to_string(),"max_contact_raw_overlap_mm_denominator":Q_SCALE.to_string(),"contact_raw_overlap_volume_m3_approx":volume,"contact_basis":"nominal_integer_mm_face_edge_or_point_contact_explained_by_actual_binary64_endpoint_errors_le_1nm","conflict_count":conflict_count,"conflicts":conflicts});
    if !updated_room_entry_world.is_empty() {
        check["updated_room_entry_world"] = json!(updated_room_entry_world);
    }
    let fault = (conflict_count != 0).then(|| {
        bad(format!(
            "grouped revision has {conflict_count} actual material/void conflicts; {}",
            check["conflicts"]
        ))
    });
    Ok((check, fault))
}
fn prove(
    h: &Head,
    p: &Planned,
    raw: Option<&[u8]>,
) -> Result<(Value, Value, Value, Option<Fault>)> {
    let archives = if let Some(raw) = raw {
        let cp: Value = serde_json::from_slice(raw).map_err(|_| bad("grouped seed checkpoint"))?;
        raw_archives(&cp)?
    } else {
        BTreeMap::new()
    };
    if archives.keys().cloned().collect::<BTreeSet<_>>()
        != p.ids.iter().map(|id| format!("replace-{id}")).collect()
    {
        return Err(bad("grouped seed inventory differs"));
    }
    let g = graph(&h.cp)?;
    let mut expected = g.clone();
    let mut edit_rows = Vec::new();
    let mut lineage = BTreeMap::new();
    let mut labels = BTreeMap::new();
    for c in controls(h)? {
        labels.insert(
            str_key(&c, "object_id")?.to_owned(),
            format!(
                "{}/{}/{}",
                c["prototype"].as_str().unwrap_or(""),
                c["part"].as_str().unwrap_or(""),
                c["repeat_index"]
            ),
        );
    }
    for e in &p.edits {
        let c = &e.control;
        let source = str_key(c, "object_id")?;
        let def = str_key(c, "definition_id")?;
        let old = object(g, source)?;
        let mut replacements = Vec::new();
        let mut new_rows = Vec::new();
        let mut ids = Vec::new();
        for n in &e.new {
            let a = archives
                .get(&format!("replace-{}", n.id))
                .ok_or_else(|| bad("replacement archive missing"))?;
            let b: Value = serde_json::from_str(a).map_err(|_| bad("replacement body"))?;
            if b["placement"] != n.placement
                || local_box_bounds(&b)?
                    != (
                        n.lo.map(|v| v as f64 / 1000.),
                        n.hi.map(|v| v as f64 / 1000.),
                    )
            {
                return Err(bad("actual replacement chart differs from requested box"));
            }
            let entity = json!({"kind":"body","archive":a});
            let mut row = old.clone();
            row["id"] = json!(n.id);
            row["name"] = json!(n.part.key);
            row["geometry"]["entity"] = entity.clone();
            replacements.push(json!({"new_object":n.id,"name":n.part.key,"replacement":entity}));
            new_rows.push(row);
            ids.push(n.id.clone());
            lineage.insert(n.id.clone(), source.to_owned());
            labels.insert(
                n.id.clone(),
                format!(
                    "{}/{}",
                    labels
                        .get(source)
                        .map(String::as_str)
                        .unwrap_or("selected-member"),
                    n.part.key
                ),
            );
        }
        facade_pattern::merge_replacement_rows(&mut expected, source, def, &ids, new_rows)?;
        edit_rows.push(json!({"definition":def,"source_object":source,"expected_entity":c["body_id"],"replacements":replacements}));
    }
    if rows(&expected["definitions"])?
        .iter()
        .any(|d| d["members"].as_array().is_none_or(Vec::is_empty))
    {
        return Err(bad("revision would empty a Block definition"));
    }
    let (check, fault) = verify_world_revision(
        h,
        &expected,
        &lineage,
        &labels,
        p.room_parameter_transition.as_ref(),
    )?;
    let mut command = facade_pattern::atomic_command_rows(g, &edit_rows)?;
    command["edit"]["edit"]["operation"] = json!("revise_definition_members");
    Ok((expected, command, check, fault))
}
// Native BoxBoundsMm starts in the identity chart. Setting that same
// chart is a real accepted command but no history change. Retained command
// bytes stay unchanged; count the exact expected non-noop revisions.
fn seed_revision(p: &Planned) -> Result<usize> {
    seed_revision_commands(&p.commands)
}
fn seed_revision_commands(commands: &[Value]) -> Result<usize> {
    let mut revisions = 0;
    for c in commands {
        if c["type"] == "set_placement" {
            let v = &c["placement"];
            if xyz(&v["origin"])? == [0., 0., 0.]
                && xyz(&v["x_axis"])? == [1., 0., 0.]
                && xyz(&v["y_axis"])? == [0., 1., 0.]
                && xyz(&v["normal"])? == [0., 0., 1.]
            {
                continue;
            }
        }
        revisions += 1;
    }
    Ok(revisions)
}
fn parse(raw: &[u8]) -> Result<Request> {
    serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict grouped revision request"))?,
    )
    .map_err(|_| bad("grouped revision request shape"))
}
pub(super) fn run(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let h = load_chain(draft, previous)?;
    let r = parse(raw)?;
    let p = plan(&h, &r)?;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh grouped revision directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("grouped revision directory"))?;
    write_new(&dir.join("request.json"), raw)?;
    let seed = run_seed_stages(&p, native, pin, &dir)?;
    finish(raw, &h, &r, &p, seed.as_deref(), native, pin, &dir)
}
// Native CLI batch command cap is 256. Keep each exact create+placement
// pair in one stage and preserve the original complete command list for review.
// All stages are private seed history; the live source still has ONE edit.
const SEED_STAGE_COMMANDS: usize = 256;
fn run_seed_stages(p: &Planned, native: &Path, pin: &str, dir: &Path) -> Result<Option<Vec<u8>>> {
    if p.commands.is_empty() {
        return Ok(None);
    }
    if p.commands.len() % 2 != 0
        || p.commands.chunks_exact(2).any(|pair| {
            pair[0]["type"] != "box_bounds_mm"
                || pair[1]["type"] != "set_placement"
                || pair[0]["id"] != pair[1]["entity"]
        })
    {
        return Err(bad(
            "grouped seed commands must be complete create/placement pairs",
        ));
    }
    let batch = dir.join("seeds.batch.json");
    let final_cp = dir.join("seeds.checkpoint.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":p.commands}),
    )?;
    if p.commands.len() <= SEED_STAGE_COMMANDS {
        let result = execute_stage(native, dir, &batch, None, &final_cp, 0)?;
        if result["ok"] != true
            || result["revision"] != seed_revision(p)?
            || result["command_count"] != p.commands.len()
        {
            return Err(bad("grouped native seeds incomplete"));
        }
        return Ok(Some(read_bounded(&final_cp, MAX_CP)?));
    }
    let stages = dir.join("seed-stages");
    fs::create_dir(&stages).map_err(|_| bad("fresh grouped seed stage directory"))?;
    let mut previous: Option<PathBuf> = None;
    let mut previous_sha: Option<String> = None;
    let mut revision = 0usize;
    let mut records = Vec::new();
    let count = p.commands.len().div_ceil(SEED_STAGE_COMMANDS);
    for (index, commands) in p.commands.chunks(SEED_STAGE_COMMANDS).enumerate() {
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("native pin changed during grouped seed staging"));
        }
        if let (Some(path), Some(sha)) = (&previous, &previous_sha) {
            if digest(&read_bounded(path, MAX_CP)?) != *sha {
                return Err(bad("grouped seed predecessor changed"));
            }
        }
        let stage_batch = stages.join(format!("stage-{index:03}.batch.json"));
        let next = if index + 1 == count {
            final_cp.clone()
        } else {
            stages.join(format!("stage-{index:03}.checkpoint.json"))
        };
        json_new(
            &stage_batch,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":commands}),
        )?;
        let next_revision = revision
            .checked_add(seed_revision_commands(commands)?)
            .ok_or_else(|| bad("grouped seed revision overflow"))?;
        let result = execute_stage(
            native,
            &stages,
            &stage_batch,
            previous.as_deref(),
            &next,
            index,
        )?;
        if result["ok"] != true
            || result["base_revision"] != revision
            || result["revision"] != next_revision
            || result["command_count"] != commands.len()
        {
            return Err(bad("grouped seed stage completion differs"));
        }
        let raw = read_bounded(&next, MAX_CP)?;
        let cp: Value =
            serde_json::from_slice(&raw).map_err(|_| bad("grouped seed stage checkpoint"))?;
        if cp["revision"] != next_revision
            || raw_archives(&cp)?.len()
                != p.commands[..((index + 1) * SEED_STAGE_COMMANDS).min(p.commands.len())].len() / 2
        {
            return Err(bad("grouped seed stage archive coverage differs"));
        }
        let sha = digest(&raw);
        let report = read_bounded(&stages.join(format!("stage-{index:03}.stdout.json")), 65536)?;
        records.push(json!({"stage":index,"command_count":commands.len(),"base_revision":revision,"revision":next_revision,"input_checkpoint_sha256":previous_sha,"output_checkpoint_sha256":sha,"batch_sha256":digest(&read_bounded(&stage_batch,8*1024*1024)?),"receipt_sha256":digest(&report)}));
        previous = Some(next);
        previous_sha = Some(sha);
        revision = next_revision;
    }
    let raw = read_bounded(&final_cp, MAX_CP)?;
    let final_sha = digest(&raw);
    if revision != seed_revision(p)? || previous_sha.as_deref() != Some(final_sha.as_str()) {
        return Err(bad("grouped final seed stage differs"));
    }
    json_new(
        &stages.join("complete.json"),
        &json!({"schema":"tomoai.grouped-seed-stages/1","total_commands":p.commands.len(),"stage_count":count,"final_revision":revision,"final_checkpoint_sha256":final_sha,"stages":records,"source_document_started":false}),
    )?;
    Ok(Some(raw))
}
fn finish(
    raw: &[u8],
    h: &Head,
    r: &Request,
    p: &Planned,
    seed: Option<&[u8]>,
    native: &Path,
    pin: &str,
    dir: &Path,
) -> Result<Value> {
    let (expected, command, check, fault) = prove(h, p, seed)?;
    if let Some(f) = fault {
        json_new(
            &dir.join("grouped-geometry-rejection.json"),
            &json!({"schema":"tomoai.grouped-geometry-rejection/1","source_document_started":false,"source_checkpoint_sha256":h.cp_sha,"request_sha256":digest(raw),"fault":f,"world_proof":check}),
        )?;
        return Err(f);
    }
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native pin changed"));
    }
    let source = dir.join("source.checkpoint.json");
    write_new(&source, &h.cp_raw)?;
    let batch = dir.join("atomic.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]}),
    )?;
    let next = dir.join("successor.checkpoint.json");
    let nr = execute_stage(native, &dir, &batch, Some(&source), &next, 1)?;
    let next_raw = read_bounded(&next, MAX_CP)?;
    let after: Value = serde_json::from_slice(&next_raw).map_err(|_| bad("grouped successor"))?;
    if nr["ok"] != true
        || nr["base_revision"] != r.revision
        || nr["command_count"] != 1
        || nr["revision"] != after["revision"]
    {
        return Err(bad("grouped native receipt differs"));
    }
    facade_pattern::verify_batch_successor(&h.cp, &expected, &p.ids, &after)?;
    verify_all_pins(&h.pins)?;
    let result = json!({"schema":RESULT,"state":"isolated_same_history_grouped_revision_verified","source_checkpoint_sha256":h.cp_sha,"source_receipt_sha256":h.receipt_sha,"source_revision":r.revision,"successor_revision":after["revision"],"successor_checkpoint_sha256":digest(&next_raw),"request_sha256":digest(raw),"seed_sha256":seed.map(digest),"selected_members":p.edits.len(),"replacement_members":p.ids.len(),"world_occurrences_checked":check["world_occurrences"],"world_proof":check,"room_parameter_transition":r.room_parameter_transition,"room_families_after":rooms_after(h,r.room_parameter_transition.as_ref()),"single_undo":true,"native_undo_steps":1,"new_full_document_generated":false,"project_write_authorized":false,"source_binding":h.binding});
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}

// A local restart revalidates the retained native seeds and successor; no
// provider call and no rerun of an already submitted native transaction.
pub(super) fn replay(mut h: Head, dir: &Path, raw_receipt: &[u8], prior: &Value) -> Result<Head> {
    let raw = pin_read(
        &mut h.pins,
        dir.join("request.json"),
        32768,
        Some(str_key(prior, "request_sha256")?),
    )?;
    let r = parse(&raw)?;
    let p = plan(&h, &r)?;
    let source = pin_read(
        &mut h.pins,
        dir.join("source.checkpoint.json"),
        MAX_CP,
        Some(&h.cp_sha),
    )?;
    if source != h.cp_raw
        || prior["schema"] != RESULT
        || prior["state"] != "isolated_same_history_grouped_revision_verified"
        || prior["source_checkpoint_sha256"] != h.cp_sha
        || prior["source_receipt_sha256"] != h.receipt_sha
        || prior["source_revision"] != r.revision
        || prior["source_binding"] != h.binding
        || prior["new_full_document_generated"] != false
        || prior["project_write_authorized"] != false
        || prior["single_undo"] != true
        || prior["native_undo_steps"] != 1
    {
        return Err(bad("grouped predecessor differs"));
    }
    let seed = if p.commands.is_empty() {
        if !prior["seed_sha256"].is_null() {
            return Err(bad("unexpected deletion seed"));
        }
        None
    } else {
        Some(pin_read(
            &mut h.pins,
            dir.join("seeds.checkpoint.json"),
            MAX_CP,
            Some(str_key(prior, "seed_sha256")?),
        )?)
    };
    let (expected, _, check, fault) = prove(&h, &p, seed.as_deref())?;
    if let Some(f) = fault {
        return Err(f);
    }
    let next_sha = str_key(prior, "successor_checkpoint_sha256")?.to_owned();
    let next = pin_read(
        &mut h.pins,
        dir.join("successor.checkpoint.json"),
        MAX_CP,
        Some(&next_sha),
    )?;
    let after: Value =
        serde_json::from_slice(&next).map_err(|_| bad("grouped predecessor successor JSON"))?;
    facade_pattern::verify_batch_successor(&h.cp, &expected, &p.ids, &after)?;
    if prior["world_proof"] != check
        || prior["world_occurrences_checked"] != check["world_occurrences"]
        || prior["selected_members"] != p.edits.len()
        || prior["replacement_members"] != p.ids.len()
        || prior["successor_revision"] != after["revision"]
    {
        return Err(bad("grouped predecessor proof differs"));
    }
    let g = graph(&after)?;
    for e in &p.edits {
        h.controls
            .retain(|c| c["object_id"] != e.control["object_id"]);
        for n in &e.new {
            let key = format!(
                "{}/r{}/{}",
                str_key(&e.control, "part")?,
                e.control["repeat_index"]
                    .as_u64()
                    .ok_or_else(|| bad("grouped index"))?,
                n.part.key
            );
            let c = current_row(
                g,
                object(g, &n.id)?,
                str_key(&e.control, "prototype")?,
                &key,
                0,
                &e.control["role"],
            )?;
            h.controls.push(c);
        }
    }
    if prior["room_families_after"] != rooms_after(&h, r.room_parameter_transition.as_ref()) {
        return Err(bad("room semantic recipe receipt differs"));
    }
    if prior["room_parameter_transition"] != json!(r.room_parameter_transition) {
        return Err(bad("room parameter receipt differs"));
    }
    if let Some(transition) = r.room_parameter_transition {
        if let Some(family) = h.room_families.as_array_mut().and_then(|rows| {
            rows.iter_mut()
                .find(|v| v["prototype"] == transition["prototype"])
        }) {
            *family = transition["after"].clone();
        }
    }
    h.placed = check["world_occurrences"]
        .as_u64()
        .ok_or_else(|| bad("grouped occurrences"))? as usize;
    h.cp = after;
    h.cp_raw = next;
    h.cp_sha = next_sha;
    h.receipt_sha = digest(raw_receipt);
    h.previous_split_count += 1;
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_is_grouped_and_explicit() {
        let c = vec![
            json!({"prototype":"frame","part":"post","repeat_index":0,"object_id":"a"}),
            json!({"prototype":"frame","part":"post","repeat_index":1,"object_id":"b"}),
        ];
        let mut t = Target {
            prototype: "frame".into(),
            part: "post".into(),
            repeat_indices: vec![0, 1],
            replacements: vec![],
        };
        assert_eq!(selected(&[t.clone()], &c).unwrap().len(), 2);
        t.repeat_indices = vec![1, 1];
        assert!(selected(&[t.clone()], &c).is_err());
        t.repeat_indices = vec![5];
        assert!(selected(&[t], &c).is_err());
    }
    #[test]
    #[ignore = "actual pinned native revise_definition_members, no model"]
    fn actual_grouped_repeat_revision_cold_undo_redo() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_GROUPED_REVISION_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let part = |key: &str, o: Mm, s: Mm, repeats: Value| json!({"key":key,"role":"wall","rect":{"origin_mm":o,"size_mm":s},"repeats":repeats,"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"generic concept, not measured"});
        let args=encode(&json!({"schema":"tomoai.component-layout/1","units":"mm","destination":"new_isolated_checkpoint","building_key":"frame-example","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,170,160]}],"prototypes":[{"key":"frame","extent_mm":[6000,2000,2000],"parts":[part("base",[0,0,0],[6000,500,500],json!([])),part("post",[0,0,500],[500,500,1000],json!([{"axis":0,"count":3,"pitch_mm":2000}]))],"protected_voids":[{"origin_mm":[0,1000,500],"size_mm":[6000,1000,1500]}]}],"instances":[{"key":"frame-a","prototype":"frame","group":"a","origin_mm":[0,0,0]},{"key":"frame-b","prototype":"frame","group":"b","origin_mm":[0,4000,0]}]})).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&args).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&args),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::run_agent_draft(&candidate, &binding, &native, &pin, &draft).unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let controls = super::super::inspect_chain(&draft, &[]).unwrap();
        let groups = rows(&controls["grouped_member_controls"]).unwrap();
        assert_eq!(groups.len(), 4);
        assert_eq!(groups.iter().filter(|c| c["part"] == "post").count(), 3);
        let choice = json!({"type":"revise_grouped_members","targets":[{"prototype":"frame","part":"post","repeat_indices":[0],"replacements":[]},{"prototype":"frame","part":"post","repeat_indices":[1],"replacements":[{"key":"wide","origin_mm":[0,0,0],"size_mm":[750,500,1000]}]},{"prototype":"frame","part":"post","repeat_indices":[2],"replacements":[{"key":"left","origin_mm":[0,0,0],"size_mm":[250,500,1000]},{"key":"right","origin_mm":[250,0,0],"size_mm":[250,500,1000]}]}]});
        let bound = super::super::bind(&encode(&choice).unwrap(), &controls)
            .unwrap()
            .unwrap();
        let out = root.join("successor");
        let result = run_chain_local(&bound, &draft, &[], &native, &pin, &out, true).unwrap();
        assert_eq!(result["selected_members"], 3);
        assert_eq!(result["replacement_members"], 3);
        assert_eq!(result["world_occurrences_checked"], 8);
        assert_eq!(result["single_undo"], true);
        let continued = load_chain(&draft, &[out.clone()]).unwrap();
        assert_eq!(continued.placed, 8);
        let before = graph(&h.cp).unwrap();
        let after = graph(&continued.cp).unwrap();
        let base = groups.iter().find(|x| x["part"] == "base").unwrap();
        let base_id = str_key(base, "object_id").unwrap();
        assert_eq!(
            object(before, base_id).unwrap(),
            object(after, base_id).unwrap()
        );
        for key in ["instances", "materials", "groups"] {
            assert_eq!(before[key], after[key]);
        }
        let src = out.join("successor.checkpoint.json");
        let u = root.join("undo.batch.json");
        let undo = root.join("undo.checkpoint.json");
        json_new(&u,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":continued.cp["revision"],"commands":[{"type":"undo"}]})).unwrap();
        execute_stage(&native, &root, &u, Some(&src), &undo, 0).unwrap();
        let uc: Value = serde_json::from_slice(&read_bounded(&undo, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&uc).unwrap(), before);
        let r = root.join("redo.batch.json");
        let redo = root.join("redo.checkpoint.json");
        json_new(&r,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":uc["revision"],"commands":[{"type":"redo"}]})).unwrap();
        execute_stage(&native, &root, &r, Some(&undo), &redo, 1).unwrap();
        let rc: Value = serde_json::from_slice(&read_bounded(&redo, MAX_CP).unwrap()).unwrap();
        assert_eq!(graph(&rc).unwrap(), after);
        assert_eq!(
            read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP).unwrap(),
            h.cp_raw
        );
    }
}

// Resume the SAME previously accepted decision from its retained private native
// seeds only. An existing source-document invocation is never replayable.
pub(super) fn recover(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    attempt: &Path,
    out: &Path,
) -> Result<Value> {
    if !attempt.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || !native.is_absolute()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "explicit retained seed recovery and fresh isolated output required",
        ));
    }
    let attempt = fs::canonicalize(attempt).map_err(|_| bad("retained grouped attempt"))?;
    for leaf in [
        "source.checkpoint.json",
        "atomic.batch.json",
        "successor.checkpoint.json",
        "stage-001.stdout.json",
        "stage-001.stderr.txt",
        "result.json",
    ] {
        if attempt.join(leaf).exists() {
            return Err(bad("source-document attempt already started; no replay"));
        }
    }
    let mut h = load_chain(draft, previous)?;
    let r = parse(raw)?;
    let p = plan(&h, &r)?;
    let old_request = pin_read(
        &mut h.pins,
        attempt.join("request.json"),
        32768,
        Some(&digest(raw)),
    )?;
    if old_request != raw || p.commands.is_empty() {
        return Err(bad("retained grouped request/seed mismatch"));
    }
    let batch = pin_read(
        &mut h.pins,
        attempt.join("seeds.batch.json"),
        8 * 1024 * 1024,
        None,
    )?;
    let expected =
        json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":p.commands});
    if serde_json::from_slice::<Value>(&batch).map_err(|_| bad("retained seed batch"))? != expected
    {
        return Err(bad("retained native seed commands differ"));
    }
    let report = pin_read(
        &mut h.pins,
        attempt.join("stage-000.stdout.json"),
        65536,
        None,
    )?;
    let receipt: Value =
        serde_json::from_slice(&report).map_err(|_| bad("retained native seed receipt"))?;
    if receipt["ok"] != true
        || receipt["base_revision"] != 0
        || receipt["revision"] != seed_revision(&p)?
        || receipt["command_count"] != p.commands.len()
    {
        return Err(bad("retained native seed completion differs"));
    }
    let seed = pin_read(
        &mut h.pins,
        attempt.join("seeds.checkpoint.json"),
        MAX_CP,
        None,
    )?;
    let seed_cp: Value =
        serde_json::from_slice(&seed).map_err(|_| bad("retained seed checkpoint"))?;
    if seed_cp["revision"] != seed_revision(&p)? {
        return Err(bad("retained seed revision differs"));
    }
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh grouped recovery output"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("grouped recovery output"))?;
    write_new(&dir.join("request.json"), raw)?;
    write_new(&dir.join("seeds.batch.json"), &batch)?;
    write_new(&dir.join("seeds.checkpoint.json"), &seed)?;
    write_new(&dir.join("stage-000.stdout.json"), &report)?;
    json_new(
        &dir.join("retained-seeds.json"),
        &json!({"schema":"tomoai.grouped-retained-seeds/1","request_sha256":digest(raw),"seed_sha256":digest(&seed),"seed_batch_sha256":digest(&batch),"native_seed_receipt_sha256":digest(&report),"source_checkpoint_sha256":h.cp_sha,"provider_replayed":false,"seed_commands_replayed":false}),
    )?;
    finish(raw, &h, &r, &p, Some(&seed), native, pin, &dir)
}

#[cfg(test)]
mod contact_tests {
    use super::*;
    #[test]
    fn nominal_contact_does_not_admit_millimetre_overlap() {
        let box1 = |z: i64, h: i64| WorldBox {
            raw: Span::checked(q3([0, 0, z]).unwrap(), q3([1000, 1000, z + h]).unwrap()).unwrap(),
            lo: [0, 0, z],
            hi: [1000, 1000, z + h],
        };
        let a = box1(0, 201);
        let b = box1(200, 300);
        let n = a.raw.positive_intersection(b.raw).unwrap();
        assert!(contact_residual(a, b, n).unwrap().is_none());
    }
    #[test]
    fn exact_endpoint_residual_classifies_face_edge_point_not_volume() {
        // Native sums of canonical metre factors can narrowly cross an exactly
        // touching nominal integer-mm boundary; use the same Q arithmetic.
        let hi = add3(q3([10; 3]).unwrap(), q3([200; 3]).unwrap()).unwrap()[0];
        for zero_axes in 1..=3 {
            let mut a = WorldBox {
                raw: Span::checked(q3([0; 3]).unwrap(), q3([210; 3]).unwrap()).unwrap(),
                lo: [0; 3],
                hi: [210; 3],
            };
            let mut b_lo = [100; 3];
            for k in 0..zero_axes {
                a.raw.hi[k] = hi;
                b_lo[k] = 210;
            }
            let b = WorldBox {
                raw: Span::checked(q3(b_lo).unwrap(), q3([500; 3]).unwrap()).unwrap(),
                lo: b_lo,
                hi: [500; 3],
            };
            assert!(
                contact_residual(a, b, a.raw.positive_intersection(b.raw).unwrap())
                    .unwrap()
                    .is_some()
            );
            let mut b_gap = b;
            b_gap.lo[0] += 1;
            assert!(
                contact_residual(a, b_gap, a.raw.positive_intersection(b.raw).unwrap())
                    .unwrap()
                    .is_none()
            );
        }
    }
    #[test]
    #[ignore = "actual native retained seed reuse and nominal face contact; no provider"]
    fn actual_nominal_contact_retained_seed_recovery() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_GROUPED_CONTACT_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let proto = |key: &str| json!({"key":key,"extent_mm":[1000,1000,100],"parts":[{"key":"member","role":"wall","rect":{"origin_mm":[0,0,0],"size_mm":[1000,1000,100]},"repeats":[],"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"generic conceptual face contact"}],"protected_voids":[]});
        let args=encode(&json!({"schema":"tomoai.component-layout/1","units":"mm","destination":"new_isolated_checkpoint","building_key":"contact-example","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,170,160]}],"prototypes":[proto("lower"),proto("upper")],"instances":[{"key":"lower-a","prototype":"lower","group":"a","origin_mm":[0,0,10]},{"key":"upper-a","prototype":"upper","group":"b","origin_mm":[0,0,210]}]})).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&args).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&args),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::run_agent_draft(&candidate, &binding, &native, &pin, &draft).unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let cs = super::super::inspect_chain(&draft, &[]).unwrap();
        let choice = json!({"type":"revise_grouped_members","targets":[{"prototype":"lower","part":"member","repeat_indices":[0],"replacements":[{"key":"extension","origin_mm":[0,0,0],"size_mm":[1000,1000,200]}]}]});
        let bound = bind(&encode(&choice).unwrap(), &cs).unwrap();
        let r = parse(&bound).unwrap();
        let p = plan(&h, &r).unwrap();
        let attempt = root.join("attempt");
        fs::create_dir(&attempt).unwrap();
        write_new(&attempt.join("request.json"), &bound).unwrap();
        let batch = attempt.join("seeds.batch.json");
        let seed = attempt.join("seeds.checkpoint.json");
        json_new(&batch,&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":p.commands})).unwrap();
        execute_stage(&native, &attempt, &batch, None, &seed, 0).unwrap();
        let out = root.join("recovered");
        let result = recover(&bound, &draft, &[], &native, &pin, &attempt, &out).unwrap();
        assert_eq!(
            result["world_proof"]["concept_contact_raw_positive_pair_count"],
            1
        );
        assert_eq!(
            result["world_proof"]["no_added_positive_intersections"],
            false
        );
        assert_eq!(
            result["world_proof"]["no_added_design_material_overlap"],
            true
        );
        assert!(
            result["world_proof"]["max_contact_raw_overlap_thickness_mm"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        assert!(
            result["world_proof"]["max_contact_raw_overlap_thickness_mm"]
                .as_f64()
                .unwrap()
                <= 1e-6
        );
        assert!(!attempt.join("source.checkpoint.json").exists());
        assert_eq!(
            read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP).unwrap(),
            h.cp_raw
        );
        let next = load_chain(&draft, &[out]).unwrap();
        assert_eq!(next.placed, 2);
    }
}

#[cfg(test)]
mod seed_stage_tests {
    use super::*;
    #[test]
    #[ignore = "actual native grouped seed batch over 256 commands; no model"]
    fn actual_multiple_seed_stages_one_source_edit() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_GROUPED_STAGES_OUT").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        fs::create_dir(&root).unwrap();
        let part = |key: &str, o: Mm, s: Mm| json!({"key":key,"role":"wall","rect":{"origin_mm":o,"size_mm":s},"repeats":[],"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"generic concept"});
        let input = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"batch-example","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[150,150,150]}],"prototypes":[{"key":"frame","extent_mm":[129000,3000,1000],"parts":[part("a",[0,0,0],[43000,1000,1000]),part("b",[43000,0,0],[43000,1000,1000]),part("c",[86000,0,0],[43000,1000,1000]),part("keep",[0,2000,0],[1000,1000,1000])],"protected_voids":[]}],"instances":[{"key":"frame-a","prototype":"frame","group":"a","origin_mm":[0,0,0]}]});
        let args = encode(&input).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&args).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&args),"plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::super::run_agent_draft(&candidate, &binding, &native, &pin, &draft).unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let controls = super::super::inspect_chain(&draft, &[]).unwrap();
        let rp=(0..43).map(|i|json!({"key":format!("block-{i:02}"),"origin_mm":[i*1000,0,0],"size_mm":[1000,1000,1000]})).collect::<Vec<_>>();
        let targets = ["a", "b", "c"].map(
            |part| json!({"prototype":"frame","part":part,"repeat_indices":[0],"replacements":rp}),
        );
        let choice = json!({"type":"revise_grouped_members","targets":targets});
        let raw = bind(&encode(&choice).unwrap(), &controls).unwrap();
        let out = root.join("successor");
        let r = run_chain_local(&raw, &draft, &[], &native, &pin, &out, true).unwrap();
        assert_eq!(r["selected_members"], 3);
        assert_eq!(r["replacement_members"], 129);
        assert_eq!(r["world_occurrences_checked"], 130);
        assert_eq!(r["native_undo_steps"], 1);
        let s: Value =
            serde_json::from_slice(&fs::read(out.join("seed-stages/complete.json")).unwrap())
                .unwrap();
        assert_eq!(s["total_commands"], 258);
        assert_eq!(s["stage_count"], 2);
        assert_eq!(s["stages"][0]["command_count"], 256);
        assert_eq!(s["stages"][1]["command_count"], 2);
        assert_eq!(
            s["stages"][0]["output_checkpoint_sha256"],
            s["stages"][1]["input_checkpoint_sha256"]
        );
        assert_eq!(s["final_checkpoint_sha256"], r["seed_sha256"]);
        let after = load_chain(&draft, &[out.clone()]).unwrap();
        assert_eq!(after.placed, 130);
        let g = graph(&h.cp).unwrap();
        let ng = graph(&after.cp).unwrap();
        let keep = rows(&controls["grouped_member_controls"])
            .unwrap()
            .iter()
            .find(|x| x["part"] == "keep")
            .unwrap();
        let kid = str_key(keep, "object_id").unwrap();
        assert_eq!(object(g, kid).unwrap(), object(ng, kid).unwrap());
        assert_eq!(g["instances"], ng["instances"]);
        assert_eq!(g["groups"], ng["groups"]);
        assert_eq!(g["materials"], ng["materials"]);
        assert_eq!(
            read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP).unwrap(),
            h.cp_raw
        );
    }
}
