//! Built-in rectangular curtain-wall family, not a surface tessellation or
//! individual glass panes mislabeled as independent curtain walls.
use crate::types::{ErrorCode, Fault, Result};
use crate::window_family::{add, bounds, native_family_instance, Bounds};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FAMILY_ID: &str = "rectangular_curtain_wall/1";
type V3 = [i64; 3];
fn default_axis() -> String {
    "positive_x".into()
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: V3,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CurtainWall {
    family_id: String,
    key: String,
    #[serde(default = "default_axis")]
    wall_axis: String,
    width_mm: i64,
    height_mm: i64,
    columns: i64,
    rows: i64,
    mullion_width_mm: i64,
    transom_height_mm: i64,
    frame_depth_mm: i64,
    panel_depth_mm: i64,
    panel_offset_mm: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    column_clear_widths_mm: Option<Vec<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row_clear_heights_mm: Option<Vec<i64>>,
    #[serde(default)]
    spandrel_rows: Vec<usize>,
    frame_material: String,
    glass_material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spandrel_material: Option<String>,
    occurrences: Vec<Occurrence>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn turn(o: V3, s: V3, depth: i64, rotated: bool) -> (V3, V3) {
    if rotated {
        ([depth - o[1] - s[1], o[0], o[2]], [s[1], s[0], s[2]])
    } else {
        (o, s)
    }
}
fn geometry(o: V3, s: V3, analytic: bool) -> Value {
    if analytic {
        json!({"kind":"rect_prism","origin_mm":o,"size_mm":s})
    } else {
        json!({"origin_mm":o,"size_mm":s})
    }
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let req = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":req,"properties":p})
    };
    let key = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
    let length = json!({"type":"integer","minimum":1,"maximum":1000000000});
    let mut s = json!({"type":"array","minItems":1,"description":"One editable rectangular curtain-wall Block per type, continuous vertical mullions, segmented horizontal transoms and exact separate panels. Include edge bars. Dimensions are mm; no glazing physics or structural claims.","items":obj(json!({
        "family_id":{"const":FAMILY_ID},"key":key,"width_mm":length,"height_mm":length,"columns":{"type":"integer","minimum":1,"maximum":256},"rows":{"type":"integer","minimum":1,"maximum":256},
        "mullion_width_mm":length,"transom_height_mm":length,"frame_depth_mm":length,"panel_depth_mm":length,"panel_offset_mm":{"type":"integer","minimum":0,"maximum":1000000000},
        "frame_material":key,"glass_material":key,"occurrences":{"type":"array","minItems":1,"items":obj(json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-1000000000,"maximum":1000000000}}}))}
    }))});
    let p = &mut s["items"]["properties"];
    p["wall_axis"] = json!({"enum":["positive_x","positive_y"],"description":"Optional world span axis, default X. Origin lower corner of oriented bounds."});
    p["column_clear_widths_mm"] = json!({"type":"array","items":length,"description":"Optional exact clear widths in order. Sum plus (columns+1)*mullion_width equals width."});
    p["row_clear_heights_mm"] = json!({"type":"array","items":length,"description":"Optional exact clear heights bottom-up. Sum plus (rows+1)*transom_height equals height."});
    p["spandrel_rows"] = json!({"type":"array","items":{"type":"integer","minimum":0},"description":"Optional zero-based row indices bottom-up for opaque infill. No inferred actual inter-floor levels."});
    p["spandrel_material"] = key;
    s
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"source":"self_authored_builtin","display_name":"Rectangular modular curtain wall","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_component_layout / curtain_wall_families","native_representation":"single logical Block with exact non-overlapping mullions, transoms and panel bodies","regenerate_from_parameter_recipe":true,"native_blueprint_binding_persisted":false,"structural_verified":false})
}
pub(crate) fn expand(v: &mut Value, analytic: bool) -> Result<Option<Value>> {
    let Some(raw) = v
        .as_object_mut()
        .and_then(|o| o.remove("curtain_wall_families"))
    else {
        return Ok(None);
    };
    if v["evidence"] != json!({"kind":"explicit_concept"}) || v.get("module_repeat").is_some() {
        return Err(bad(
            "curtain wall families require explicit concept and flat authored instances",
        ));
    }
    let families: Vec<CurtainWall> = serde_json::from_value(raw).map_err(|_| {
        bad("curtain_wall_families: use the declared rectangular curtain-wall schema")
    })?;
    if families.is_empty() {
        return Err(bad("provide a curtain wall family"));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for f in families {
        let (w, h, d, pd, po) = (
            f.width_mm,
            f.height_mm,
            f.frame_depth_mm,
            f.panel_depth_mm,
            f.panel_offset_mm,
        );
        let (n, m) = (f.columns, f.rows);
        if f.family_id != FAMILY_ID
            || ![w, h, d, pd, f.mullion_width_mm, f.transom_height_mm]
                .iter()
                .all(|x| (1..=1_000_000_000).contains(x))
            || !(0..=d).contains(&po)
            || pd > d - po
            || !(1..=256).contains(&n)
            || !(1..=256).contains(&m)
            || f.occurrences.is_empty()
        {
            return Err(bad("curtain wall requires positive dimensions, panels fitting frame depth, and placements"));
        }
        let count = (n + 1) + n * (m + 1) + n * m;
        // Existing ordinary and analytic prototype part-row budget, not a
        // second competing geometry limit. One logical wall can be per floor.
        if count > 256 {
            return Err(bad("curtain wall exceeds existing 256 explicit prototype part rows; use a per-floor wall or fewer subdivisions"));
        }
        let rotated = match f.wall_axis.as_str() {
            "positive_x" => false,
            "positive_y" => true,
            _ => {
                return Err(bad(
                    "curtain wall span axis must be positive_x or positive_y",
                ))
            }
        };
        let opaque = f.spandrel_rows.iter().copied().collect::<BTreeSet<_>>();
        if opaque.len() != f.spandrel_rows.len()
            || opaque.iter().any(|i| *i >= m as usize)
            || (!opaque.is_empty() && f.spandrel_material.is_none())
        {
            return Err(bad(
                "spandrel rows require unique actual row indices and explicit material",
            ));
        }
        let (xs, xbar) = crate::rectangular_panel_grid::partition(
            w,
            n,
            f.mullion_width_mm,
            true,
            f.column_clear_widths_mm.as_deref(),
            1,
        )?;
        let (zs, zbar) = crate::rectangular_panel_grid::partition(
            h,
            m,
            f.transom_height_mm,
            true,
            f.row_clear_heights_mm.as_deref(),
            1,
        )?;
        let mut parts = Vec::new();
        let mut member_roles = Vec::new();
        let mut part = |key: String, role: &str, kind: &str, material: &str, o: V3, s: V3| {
            let (o, s) = turn(o, s, d, rotated);
            let mut row = json!({"key":key,"role":role,"material":material,"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Self-authored adjustable rectangular curtain wall; nominal dimensions."});
            row[if analytic { "shape" } else { "rect" }] = geometry(o, s, analytic);
            parts.push(row);
            member_roles.push(json!({"part":key,"kind":kind,"material":material,"bounds_mm":{"origin_mm":o,"size_mm":s}}));
        };
        for (i, (x, width)) in xbar.iter().enumerate() {
            part(
                format!("vm-{i:03}"),
                "facade_frame",
                "mullion",
                &f.frame_material,
                [*x, 0, 0],
                [*width, d, h],
            );
        }
        for (i, (x, width)) in xs.iter().enumerate() {
            for (j, (z, height)) in zbar.iter().enumerate() {
                part(
                    format!("hm-{i:03}-{j:03}"),
                    "facade_frame",
                    "transom",
                    &f.frame_material,
                    [*x, 0, *z],
                    [*width, d, *height],
                );
            }
            for (j, (z, height)) in zs.iter().enumerate() {
                let sp = opaque.contains(&j);
                let (role, kind, mat) = if sp {
                    (
                        "color_panel",
                        "spandrel",
                        f.spandrel_material.as_deref().unwrap(),
                    )
                } else {
                    ("glazing", "glass_panel", f.glass_material.as_str())
                };
                part(
                    format!("pn-{i:03}-{j:03}"),
                    role,
                    kind,
                    mat,
                    [*x, po, *z],
                    [*width, pd, *height],
                );
            }
        }
        let extent = if rotated { [d, w, h] } else { [w, d, h] };
        protos.push(json!({"key":f.key,"local_min_mm":[0,0,0],"extent_mm":extent,"parts":parts,"protected_voids":[]}));
        let mut bindings = Vec::new();
        for o in &f.occurrences {
            instances.push(
                json!({"key":o.key,"prototype":f.key,"group":o.group,"origin_mm":o.origin_mm}),
            );
            bindings.push(json!({"occurrence_key":o.key,"group":o.group,"bounds_mm":{"origin_mm":o.origin_mm,"size_mm":extent}}));
        }
        receipts.push(json!({"family_id":FAMILY_ID,"prototype":f.key,"parameter_recipe":f,"bindings":bindings,"member_roles":member_roles,"mullion_count":n+1,"transom_count":n*(m+1),"panel_count":n*m,"glass_panel_count":n*(m-opaque.len() as i64),"spandrel_panel_count":n*opaque.len() as i64,"one_logical_product_per_occurrence":true}));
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
        json!({"schema":"tomoai.rectangular-curtain-wall-family-plan/1","families":receipts,"project_write_authorized":false,"actual_geometry_generated":false}),
    ))
}
/// Called after actual native occurrence geometry verification. Bind the
/// planned grid roles to the exact native objects rather than names alone.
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
        .ok_or_else(|| bad("curtain-wall native graph missing"))?;
    let mut relations = Vec::new();
    for f in plan["rectangular_curtain_wall_families"]["families"]
        .as_array()
        .ok_or_else(|| bad("curtain wall family plan missing"))?
    {
        let prototype = f["prototype"]
            .as_str()
            .ok_or_else(|| bad("curtain-wall prototype"))?;
        for r in f["bindings"]
            .as_array()
            .ok_or_else(|| bad("curtain-wall bindings"))?
        {
            let i = r["occurrence_key"]
                .as_str()
                .ok_or_else(|| bad("curtain-wall occurrence"))?;
            let mut native = native_family_instance(graph, i, prototype, actual)?;
            let origin: V3 = serde_json::from_value(r["bounds_mm"]["origin_mm"].clone())
                .map_err(|_| bad("curtain-wall origin"))?;
            let mut covered = BTreeSet::new();
            for m in native["members"]
                .as_array_mut()
                .ok_or_else(|| bad("native curtain-wall member list"))?
            {
                let id = m["body_id"]
                    .as_str()
                    .ok_or_else(|| bad("native member ID"))?;
                let observed = actual
                    .get(&(i.to_owned(), id.to_owned()))
                    .ok_or_else(|| bad("native curtain-wall bounds"))?;
                let mut role = None;
                for part in f["member_roles"]
                    .as_array()
                    .ok_or_else(|| bad("curtain-wall part list"))?
                {
                    let local: V3 = serde_json::from_value(part["bounds_mm"]["origin_mm"].clone())
                        .map_err(|_| bad("curtain-wall member origin"))?;
                    let target = bounds(
                        &json!({"origin_mm":add(origin,local)?,"size_mm":part["bounds_mm"]["size_mm"]}),
                    )?;
                    if (0..3).all(|k| {
                        (observed.0[k] - target.0[k]).abs() <= 1e-9
                            && (observed.1[k] - target.1[k]).abs() <= 1e-9
                    }) {
                        if role.is_some() {
                            return Err(bad("ambiguous curtain-wall part relationship"));
                        }
                        role = Some(part);
                    }
                }
                let part = role.ok_or_else(|| bad("native curtain-wall part differs"))?;
                let key = part["part"]
                    .as_str()
                    .ok_or_else(|| bad("curtain-wall part key"))?;
                if !covered.insert(key) {
                    return Err(bad("duplicate curtain-wall part relationship"));
                }
                m["part"] = part["part"].clone();
                m["kind"] = part["kind"].clone();
                m["material_key"] = part["material"].clone();
            }
            if covered.len() != f["member_roles"].as_array().unwrap().len() {
                return Err(bad("incomplete curtain-wall member coverage"));
            }
            relations.push(json!({"family_id":FAMILY_ID,"occurrence_key":i,"logical_curtain_wall":native,"bounds_mm":r["bounds_mm"],"mullion_count":f["mullion_count"],"transom_count":f["transom_count"],"glass_panel_count":f["glass_panel_count"],"spandrel_panel_count":f["spandrel_panel_count"]}));
        }
    }
    Ok(
        json!({"schema":"tomoai.rectangular-curtain-wall-native-proof/1","state":"cold_curtain_wall_assembly_verified","logical_product_count":relations.len(),"native_relations":relations,"one_product_per_block_occurrence":true,"native_bounds_tolerance_m":1e-9,"structural_verified":false,"project_write_authorized":false}),
    )
}
pub(crate) fn verify_analytic_native(plan: &Value, cp: &Value) -> Result<Value> {
    let mut map = BTreeMap::new();
    for r in plan["world_components"]
        .as_array()
        .ok_or_else(|| bad("verified analytic occurrence list"))?
    {
        if r["shape"]["kind"] == "rect_prism" {
            map.insert(
                (
                    r["instance"]
                        .as_str()
                        .ok_or_else(|| bad("native instance"))?
                        .to_owned(),
                    r["definition_body"]
                        .as_str()
                        .ok_or_else(|| bad("native body"))?
                        .to_owned(),
                ),
                bounds(&r["shape"])?,
            );
        }
    }
    verify_native(plan, &map, cp)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(analytic: bool) -> Value {
        json!({"schema":if analytic{"tomoai.component-layout/2"}else{"tomoai.component-layout/1"},"destination":"new_isolated_checkpoint","units":"mm","building_key":"curtain-test","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"frame","rgb":[58,61,64]},{"key":"glass","rgb":[147,196,218]},{"key":"spandrel","rgb":[97,106,113]}],
            "prototypes":[],"instances":[],"curtain_wall_families":[{"family_id":FAMILY_ID,"key":"curtain","width_mm":6000,"height_mm":3300,"columns":4,"rows":2,"mullion_width_mm":60,"transom_height_mm":80,"frame_depth_mm":150,"panel_depth_mm":24,"panel_offset_mm":65,"row_clear_heights_mm":[600,2460],"spandrel_rows":[0],"frame_material":"frame","glass_material":"glass","spandrel_material":"spandrel",
                "occurrences":[{"key":"zone-a","group":"floor-one","origin_mm":[0,0,0]},{"key":"zone-b","group":"floor-one","origin_mm":[6500,0,0]}]}]})
    }
    fn alternate() -> Value {
        let mut r = request(true);
        let f = &mut r["curtain_wall_families"][0];
        for (k, v) in [
            ("width_mm", json!(6500)),
            ("height_mm", json!(3500)),
            ("columns", json!(3)),
            ("wall_axis", json!("positive_y")),
            ("mullion_width_mm", json!(125)),
            ("transom_height_mm", json!(125)),
            ("frame_depth_mm", json!(250)),
            ("panel_depth_mm", json!(125)),
            ("panel_offset_mm", json!(125)),
            ("row_clear_heights_mm", json!([625, 2500])),
            ("column_clear_widths_mm", json!([1875, 2125, 2000])),
        ] {
            f[k] = v;
        }
        r
    }
    #[test]
    fn curtain_wall_grid_is_one_definition_with_each_panel_and_bar() {
        let p = crate::component_layout::prepare_component_layout(
            &serde_json::to_vec(&request(false)).unwrap(),
        )
        .unwrap();
        let f = &p["rectangular_curtain_wall_families"]["families"][0];
        assert_eq!(p["world_components"].as_array().unwrap().len(), 50);
        assert_eq!(
            p["document_manifest_template"]["prototypes"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(f["mullion_count"], 5);
        assert_eq!(f["transom_count"], 12);
        assert_eq!(f["glass_panel_count"], 4);
        assert_eq!(f["spandrel_panel_count"], 4);
        let q = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&alternate()).unwrap(),
        )
        .unwrap();
        assert_eq!(q["world_components"].as_array().unwrap().len(), 38);
        assert_eq!(
            q["rectangular_curtain_wall_families"]["families"][0]["bindings"][0]["bounds_mm"]
                ["size_mm"],
            json!([250, 6500, 3500])
        );
    }
    #[test]
    #[ignore = "actual pinned local native CLI"]
    fn actual_mcp_native_curtain_wall_two_parameter_sets() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_CURTAIN_NATIVE_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, r) in [request(false), alternate()].into_iter().enumerate() {
            let analytic = i == 1;
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-curtain-wall-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":if analytic{"tomoai_prepare_analytic_component_layout"}else{"tomoai_prepare_component_layout"},"arguments":r}});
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
                &out.join(format!("curtain-{i}")),
            )
            .unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            let proof = &result["rectangular_curtain_wall_family_proof"];
            assert_eq!(proof["logical_product_count"], 2);
            assert_eq!(
                result["actual_occurrence_bounds_checked"],
                if analytic { 38 } else { 50 }
            );
            assert_eq!(
                proof["native_relations"][0]["logical_curtain_wall"]["members"]
                    .as_array()
                    .unwrap()
                    .len(),
                if analytic { 19 } else { 25 }
            );
            assert_eq!(result["project_write_authorized"], false);
        }
    }
}
