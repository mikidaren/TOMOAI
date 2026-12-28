//! Nominal rectangular space and its editable enclosing-wall/entry recipe.
//! Occupancy is semantic data, not a material body or a forbidden room volume.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    edge: String,
    offset_mm: i64,
    width_mm: i64,
    height_mm: i64,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Room {
    key: String,
    space_role: String,
    clear_size_mm: [i64; 2],
    base_mm: i64,
    height_mm: i64,
    thickness_mm: i64,
    material: String,
    entry: Entry,
    basis_note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    thickness_mm: Option<i64>,
    entry_width_mm: Option<i64>,
}
fn compile(r: &Room) -> Result<(Value, Value)> {
    let [w, d] = r.clear_size_mm;
    let t = r.thickness_mm;
    let h = r.height_mm;
    let z = r.base_mm;
    let e = &r.entry;
    let key = |x: &str| {
        !x.is_empty()
            && x.len() <= 16
            && x.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !key(&r.key)
        || !key(&r.material)
        || !["room", "corridor", "core", "shaft", "lobby", "other"].contains(&r.space_role.as_str())
        || [w, d, h, t].iter().any(|v| *v <= 0 || *v > 1_000_000)
        || z.unsigned_abs() > 1_000_000
        || !["south", "north", "west", "east"].contains(&e.edge.as_str())
        || e.offset_mm <= 0
        || e.width_mm <= 0
        || e.height_mm <= 0
        || e.height_mm >= h
        || r.basis_note.trim().is_empty()
        || r.basis_note.chars().count() > 200
    {
        return Err(bad("room enclosure needs explicit rectangular net size, wall parameters, role and entrance dimensions"));
    }
    let l = if matches!(e.edge.as_str(), "south" | "north") {
        w
    } else {
        d
    };
    let end = e
        .offset_mm
        .checked_add(e.width_mm)
        .ok_or_else(|| bad("entry extent"))?;
    if end >= l {
        return Err(bad(
            "entry must have positive jambs within the inner wall span",
        ));
    }
    let mut parts = Vec::new();
    let mut void = Value::Null;
    let part = |key: &str, lo: [i64; 3], size: [i64; 3]| json!({"key":key,"role":"wall","rect":{"origin_mm":lo,"size_mm":size},"repeats":[],"material":r.material,"basis":"explicit_concept_assumption","photo_region_note":r.basis_note});
    let walls = [
        ("south", 0, [-t, -t, z], w + 2 * t, t),
        ("north", 0, [-t, d, z], w + 2 * t, t),
        ("west", 1, [-t, 0, z], d, t),
        ("east", 1, [w, 0, z], d, t),
    ];
    for (name, axis, origin, length, thickness) in walls {
        let span = |start: i64, len: i64, base: i64, height: i64| {
            let mut lo = origin;
            lo[axis] += start;
            lo[2] += base;
            let mut size = [thickness, thickness, height];
            size[axis] = len;
            (lo, size)
        };
        if name != e.edge {
            let (o, s) = span(0, length, 0, h);
            parts.push(part(name, o, s));
        } else {
            let offset = e.offset_mm + if axis == 0 { t } else { 0 };
            let (o, s) = span(0, offset, 0, h);
            parts.push(part(&format!("{name}-a"), o, s));
            let (o, s) = span(offset + e.width_mm, length - offset - e.width_mm, 0, h);
            parts.push(part(&format!("{name}-b"), o, s));
            let (o, s) = span(offset, e.width_mm, e.height_mm, h - e.height_mm);
            parts.push(part(&format!("{name}-head"), o, s));
            let (o, s) = span(offset, e.width_mm, 0, e.height_mm);
            void = json!({"origin_mm":o,"size_mm":s});
        }
    }
    let prototype = json!({"key":r.key,"local_min_mm":[-t,-t,z],"extent_mm":[w+2*t,d+2*t,h],"parts":parts,"protected_voids":[void]});
    let receipt = json!({"prototype":r.key,"parameter_recipe":r,"space_annotation":{"role":r.space_role,"local_clear_boundary_xy_mm":[[0,0],[w,0],[w,d],[0,d]],"nominal_clear_floor_area_mm2":w*d,"base_mm":z,"height_mm":h,"occupancy_is_semantic_only":true,"source_basis":"adjustable_assumption","measurement_verified":false},"boundary_wall_members":prototype["parts"].as_array().unwrap().iter().map(|p|json!({"part":p["key"],"rect":p["rect"]})).collect::<Vec<_>>(),"entrance_clear_volume_mm":prototype["protected_voids"][0],"native_geometry_generated":false});
    Ok((prototype, receipt))
}
pub(crate) fn expand(v: &mut Value) -> Result<Option<Value>> {
    let Some(raw) = v
        .as_object_mut()
        .and_then(|o| o.remove("room_enclosure_families"))
    else {
        return Ok(None);
    };
    if v["evidence"] != json!({"kind":"explicit_concept"}) || v.get("module_repeat").is_some() {
        return Err(bad(
            "room enclosure is an adjustable explicit concept with ordinary flat instances",
        ));
    }
    let rows: Vec<Room> =
        serde_json::from_value(raw).map_err(|_| bad("room enclosure family records"))?;
    let mut receipts = Vec::new();
    for r in rows {
        let (p, receipt) = compile(&r)?;
        v["prototypes"]
            .as_array_mut()
            .ok_or_else(|| bad("prototypes array required"))?
            .push(p);
        receipts.push(receipt);
    }
    Ok(Some(
        json!({"schema":"tomoai.room-enclosure-family-plan/1","families":receipts,"geometry_and_occupancy_distinct":true,"measurement_verified":false,"project_write_authorized":false}),
    ))
}
pub(crate) fn schema() -> Value {
    let int = json!({"type":"integer"});
    let positive = json!({"type":"integer","minimum":1});
    let obj = |p: Value| json!({"type":"object","additionalProperties":false,"required":p.as_object().unwrap().keys().collect::<Vec<_>>(),"properties":p});
    let entrance = obj(
        json!({"edge":{"enum":["south","north","west","east"]},"offset_mm":positive,"width_mm":positive,"height_mm":positive}),
    );
    json!({"type":"array","items":obj(json!({"key":{"type":"string"},"space_role":{"enum":["room","corridor","core","shaft","lobby","other"]},"clear_size_mm":{"type":"array","items":positive,"minItems":2,"maxItems":2},"base_mm":int,"height_mm":positive,"thickness_mm":positive,"material":{"type":"string"},"entry":entrance,"basis_note":{"type":"string"}})),"description":"Explicit cardinal rectangular net room boundary; walls expand outside clear rectangle, one entry with explicit offset/width/height. Add ordinary instances referencing family key. Occupancy annotation is not solid geometry or measured evidence."})
}
pub(crate) fn changed(before: &Value, changes: &Value) -> Result<(Value, Value)> {
    let mut r: Room =
        serde_json::from_value(before.clone()).map_err(|_| bad("bound room parameters"))?;
    let c: Changes =
        serde_json::from_value(changes.clone()).map_err(|_| bad("room parameter changes"))?;
    if c.thickness_mm.is_none() && c.entry_width_mm.is_none() {
        return Err(bad("room parameter change required"));
    }
    if let Some(t) = c.thickness_mm {
        r.thickness_mm = t;
    }
    if let Some(w) = c.entry_width_mm {
        if w < r.entry.width_mm {
            return Err(bad(
                "narrowing a protected entrance requires explicit revised clearance intent",
            ));
        }
        r.entry.width_mm = w;
    }
    if serde_json::to_value(&r).unwrap() == *before {
        return Err(bad("room parameter change has no effect"));
    }
    compile(&r)
}
