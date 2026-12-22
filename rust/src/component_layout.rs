//! Generic orthogonal component instances and protected voids. The compiler
//! emits a planning-only native assembly and a document metadata template.
use crate::{
    architectural_assembly::prepare_assembly,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_INPUT: usize = 512 * 1024;
const LIMIT: i64 = 1_000_000_000;
const CAP: usize = 1024;
type V3 = [i64; 3];
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rect {
    origin_mm: V3,
    size_mm: V3,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    axis: usize,
    count: u8,
    pitch_mm: i64,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Pilotis,
    Floor,
    Core,
    Wall,
    FacadeFrame,
    BalconyRail,
    Glazing,
    ColorPanel,
    Roof,
    Other,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Basis {
    ReferenceImageEstimate,
    ExplicitConceptAssumption,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Evidence {
    ExplicitConcept,
    DeclaredPhoto { source_id: String, sha256: String },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    key: String,
    role: Role,
    rect: Rect,
    repeats: Vec<Repeat>,
    material: String,
    basis: Basis,
    photo_region_note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prototype {
    key: String,
    extent_mm: V3,
    parts: Vec<Part>,
    protected_voids: Vec<Rect>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    key: String,
    prototype: String,
    group: String,
    origin_mm: V3,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    key: String,
    rgb: [u8; 3],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    destination: String,
    units: String,
    building_key: String,
    evidence: Evidence,
    materials: Vec<Material>,
    prototypes: Vec<Prototype>,
    instances: Vec<Instance>,
}
fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 16
        && s.bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-')
}
fn bounded(v: i64) -> bool {
    (-LIMIT..=LIMIT).contains(&v)
}
fn positive(v: i64) -> bool {
    (1..=LIMIT).contains(&v)
}
fn add(a: V3, b: V3) -> Result<V3> {
    let mut out = [0; 3];
    for i in 0..3 {
        out[i] = a[i]
            .checked_add(b[i])
            .filter(|v| bounded(*v))
            .ok_or_else(|| bad("coordinate outside integer-mm budget"))?;
    }
    Ok(out)
}
impl Rect {
    fn ends(&self) -> Result<V3> {
        if self.origin_mm.iter().any(|x| !bounded(*x)) || self.size_mm.iter().any(|x| !positive(*x))
        {
            return Err(bad("invalid positive integer-mm rectangular extent"));
        }
        add(self.origin_mm, self.size_mm)
    }
    fn in_extent(&self, extent: V3) -> Result<()> {
        let hi = self.ends()?;
        if (0..3).any(|i| self.origin_mm[i] < 0 || hi[i] > extent[i]) {
            return Err(bad("component or protected void outside prototype extent"));
        }
        Ok(())
    }
    fn moved(self, by: V3) -> Result<Self> {
        let out = Self {
            origin_mm: add(self.origin_mm, by)?,
            size_mm: self.size_mm,
        };
        out.ends()?;
        Ok(out)
    }
}
struct Solid {
    name: String,
    rect: Rect,
    hi: V3,
}
impl Solid {
    fn new(name: String, rect: Rect) -> Result<Self> {
        Ok(Self {
            name,
            rect,
            hi: rect.ends()?,
        })
    }
    fn intersects(&self, other: &Self) -> bool {
        (0..3).all(|k| {
            self.rect.origin_mm[k].max(other.rect.origin_mm[k]) < self.hi[k].min(other.hi[k])
        })
    }
}
fn named_rows(a: &Value, k: &str) -> bool {
    a[k].as_array()
        .is_some_and(|r| r.iter().all(Value::is_object))
}
struct Seed {
    stage: V3,
    members: Vec<String>,
    parts: Vec<(String, Rect)>,
    voids: Vec<Rect>,
}
fn repeat_origins(part: &Part, remaining: usize) -> Result<Vec<V3>> {
    let mut rr = part.repeats.clone();
    rr.sort_by_key(|r| r.axis);
    if rr.len() > 2
        || rr.windows(2).any(|w| w[0].axis == w[1].axis)
        || rr
            .iter()
            .any(|r| r.axis > 2 || !(2..=32).contains(&r.count) || !positive(r.pitch_mm))
    {
        return Err(bad("only bounded independent positive orthogonal repeats"));
    }
    let n = rr.iter().map(|r| usize::from(r.count)).product::<usize>();
    if n > remaining {
        return Err(bad("prototype component budget exceeded"));
    }
    let mut out = vec![part.rect.origin_mm];
    for r in rr {
        let mut next = Vec::with_capacity(out.len() * usize::from(r.count));
        for prev in out {
            for i in 0..r.count {
                let mut d = [0; 3];
                d[r.axis] = r
                    .pitch_mm
                    .checked_mul(i64::from(i))
                    .ok_or_else(|| bad("repeat overflow"))?;
                next.push(add(prev, d)?);
            }
        }
        out = next;
    }
    Ok(out)
}
pub fn prepare_component_layout(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict component layout JSON required"))?;
    if !v.is_object()
        || !v["evidence"].is_object()
        || !["materials", "prototypes", "instances"]
            .iter()
            .all(|k| named_rows(&v, k))
        || v["prototypes"].as_array().unwrap().iter().any(|p| {
            !named_rows(p, "parts")
                || !named_rows(p, "protected_voids")
                || p["parts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|part| !part["rect"].is_object() || !named_rows(part, "repeats"))
        })
    {
        return Err(bad("named component layout records required"));
    }
    let mut r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid component layout fields"))?;
    if r.schema != "tomoai.component-layout/1"
        || r.destination != "new_isolated_checkpoint"
        || r.units != "mm"
        || !key(&r.building_key)
    {
        return Err(bad("unsupported schema, destination or unit"));
    }
    let (source_ref, evidence, photo_declared) = match &r.evidence {
        Evidence::ExplicitConcept => (
            "explicit-concept-assumption".to_owned(),
            json!({"state":"explicit_concept"}),
            false,
        ),
        Evidence::DeclaredPhoto { source_id, sha256 } => {
            if source_id.is_empty()
                || source_id.len() > 96
                || !source_id
                    .bytes()
                    .all(|x| x.is_ascii_alphanumeric() || x == b'_' || x == b'-')
                || sha256.len() != 64
                || !sha256
                    .bytes()
                    .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
            {
                return Err(bad("invalid source reference or digest"));
            }
            (
                format!("declared-photo:{source_id}:{sha256}"),
                json!({"state":"declared_only","source_id":source_id,"sha256":sha256}),
                true,
            )
        }
    };
    if !(1..=16).contains(&r.prototypes.len())
        || !(1..=128).contains(&r.instances.len())
        || !(1..=32).contains(&r.materials.len())
    {
        return Err(bad("prototype, instance or material count out of bounds"));
    }
    r.materials.sort_by(|a, b| a.key.cmp(&b.key));
    r.prototypes.sort_by(|a, b| a.key.cmp(&b.key));
    r.instances.sort_by(|a, b| a.key.cmp(&b.key));
    let mut materials = BTreeSet::new();
    for m in &r.materials {
        if !key(&m.key) || !materials.insert(m.key.as_str()) {
            return Err(bad("invalid or repeated material key"));
        }
    }
    let material_rows = r
        .materials
        .iter()
        .map(|m| json!({"key":m.key,"rgb":m.rgb}))
        .collect::<Vec<_>>();
    let mut families = Vec::new();
    let mut claims = Vec::new();
    let mut bindings = Vec::new();
    let mut seeds: BTreeMap<String, Seed> = BTreeMap::new();
    let mut staging_x = 0;
    let mut body_ids = BTreeSet::new();
    for p in &mut r.prototypes {
        if !key(&p.key)
            || seeds.contains_key(&p.key)
            || p.extent_mm.iter().any(|x| !positive(*x))
            || p.parts.is_empty()
            || p.protected_voids.len() > 32
        {
            return Err(bad("invalid prototype geometry"));
        }
        let mut seed = Seed {
            stage: [staging_x, 0, 0],
            members: Vec::new(),
            parts: Vec::new(),
            voids: p.protected_voids.clone(),
        };
        staging_x = add(seed.stage, [p.extent_mm[0], 0, 0])?[0];
        for rect in &seed.voids {
            rect.in_extent(p.extent_mm)?;
        }
        p.parts.sort_by(|a, b| a.key.cmp(&b.key));
        let mut seen = BTreeSet::new();
        for part in &p.parts {
            if !key(&part.key)
                || !seen.insert(part.key.as_str())
                || !materials.contains(part.material.as_str())
                || part.photo_region_note.trim().is_empty()
                || part.photo_region_note.len() > 256
                || part.photo_region_note.chars().any(char::is_control)
                || claims.len() >= 256
                || (!photo_declared && part.basis != Basis::ExplicitConceptAssumption)
            {
                return Err(bad(
                    "invalid part key, material, source basis or region note",
                ));
            }
            let c = format!("p{}-{}-{}", p.key.len(), p.key, part.key);
            claims.push(json!({"id":c,"basis":part.basis,"reference":source_ref,"statement":part.photo_region_note}));
            for (idx, origin_mm) in repeat_origins(part, CAP - families.len())?
                .into_iter()
                .enumerate()
            {
                let rect = Rect {
                    origin_mm,
                    size_mm: part.rect.size_mm,
                };
                rect.in_extent(p.extent_mm)?;
                let staged = rect.moved(seed.stage)?;
                let f = format!("{c}-{idx:03}");
                let body = format!("{f}-000-000");
                if !body_ids.insert(body.clone()) {
                    return Err(bad("duplicate derived body id"));
                }
                families.push(json!({"key":f,"role":part.role,"origin_mm":staged.origin_mm,"shape":{"kind":"box","size_mm":staged.size_mm},"repeats":[],"claims":[c],"appearance_hint":"neutral"}));
                bindings.push(json!({"body":body,"material":part.material}));
                seed.parts.push((body.clone(), rect));
                seed.members.push(body);
            }
        }
        seeds.insert(p.key.clone(), seed);
    }
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut occurrences: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut solids: Vec<Solid> = Vec::new();
    let mut voids: Vec<Solid> = Vec::new();
    let mut world = Vec::new();
    let mut world_voids = Vec::new();
    for i in &r.instances {
        if !key(&i.key)
            || !key(&i.group)
            || !seen.insert(i.key.as_str())
            || body_ids.contains(&i.key)
            || i.origin_mm.iter().any(|x| !bounded(*x))
        {
            return Err(bad("invalid instance or membership"));
        }
        let a = seeds
            .get(&i.prototype)
            .ok_or_else(|| bad("unknown instance prototype"))?;
        if solids.len() + a.parts.len() > CAP || voids.len() + a.voids.len() > CAP {
            return Err(bad("expanded world component or void budget exceeded"));
        }
        let t = add(i.origin_mm, a.stage.map(|x| -x))?;
        occurrences
            .entry(&i.prototype)
            .or_default()
            .push(json!({"key":i.key,"translation_mm":t}));
        groups.entry(&i.group).or_default().push(&i.key);
        for (idx, rect) in a.voids.iter().enumerate() {
            let placed = rect.moved(i.origin_mm)?;
            world_voids.push(json!({"instance":i.key,"bounds_mm":placed}));
            voids.push(Solid::new(format!("{}:void-{idx}", i.key), placed)?);
        }
        for (id, rect) in &a.parts {
            let rect = rect.moved(i.origin_mm)?;
            let solid = Solid::new(format!("{}:{id}", i.key), rect)?;
            if let Some(other) = solids.iter().find(|b| solid.intersects(b)) {
                return Err(bad(format!(
                    "positive volume overlap: {} with {}",
                    solid.name, other.name
                )));
            }
            world.push(
                json!({"instance":i.key,"definition_body":id,"bounds_mm":rect,"group":i.group}),
            );
            solids.push(solid);
        }
    }
    if let Some((a, b)) = solids
        .iter()
        .find_map(|a| voids.iter().find(|b| a.intersects(b)).map(|b| (a, b)))
    {
        return Err(bad(format!(
            "protected void intrusion: {} into {}",
            a.name, b.name
        )));
    }
    if occurrences.len() != seeds.len() {
        return Err(bad("unused prototype has no actual occurrence"));
    }
    let prototype_rows = seeds
        .iter()
        .map(|(k, s)| json!({"key":k,"members":s.members,"instances":occurrences[k.as_str()]}))
        .collect::<Vec<_>>();
    let group_rows = groups
        .into_iter()
        .map(|(k, members)| json!({"key":k,"members":members}))
        .collect::<Vec<_>>();
    if 2 + material_rows.len() + prototype_rows.len() + r.instances.len() + group_rows.len() > 256 {
        return Err(bad("existing native document batch budget exceeded"));
    }
    let req = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint","claims":claims,"families":families});
    let assembly = prepare_assembly(req.to_string().as_bytes())?;
    let compiled = assembly["components"]
        .as_array()
        .ok_or_else(|| bad("assembly did not return component identities"))?
        .iter()
        .map(|row| {
            row["id"]
                .as_str()
                .ok_or_else(|| bad("missing compiler body id"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if compiled != body_ids.iter().map(String::as_str).collect::<BTreeSet<_>>() {
        return Err(bad("assembly body mapping differs"));
    }
    Ok(
        json!({"schema":"tomoai.component-layout-plan/1","evidence":evidence,"survey_verified":false,"scope":"orthogonal_component_concept","assembly_plan":assembly,"world_components":world,"world_protected_voids":world_voids,"document_manifest_template":{"schema":"tomoai.reference-document-assembly/1","building_key":r.building_key,"checkpoint_sha256":null,"materials":material_rows,"bindings":bindings,"prototypes":prototype_rows,"groups":group_rows},"native_document_written":false,"actual_geometry_generated":false,"execution_authorized":false}),
    )
}
pub fn layout_schema() -> Value {
    fn obj(p: Value) -> Value {
        let r = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":r,"additionalProperties":false})
    }
    fn arr(s: Value, min: usize, max: usize) -> Value {
        json!({"type":"array","items":s,"minItems":min,"maxItems":max})
    }
    fn int(min: i64, max: i64) -> Value {
        json!({"type":"integer","minimum":min,"maximum":max})
    }
    let key = json!({"type":"string","pattern":"^[a-z0-9-]{1,16}$"});
    let axis = arr(int(-LIMIT, LIMIT), 3, 3);
    let size = arr(int(1, LIMIT), 3, 3);
    let rect = obj(json!({"origin_mm":axis,"size_mm":size}));
    let repeat = obj(json!({"axis":int(0,2),"count":int(2,32),"pitch_mm":int(1,LIMIT)}));
    let part = obj(
        json!({"key":key,"role":{"enum":["pilotis","floor","core","wall","facade_frame","balcony_rail","glazing","color_panel","roof","other"]},"rect":rect,"repeats":arr(repeat,0,2),"material":key,"basis":{"enum":["reference_image_estimate","explicit_concept_assumption"]},"photo_region_note":{"type":"string","minLength":1,"maxLength":256}}),
    );
    let proto = obj(
        json!({"key":key,"extent_mm":size,"parts":arr(part,1,256),"protected_voids":arr(rect,0,32)}),
    );
    let placed = obj(json!({"key":key,"prototype":key,"group":key,"origin_mm":axis}));
    let material = obj(json!({"key":key,"rgb":arr(int(0,255),3,3)}));
    let source = obj(
        json!({"kind":{"const":"declared_photo"},"source_id":{"type":"string","pattern":"^[a-zA-Z0-9_-]{1,96}$"},"sha256":{"type":"string","pattern":"^[0-9a-f]{64}$"}}),
    );
    let concept = obj(json!({"kind":{"const":"explicit_concept"}}));
    obj(
        json!({"schema":{"const":"tomoai.component-layout/1"},"destination":{"const":"new_isolated_checkpoint"},"units":{"const":"mm"},"building_key":key,"evidence":{"oneOf":[source,concept]},"materials":arr(material,1,32),"prototypes":arr(proto,1,16),"instances":arr(placed,1,128)}),
    )
}
