//! Self-authored railing along an explicit horizontal orthogonal path.
//! One native Block is one logical railing; neither source roof accessibility
//! nor engineering guard adequacy is inferred.
use crate::types::{ErrorCode, Fault, Result};
use crate::window_family::{add, bounds, native_family_instance, Bounds};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FAMILY_ID: &str = "rectangular_railing/1";
type P2 = [i64; 2];
type P3 = [i64; 3];
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: P3,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Infill {
    None,
    GlassPanel {
        depth_mm: i64,
        bottom_clearance_mm: i64,
        top_clearance_mm: i64,
        material: String,
    },
    SolidPanel {
        depth_mm: i64,
        bottom_clearance_mm: i64,
        top_clearance_mm: i64,
        material: String,
    },
    VerticalBalusters {
        depth_mm: i64,
        width_mm: i64,
        max_clear_gap_mm: i64,
        bottom_clearance_mm: i64,
        lower_rail_height_mm: i64,
        material: String,
    },
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rail {
    family_id: String,
    key: String,
    path_xy_mm: Vec<P2>,
    closed: bool,
    base_mm: i64,
    height_mm: i64,
    max_post_spacing_mm: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    explicit_station_offsets_mm: Option<Vec<Vec<i64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal_supports: Option<[bool; 2]>,
    post_size_mm: i64,
    handrail_width_mm: i64,
    handrail_height_mm: i64,
    post_material: String,
    handrail_material: String,
    infill: Infill,
    edge_role: String,
    occurrences: Vec<Occurrence>,
}
#[derive(Clone)]
struct Part {
    key: String,
    kind: &'static str,
    material: String,
    o: P3,
    s: P3,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn within(v: i64) -> bool {
    (1..=1_000_000_000).contains(&v)
}
fn centered(v: i64) -> bool {
    within(v) && v % 2 == 0
}
fn put(
    parts: &mut Vec<Part>,
    key: String,
    kind: &'static str,
    mat: &str,
    o: P3,
    s: P3,
) -> Result<()> {
    if parts.len() == 256 {
        return Err(bad("railing exceeds existing 256 explicit prototype part rows; use separate logical railing zones if intended"));
    }
    if s.iter().any(|n| *n <= 0) {
        return Err(bad("railing spacing leaves no positive member span"));
    }
    parts.push(Part {
        key,
        kind,
        material: mat.into(),
        o,
        s,
    });
    Ok(())
}
fn cross(p: P2, axis: usize, along: i64, across: i64, z: i64) -> P3 {
    let mut v = [p[0], p[1], z];
    v[axis] = along;
    v[1 - axis] = across;
    v
}
fn dimensions(axis: usize, length: i64, depth: i64, height: i64) -> P3 {
    if axis == 0 {
        [length, depth, height]
    } else {
        [depth, length, height]
    }
}
fn compile(f: &Rail) -> Result<(Vec<Part>, Vec<P2>, Vec<Value>)> {
    let (height, post, rail, rh, pitch) = (
        f.height_mm,
        f.post_size_mm,
        f.handrail_width_mm,
        f.handrail_height_mm,
        f.max_post_spacing_mm,
    );
    if f.family_id != FAMILY_ID
        || !within(height)
        || !centered(post)
        || !centered(rail)
        || !within(rh)
        || rh >= height
        || !within(pitch)
        || f.base_mm.unsigned_abs() > 1_000_000_000
        || f.path_xy_mm.len() < if f.closed { 3 } else { 2 }
        || f.path_xy_mm.len() > 256
        || f.path_xy_mm
            .iter()
            .flatten()
            .any(|n| n.unsigned_abs() > 1_000_000_000)
        || f.occurrences.is_empty()
        || !["roof_edge", "landing_edge", "balcony_edge", "other_edge"]
            .contains(&f.edge_role.as_str())
    {
        return Err(bad("railing needs explicit horizontal boundary, positive height/spacing, centered whole-mm post/handrail widths, and placements"));
    }
    let (z0, zt) = (f.base_mm, f.base_mm + height - rh);
    let mut stations = Vec::<P2>::new();
    let mut segments = Vec::<(usize, usize, usize)>::new();
    let mut seen = BTreeSet::new();
    stations.push(f.path_xy_mm[0]);
    seen.insert(f.path_xy_mm[0]);
    let edges = if f.closed {
        f.path_xy_mm.len()
    } else {
        f.path_xy_mm.len() - 1
    };
    let external = f.terminal_supports.unwrap_or([false, false]);
    if f.closed && external.iter().any(|v| *v) {
        return Err(bad(
            "external terminal supports are only valid on open rail paths",
        ));
    }
    if f.explicit_station_offsets_mm
        .as_ref()
        .is_some_and(|s| s.len() != edges)
    {
        return Err(bad(
            "explicit railing stations must cover each authored edge",
        ));
    }
    for i in 0..edges {
        let a = f.path_xy_mm[i];
        let b = f.path_xy_mm[(i + 1) % f.path_xy_mm.len()];
        let ax = if a[1] == b[1] && a[0] != b[0] {
            0
        } else if a[0] == b[0] && a[1] != b[1] {
            1
        } else {
            return Err(bad("railing path needs nonzero horizontal orthogonal segments; use explicit floor/landing boundary, not a sloped flight"));
        };
        let delta = b[ax] - a[ax];
        let len = delta.abs();
        let n = (len + pitch - 1) / pitch;
        let offsets = if let Some(s) = &f.explicit_station_offsets_mm {
            let row = &s[i];
            if row.len() < 2
                || row.len() > 257
                || row.first() != Some(&0)
                || row.last() != Some(&len)
                || row.windows(2).any(|w| w[1] <= w[0] || w[1] - w[0] > pitch)
            {
                return Err(bad("actual explicit station offsets must be ordered edge stations including both ends and respect maximum spacing"));
            }
            row[1..].to_vec()
        } else {
            if n > 256 {
                return Err(bad(
                    "railing station count exceeds existing prototype part-row budget",
                ));
            }
            (1..=n).map(|j| len * j / n).collect::<Vec<_>>()
        };
        for (j, offset) in offsets.iter().enumerate() {
            let mut p = a;
            p[ax] += delta.signum() * offset;
            let prev = stations.len() - 1;
            let next = if f.closed && i + 1 == edges && j + 1 == offsets.len() {
                0
            } else {
                if !seen.insert(p) {
                    return Err(bad("railing boundary repeats or crosses a support station"));
                }
                if stations.len() == 128 {
                    return Err(bad(
                        "posts and handrail caps exceed existing prototype part-row budget",
                    ));
                }
                stations.push(p);
                stations.len() - 1
            };
            if (stations[prev][ax] - stations[next][ax]).abs() <= post.max(rail) {
                return Err(bad(
                    "railing support stations too close for chosen post and cap sizes",
                ));
            }
            segments.push((prev, next, ax));
        }
    }
    let is_external = |i: usize| {
        (!f.closed) && ((i == 0 && external[0]) || (i + 1 == stations.len() && external[1]))
    };
    let mut parts = Vec::new();
    for (i, p) in stations.iter().enumerate() {
        if is_external(i) {
            continue;
        }
        put(
            &mut parts,
            format!("post-{i:03}"),
            "post",
            &f.post_material,
            [p[0] - post / 2, p[1] - post / 2, z0],
            [post, post, height - rh],
        )?;
        put(
            &mut parts,
            format!("cap-{i:03}"),
            "handrail_junction",
            &f.handrail_material,
            [p[0] - rail / 2, p[1] - rail / 2, zt],
            [rail, rail, rh],
        )?;
    }
    let mut connections = Vec::new();
    for (i, (ai, bi, ax)) in segments.iter().copied().enumerate() {
        let a = stations[ai];
        let b = stations[bi];
        let lo = a[ax].min(b[ax]);
        let hi = a[ax].max(b[ax]);
        let cross_pos = a[1 - ax];
        let (li, hi_idx) = if a[ax] < b[ax] { (ai, bi) } else { (bi, ai) };
        let margin = |idx: usize, section: i64| if is_external(idx) { 0 } else { section / 2 };
        let rail_lo = lo + margin(li, rail);
        let rail_hi = hi - margin(hi_idx, rail);
        let name = format!("rail-{i:03}");
        put(
            &mut parts,
            name.clone(),
            "handrail",
            &f.handrail_material,
            cross(a, ax, rail_lo, cross_pos - rail / 2, zt),
            dimensions(ax, rail_hi - rail_lo, rail, rh),
        )?;
        let internal = [ai, bi]
            .into_iter()
            .filter(|idx| !is_external(*idx))
            .collect::<Vec<_>>();
        let mut relation = json!({"handrail":name,"junctions":internal.iter().map(|idx|format!("cap-{idx:03}")).collect::<Vec<_>>(),"station_indices":internal,"actual_pitch_mm":hi-lo});
        if external.iter().any(|v| *v) {
            relation["external_terminal_station_indices"] = json!([ai, bi]
                .into_iter()
                .filter(|idx| is_external(*idx))
                .collect::<Vec<_>>());
        }
        connections.push(relation);
        let inner = lo + margin(li, post);
        let clear = hi - margin(hi_idx, post) - inner;
        let (kind, depth, bottom, top, mat, baluster) = match &f.infill {
            Infill::None => continue,
            Infill::GlassPanel {
                depth_mm,
                bottom_clearance_mm,
                top_clearance_mm,
                material,
            } => (
                "glass_panel",
                *depth_mm,
                *bottom_clearance_mm,
                *top_clearance_mm,
                material,
                None,
            ),
            Infill::SolidPanel {
                depth_mm,
                bottom_clearance_mm,
                top_clearance_mm,
                material,
            } => (
                "solid_panel",
                *depth_mm,
                *bottom_clearance_mm,
                *top_clearance_mm,
                material,
                None,
            ),
            Infill::VerticalBalusters {
                depth_mm,
                width_mm,
                max_clear_gap_mm,
                bottom_clearance_mm,
                lower_rail_height_mm,
                material,
            } => (
                "baluster",
                *depth_mm,
                *bottom_clearance_mm,
                0,
                material,
                Some((*width_mm, *max_clear_gap_mm, *lower_rail_height_mm)),
            ),
        };
        if !centered(depth)
            || depth > post
            || bottom < 0
            || top < 0
            || bottom >= height - rh
            || top >= height - rh - bottom
        {
            return Err(bad(
                "infill must fit within post depth and below the handrail",
            ));
        }
        let ih = height - rh - bottom - top;
        if let Some((bar, gap, lower)) = baluster {
            if !within(bar) || !within(gap) || lower <= 0 || lower >= ih {
                return Err(bad("vertical balusters need positive bar width/gap and lower rail height below handrail"));
            }
            let lower_key = format!("lower-{i:03}");
            put(
                &mut parts,
                lower_key.clone(),
                "lower_rail",
                mat,
                cross(a, ax, inner, cross_pos - depth / 2, z0 + bottom),
                dimensions(ax, clear, depth, lower),
            )?;
            connections.last_mut().unwrap()["lower_rail"] = json!(lower_key);
            let mut baluster_keys = Vec::new();
            let count = if clear <= gap {
                0
            } else {
                (clear - gap + bar + gap - 1) / (bar + gap)
            };
            if count > 256 || count * bar >= clear {
                return Err(bad("baluster width/spacing leaves no positive infill gap"));
            }
            if count > 0 {
                let free = clear - count * bar;
                let gaps = count + 1;
                let mut x = inner;
                for j in 0..count {
                    x += free / gaps + i64::from(j < free % gaps);
                    let key = format!("bal-{i:03}-{j:03}");
                    put(
                        &mut parts,
                        key.clone(),
                        kind,
                        mat,
                        cross(a, ax, x, cross_pos - depth / 2, z0 + bottom + lower),
                        dimensions(ax, bar, depth, ih - lower),
                    )?;
                    baluster_keys.push(key);
                    x += bar;
                }
            }
            connections.last_mut().unwrap()["balusters"] = json!(baluster_keys);
        } else {
            put(
                &mut parts,
                format!("panel-{i:03}"),
                kind,
                mat,
                cross(a, ax, inner, cross_pos - depth / 2, z0 + bottom),
                dimensions(ax, clear, depth, ih),
            )?;
        }
    }
    Ok((parts, stations, connections))
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let req = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":req,"properties":p})
    };
    let key = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
    let dim = json!({"type":"integer","minimum":1,"maximum":1000000000});
    let zero = json!({"type":"integer","minimum":0,"maximum":1000000000});
    let coord = json!({"type":"integer","minimum":-1000000000,"maximum":1000000000});
    let panel = |kind: &str| {
        obj(
            json!({"kind":{"const":kind},"depth_mm":dim,"bottom_clearance_mm":zero,"top_clearance_mm":zero,"material":key}),
        )
    };
    let mut schema = json!({"type":"array","minItems":1,"description":"Explicit horizontal straight or orthogonal folded railing; closed true means close the given last-to-first edge. Path coordinates are support centrelines; no inferred accessible roof or code compliance.","items":obj(json!({
        "family_id":{"const":FAMILY_ID},"key":key,"path_xy_mm":{"type":"array","minItems":2,"items":{"type":"array","minItems":2,"maxItems":2,"items":coord}},"closed":{"type":"boolean"},"base_mm":coord,"height_mm":dim,"max_post_spacing_mm":dim,"post_size_mm":dim,"handrail_width_mm":dim,"handrail_height_mm":dim,"post_material":key,"handrail_material":key,
        "edge_role":{"enum":["roof_edge","landing_edge","balcony_edge","other_edge"]},
        "infill":{"oneOf":[obj(json!({"kind":{"const":"none"}})),panel("glass_panel"),panel("solid_panel"),obj(json!({"kind":{"const":"vertical_balusters"},"depth_mm":dim,"width_mm":dim,"max_clear_gap_mm":dim,"bottom_clearance_mm":zero,"lower_rail_height_mm":dim,"material":key}))]},
        "occurrences":{"type":"array","minItems":1,"items":obj(json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":coord}}))}
    }))});
    schema["items"]["properties"]["explicit_station_offsets_mm"] = json!({"type":"array","description":"Optional actual per-edge station offsets from start; include 0 and edge length, preserve interior post centers.","items":{"type":"array","minItems":2,"items":zero},"maxItems":256});
    schema["items"]["properties"]["terminal_supports"] = json!({"type":"array","description":"Optional open-path start/end terminate at an external support face; omit duplicate internal endpoint post/cap. External source contact requires independent verification.","minItems":2,"maxItems":2,"items":{"type":"boolean"}});
    schema
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"source":"self_authored_builtin","display_name":"Horizontal rectangular-section railing, open or closed path","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_component_layout / railing_families","native_representation":"single logical Block, shared corner caps and separate exact posts, rails and infill","regenerate_from_parameter_recipe":true,"native_blueprint_binding_persisted":false,"source_boundary_support_verified":false,"code_compliance_verified":false})
}
pub(crate) fn expand(v: &mut Value, analytic: bool) -> Result<Option<Value>> {
    let Some(raw) = v.as_object_mut().and_then(|o| o.remove("railing_families")) else {
        return Ok(None);
    };
    if v["evidence"] != json!({"kind":"explicit_concept"}) || v.get("module_repeat").is_some() {
        return Err(bad(
            "railing families require explicit concept and flat authored instances",
        ));
    }
    let families: Vec<Rail> = serde_json::from_value(raw)
        .map_err(|_| bad("railing_families: use declared path, sections and infill schema"))?;
    if families.is_empty() {
        return Err(bad("provide a railing family"));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for f in families {
        let (parts, stations, connections) = compile(&f)?;
        let lo = std::array::from_fn::<_, 3, _>(|i| parts.iter().map(|p| p.o[i]).min().unwrap());
        let hi = std::array::from_fn::<_, 3, _>(|i| {
            parts.iter().map(|p| p.o[i] + p.s[i]).max().unwrap()
        });
        let extent = std::array::from_fn::<_, 3, _>(|i| hi[i] - lo[i]);
        let rows=parts.iter().map(|p|{
            let mut row=json!({"key":p.key,"role":"balcony_rail","material":p.material,"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Explicit adjustable horizontal railing boundary; no fall-protection or surveyed claim."});
            // A four-corner exact profile extrusion uses the existing nominal
            // whole-mm analytic path (no 125mm grid snapping).
            if analytic{row["shape"]=json!({"kind":"simple_profile_prism","origin_mm":p.o,"axis":2,"outline_mm":[[0,0],[p.s[0],0],[p.s[0],p.s[1]],[0,p.s[1]]],"depth_mm":p.s[2]});}
            else{row["rect"]=json!({"origin_mm":p.o,"size_mm":p.s});}
            row
        }).collect::<Vec<_>>();
        let roles=parts.iter().map(|p|json!({"part":p.key,"kind":p.kind,"material":p.material,"bounds_mm":{"origin_mm":p.o,"size_mm":p.s}})).collect::<Vec<_>>();
        protos.push(json!({"key":f.key,"local_min_mm":lo,"extent_mm":extent,"parts":rows,"protected_voids":[]}));
        let mut bindings = Vec::new();
        for o in &f.occurrences {
            instances.push(
                json!({"key":o.key,"prototype":f.key,"group":o.group,"origin_mm":o.origin_mm}),
            );
            let ext = f.terminal_supports.unwrap_or([false, false]);
            let is_external = |i: usize| (i == 0 && ext[0]) || (i + 1 == stations.len() && ext[1]);
            let support = stations
                .iter()
                .enumerate()
                .filter(|(i, _)| !is_external(*i))
                .map(|(_, p)| add(o.origin_mm, [p[0], p[1], f.base_mm]))
                .collect::<Result<Vec<_>>>()?;
            let mut binding = json!({"occurrence_key":o.key,"group":o.group,"instance_origin_mm":o.origin_mm,"bounds_mm":{"origin_mm":add(o.origin_mm,lo)?,"size_mm":extent},"nominal_support_points_mm":support});
            if ext.iter().any(|v| *v) {
                binding["external_terminal_nominal_points_mm"] = json!(stations
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| is_external(*i))
                    .map(|(_, p)| add(o.origin_mm, [p[0], p[1], f.base_mm]))
                    .collect::<Result<Vec<_>>>()?);
            }
            bindings.push(binding);
        }
        receipts.push(json!({"family_id":FAMILY_ID,"prototype":f.key,"parameter_recipe":f,"bindings":bindings,"member_roles":roles,"handrail_connections":connections,"station_count":stations.len(),"one_logical_product_per_occurrence":true,"source_support_surface_verified":false,"roof_accessibility_inferred":false}));
    }
    v["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("prototypes array required"))?
        .extend(protos);
    v["instances"]
        .as_array_mut()
        .ok_or_else(|| bad("instances array required"))?
        .extend(instances);
    Ok(Some(
        json!({"schema":"tomoai.rectangular-railing-family-plan/1","families":receipts,"actual_geometry_generated":false,"execution_authorized":false}),
    ))
}
fn touching(a: Bounds, b: Bounds) -> bool {
    (0..3).any(|i| {
        ((a.1[i] - b.0[i]).abs() <= 1e-9 || (b.1[i] - a.0[i]).abs() <= 1e-9)
            && (0..3)
                .filter(|k| *k != i)
                .all(|k| a.1[k].min(b.1[k]) - a.0[k].max(b.0[k]) > 1e-9)
    })
}
/// Native geometry has already been checked against the authored layout. Bind
/// actual physical members and verify each top-rail/cap nominal face contact.
pub(crate) fn verify_native(
    plan: &Value,
    actual: &BTreeMap<(String, String), Bounds>,
    cp: &Value,
) -> Result<Value> {
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .filter_map(|e| e.get("document"))
                .find(|g| g["schema"] == "tomo.document-graph/1")
        })
        .ok_or_else(|| bad("native railing graph"))?;
    let mut relations = Vec::new();
    for f in plan["rectangular_railing_families"]["families"]
        .as_array()
        .ok_or_else(|| bad("railing plan"))?
    {
        let prototype = f["prototype"]
            .as_str()
            .ok_or_else(|| bad("railing prototype"))?;
        for r in f["bindings"]
            .as_array()
            .ok_or_else(|| bad("railing bindings"))?
        {
            let i = r["occurrence_key"]
                .as_str()
                .ok_or_else(|| bad("railing occurrence"))?;
            let mut native = native_family_instance(graph, i, prototype, actual)?;
            let origin: P3 = serde_json::from_value(r["instance_origin_mm"].clone())
                .map_err(|_| bad("railing instance origin"))?;
            let mut matched = BTreeMap::new();
            for m in native["members"]
                .as_array_mut()
                .ok_or_else(|| bad("railing member list"))?
            {
                let id = m["body_id"].as_str().ok_or_else(|| bad("native body ID"))?;
                let observed = *actual
                    .get(&(i.to_owned(), id.to_owned()))
                    .ok_or_else(|| bad("native railing member bounds"))?;
                let mut role = None;
                for part in f["member_roles"]
                    .as_array()
                    .ok_or_else(|| bad("railing roles"))?
                {
                    let local: P3 = serde_json::from_value(part["bounds_mm"]["origin_mm"].clone())
                        .map_err(|_| bad("railing part origin"))?;
                    let target = bounds(
                        &json!({"origin_mm":add(origin,local)?,"size_mm":part["bounds_mm"]["size_mm"]}),
                    )?;
                    if (0..3).all(|a| {
                        (observed.0[a] - target.0[a]).abs() <= 1e-9
                            && (observed.1[a] - target.1[a]).abs() <= 1e-9
                    }) {
                        if role.is_some() {
                            return Err(bad("ambiguous railing member relationship"));
                        }
                        role = Some(part);
                    }
                }
                let part = role.ok_or_else(|| bad("native railing part differs"))?;
                let key = part["part"]
                    .as_str()
                    .ok_or_else(|| bad("railing part key"))?;
                if matched.insert(key, observed).is_some() {
                    return Err(bad("duplicate railing member"));
                }
                m["part"] = part["part"].clone();
                m["kind"] = part["kind"].clone();
                m["material_key"] = part["material"].clone();
            }
            if matched.len() != f["member_roles"].as_array().unwrap().len() {
                return Err(bad("incomplete native railing membership"));
            }
            let mut contacts = 0;
            let mut lower_contacts = 0;
            let mut baluster_contacts = 0;
            for e in f["handrail_connections"].as_array().unwrap() {
                let rail = *matched
                    .get(e["handrail"].as_str().unwrap())
                    .ok_or_else(|| bad("missing handrail"))?;
                for cap in e["junctions"].as_array().unwrap() {
                    if !touching(
                        rail,
                        *matched
                            .get(cap.as_str().unwrap())
                            .ok_or_else(|| bad("missing corner cap"))?,
                    ) {
                        return Err(bad("native handrail does not meet its junction cap"));
                    }
                    contacts += 1;
                }
                if let Some(lower) = e["lower_rail"].as_str() {
                    let lower = *matched
                        .get(lower)
                        .ok_or_else(|| bad("missing lower rail"))?;
                    for n in e["station_indices"].as_array().unwrap() {
                        let station = n.as_u64().unwrap();
                        if !touching(lower, matched[format!("post-{station:03}").as_str()]) {
                            return Err(bad("lower rail does not meet support post"));
                        }
                        lower_contacts += 1;
                    }
                    for b in e["balusters"].as_array().unwrap() {
                        let b = *matched
                            .get(b.as_str().unwrap())
                            .ok_or_else(|| bad("missing baluster"))?;
                        let supported_above = touching(b, rail)
                            || e["junctions"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|c| touching(b, matched[c.as_str().unwrap()]));
                        if !supported_above || !touching(b, lower) {
                            return Err(bad(
                                "baluster must meet both actual lower and upper rails",
                            ));
                        }
                        baluster_contacts += 2;
                    }
                }
            }
            let station_count = f["station_count"].as_u64().unwrap();
            let ext = f["parameter_recipe"]["terminal_supports"].as_array();
            for n in 0..station_count {
                if ext.is_some_and(|v| {
                    (n == 0 && v[0] == true) || (n + 1 == station_count && v[1] == true)
                }) {
                    continue;
                }
                if !touching(
                    matched[format!("post-{n:03}").as_str()],
                    matched[format!("cap-{n:03}").as_str()],
                ) {
                    return Err(bad("native support post does not meet cap"));
                }
            }
            let mut relation = json!({"family_id":FAMILY_ID,"occurrence_key":i,"logical_railing":native,"bounds_mm":r["bounds_mm"],"nominal_support_points_mm":r["nominal_support_points_mm"],"verified_nominal_handrail_cap_contacts":contacts,"verified_nominal_lower_rail_post_contacts":lower_contacts,"verified_nominal_baluster_end_contacts":baluster_contacts,"closed_boundary":f["parameter_recipe"]["closed"],"station_count":f["station_count"],"edge_role":f["parameter_recipe"]["edge_role"]});
            if ext.is_some_and(|v| v.iter().any(|x| x == true)) {
                relation["external_terminal_supports"] =
                    f["parameter_recipe"]["terminal_supports"].clone();
                relation["external_support_faces_verified"] = json!(false);
            }
            relations.push(relation);
        }
    }
    Ok(
        json!({"schema":"tomoai.rectangular-railing-native-proof/1","state":"cold_railing_assembly_verified","logical_product_count":relations.len(),"native_relations":relations,"source_support_surface_verified":false,"roof_accessibility_inferred":false,"native_bounds_tolerance_m":1e-9,"code_compliance_verified":false,"project_write_authorized":false}),
    )
}
pub(crate) fn verify_analytic_native(plan: &Value, cp: &Value) -> Result<Value> {
    let mut actual = BTreeMap::new();
    for r in plan["world_components"]
        .as_array()
        .ok_or_else(|| bad("verified analytic instances"))?
    {
        if r["shape"]["kind"] == "simple_profile_prism" {
            let lo: P3 = serde_json::from_value(r["bounds_mm"]["min_mm"].clone())
                .map_err(|_| bad("analytic bound minimum"))?;
            let hi: P3 = serde_json::from_value(r["bounds_mm"]["max_mm"].clone())
                .map_err(|_| bad("analytic bound maximum"))?;
            actual.insert(
                (
                    r["instance"]
                        .as_str()
                        .ok_or_else(|| bad("instance"))?
                        .into(),
                    r["definition_body"]
                        .as_str()
                        .ok_or_else(|| bad("body"))?
                        .into(),
                ),
                (lo.map(|n| n as f64 / 1000.), hi.map(|n| n as f64 / 1000.)),
            );
        }
    }
    verify_native(plan, &actual, cp)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(analytic: bool) -> Value {
        let mut r = json!({"schema":if analytic{"tomoai.component-layout/2"}else{"tomoai.component-layout/1"},"destination":"new_isolated_checkpoint","units":"mm","building_key":"railing-test","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"posts","rgb":[75,77,80]},{"key":"top","rgb":[90,94,98]},{"key":"infill","rgb":[130,180,200]}],
            "prototypes":[],"instances":[],"railing_families":[{"family_id":FAMILY_ID,"key":"guard","path_xy_mm":[[0,0],[3600,0]],"closed":false,"base_mm":0,"height_mm":1100,"max_post_spacing_mm":1200,"post_size_mm":50,"handrail_width_mm":60,"handrail_height_mm":50,"post_material":"posts","handrail_material":"top","infill":{"kind":"glass_panel","depth_mm":12,"bottom_clearance_mm":100,"top_clearance_mm":10,"material":"infill"},"edge_role":"landing_edge",
                "occurrences":[{"key":"edge-a","group":"floor-one","origin_mm":[0,0,0]}]}]});
        if analytic {
            let f = &mut r["railing_families"][0];
            f["path_xy_mm"] = json!([[0, 0], [2400, 0], [2400, 1800], [0, 1800]]);
            f["closed"] = json!(true);
            f["height_mm"] = json!(1150);
            f["edge_role"] = json!("roof_edge");
            f["infill"] = json!({"kind":"vertical_balusters","depth_mm":20,"width_mm":20,"max_clear_gap_mm":120,"bottom_clearance_mm":100,"lower_rail_height_mm":40,"material":"infill"});
        }
        r
    }
    fn external_terminal_request() -> Value {
        let mut r = request(true);
        let f = &mut r["railing_families"][0];
        f["path_xy_mm"] = json!([[0, 0], [2600, 0], [2600, 1800]]);
        f["closed"] = json!(false);
        f["edge_role"] = json!("balcony_edge");
        f["explicit_station_offsets_mm"] = json!([[0, 850, 1850, 2600], [0, 900, 1800]]);
        f["terminal_supports"] = json!([true, true]);
        r
    }
    #[test]
    fn external_terminal_faces_remove_duplicate_posts_and_keep_explicit_stations() {
        let r = external_terminal_request();
        let plan = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&r).unwrap(),
        )
        .unwrap();
        let f = &plan["rectangular_railing_families"]["families"][0];
        assert_eq!(f["station_count"], 6);
        let b = &f["bindings"][0];
        assert_eq!(
            b["nominal_support_points_mm"],
            json!([[850, 0, 0], [1850, 0, 0], [2600, 0, 0], [2600, 900, 0]])
        );
        assert_eq!(
            b["external_terminal_nominal_points_mm"],
            json!([[0, 0, 0], [2600, 1800, 0]])
        );
        let roles = f["member_roles"].as_array().unwrap();
        for absent in ["post-000", "cap-000", "post-005", "cap-005"] {
            assert!(!roles.iter().any(|p| p["part"] == absent));
        }
        let first = roles.iter().find(|x| x["part"] == "rail-000").unwrap();
        assert_eq!(first["bounds_mm"]["origin_mm"][0], 0);
        assert_eq!(first["bounds_mm"]["size_mm"][0], 820);
        let mut bad = r.clone();
        bad["railing_families"][0]["explicit_station_offsets_mm"] =
            json!([[0, 900, 2600], [0, 900, 1800]]);
        assert!(
            crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&bad).unwrap()
            )
            .is_err()
        );
    }
    #[test]
    #[ignore = "requires actual pinned local native CLI"]
    fn actual_external_terminal_railing_native() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_RAILING_EXTERNAL_NATIVE_OUT").unwrap(),
        );
        let r = external_terminal_request();
        let plan = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&r).unwrap(),
        )
        .unwrap();
        let actual = crate::reference_runner::run_agent_draft(
            &plan,
            &json!({"source_evidence":{"state":"explicit_concept"}}),
            &native,
            &pin,
            &out,
        )
        .unwrap();
        let proof = &actual["rectangular_railing_family_proof"]["native_relations"][0];
        assert_eq!(proof["external_terminal_supports"], json!([true, true]));
        assert_eq!(proof["external_support_faces_verified"], false);
        assert_eq!(proof["verified_nominal_handrail_cap_contacts"], 8);
        assert_eq!(actual["actual_geometry_generated"], true);
    }
    #[test]
    fn rectangle_closes_all_edges_without_duplicate_corner_posts() {
        for analytic in [false, true] {
            let raw = serde_json::to_vec(&request(analytic)).unwrap();
            let p = if analytic {
                crate::component_layout_analytic::prepare_analytic_component_layout(&raw).unwrap()
            } else {
                crate::component_layout::prepare_component_layout(&raw).unwrap()
            };
            let f = &p["rectangular_railing_families"]["families"][0];
            assert_eq!(f["station_count"], if analytic { 8 } else { 4 });
            assert_eq!(
                f["handrail_connections"].as_array().unwrap().len(),
                if analytic { 8 } else { 3 }
            );
            assert_eq!(
                p["world_components"].as_array().unwrap().len(),
                if analytic { 88 } else { 14 }
            );
            assert_eq!(
                p["document_manifest_template"]["prototypes"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
    }
    #[test]
    #[ignore = "requires actual pinned local native CLI"]
    fn actual_mcp_native_railing_open_and_closed() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_RAILING_NATIVE_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, analytic) in [false, true].into_iter().enumerate() {
            if !analytic && std::env::var_os("TOMOAI_RAILING_CLOSED_ONLY").is_some() {
                continue;
            }
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-railing-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":if analytic{"tomoai_prepare_analytic_component_layout"}else{"tomoai_prepare_component_layout"},"arguments":request(analytic)}});
            let reply = mcp
                .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
                .unwrap()
                .unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let p = env["result"]["structuredContent"].clone();
            let binding = json!({"tool":if analytic{"analytic_component_layout"}else{"component_layout"},"source_evidence":{"state":"explicit_concept"}});
            let result = crate::reference_runner::run_agent_draft(
                &p,
                &binding,
                &native,
                &pin,
                &out.join(format!("railing-{i}")),
            )
            .unwrap();
            let proof = &result["rectangular_railing_family_proof"];
            assert_eq!(
                result["actual_occurrence_bounds_checked"],
                if analytic { 88 } else { 14 }
            );
            assert_eq!(proof["logical_product_count"], 1);
            assert_eq!(
                proof["native_relations"][0]["verified_nominal_handrail_cap_contacts"],
                if analytic { 16 } else { 6 }
            );
            assert_eq!(proof["native_relations"][0]["closed_boundary"], analytic);
            assert_eq!(
                proof["native_relations"][0]["verified_nominal_baluster_end_contacts"],
                if analytic { 112 } else { 0 }
            );
            assert_eq!(
                proof["native_relations"][0]["verified_nominal_lower_rail_post_contacts"],
                if analytic { 16 } else { 0 }
            );
            assert_eq!(proof["source_support_surface_verified"], false);
            assert_eq!(proof["roof_accessibility_inferred"], false);
            assert_eq!(result["project_write_authorized"], false);
        }
    }
}
