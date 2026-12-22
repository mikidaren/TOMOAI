//! Reference reconstruction planning lane for an already recognized natural
//! language goal. Consumes host-supplied semantic/source observations, not
//! arbitrary native commands and not model-written family tables. No network,
//! provider request, project access, CAD execution or confirmation.
use crate::{
    architectural_assembly::prepare_assembly,
    ask::{ask, AskOutcome},
    facade_observation::review_facade,
    goal::GoalKind,
    request::strict_json_bounded,
    roof_evidence::review_roof_grid,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub const MAX_REFERENCE_SESSION_BYTES: usize = 8 * 1024 * 1024;
const MAX_COMPONENTS: usize = 2048;
const BATCH_CAP: usize = 128;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    prompt: String,
    #[serde(default)]
    evidence: Option<Evidence>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    subject: String,
    frame: Frame,
    facades: Vec<Value>,
    #[serde(default)]
    roof_grid: Option<Value>,
    #[serde(default)]
    roof_alignment: Option<Alignment>,
    #[serde(default)]
    roof_visual: Option<VisualRoof>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VisualRoof {
    image: Value,
    depth_mm: i64,
    setback_mm: i64,
    side_mapping: String,
    height_basis: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Alignment {
    translation_mm: [i64; 3],
    basis: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    origin_mm: [i64; 3],
    length_mm: i64,
    depth_mm: i64,
    platform_z_mm: i64,
    platform_thickness_mm: i64,
    roof_z_mm: i64,
    roof_thickness_mm: i64,
    slab_elevations_mm: Vec<i64>,
    slab_thickness_mm: i64,
    section_stack: Option<crate::reference_section_stack::SectionStack>,
    parapet_height_mm: i64,
    parapet_thickness_mm: i64,
    supports: Supports,
    claims: Vec<Value>,
    claim_refs: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Supports {
    first_origin_mm: [i64; 3],
    count_x: u32,
    count_y: u32,
    pitch_x_mm: i64,
    pitch_y_mm: i64,
    top_width_mm: i64,
    bottom_width_mm: i64,
    depth_mm: i64,
    height_mm: i64,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn bounded(v: i64) -> bool {
    v.unsigned_abs() <= 100_000_000
}
fn size(v: i64) -> bool {
    (1..=1_000_000).contains(&v)
}
fn shape(key: &str, role: &str, origin: [i64; 3], size: [i64; 3], refs: &[String]) -> Value {
    json!({"key":key,"role":role,"origin_mm":origin,"shape":{"kind":"box","size_mm":size},"repeats":[],"claims":refs,"appearance_hint":"concrete"})
}
/// All modeled slab edges remain behind explicit visible facade panes. This
/// deliberately reserves a protected empty reveal rather than letting a
/// nominal full-width slab block a window. The structural design is unknown.
fn plan_frame(f: &Frame, front_inset: i64, end_inset: i64) -> Result<Value> {
    let [x, y, z] = f.origin_mm;
    if f.origin_mm.iter().any(|v| !bounded(*v))
        || [
            f.length_mm,
            f.depth_mm,
            f.platform_thickness_mm,
            f.roof_thickness_mm,
            f.slab_thickness_mm,
            f.parapet_height_mm,
            f.parapet_thickness_mm,
        ]
        .iter()
        .any(|&v| !size(v))
        || !bounded(f.platform_z_mm)
        || !bounded(f.roof_z_mm)
        || f.platform_z_mm < z
        || f.roof_z_mm <= f.platform_z_mm + f.platform_thickness_mm
        || f.slab_elevations_mm.len() > 128
        || f.slab_elevations_mm
            .windows(2)
            .any(|a| a[1] < a[0] + f.slab_thickness_mm)
        || f.slab_elevations_mm.iter().any(|&v| {
            !bounded(v)
                || v < f.platform_z_mm + f.platform_thickness_mm
                || v + f.slab_thickness_mm > f.roof_z_mm
        })
        || f.parapet_thickness_mm * 2 >= f.depth_mm.min(f.length_mm)
        || front_inset < 0
        || end_inset < 0
        || f.depth_mm <= front_inset
        || f.length_mm <= end_inset
        || f.claim_refs.is_empty()
    {
        return Err(bad("invalid frame extent, elevations or facade clearance"));
    }
    let p = &f.supports;
    if p.first_origin_mm.iter().any(|v| !bounded(*v))
        || p.first_origin_mm[2] != z
        || p.height_mm != f.platform_z_mm - z
        || [p.height_mm, p.top_width_mm, p.bottom_width_mm, p.depth_mm]
            .iter()
            .any(|&v| !size(v))
        || p.bottom_width_mm >= p.top_width_mm
        || (p.top_width_mm - p.bottom_width_mm) % 2 != 0
        || !(1..=128).contains(&p.count_x)
        || !(1..=128).contains(&p.count_y)
        || (p.count_x > 1 && (!size(p.pitch_x_mm) || p.pitch_x_mm < p.top_width_mm))
        || (p.count_y > 1 && (!size(p.pitch_y_mm) || p.pitch_y_mm < p.depth_mm))
    {
        return Err(bad("invalid support family"));
    }
    let [px, py, pz] = p.first_origin_mm;
    if px < x
        || py < y
        || px + p.top_width_mm + i64::from(p.count_x - 1) * p.pitch_x_mm > x + f.length_mm
        || py + p.depth_mm + i64::from(p.count_y - 1) * p.pitch_y_mm > y + f.depth_mm
    {
        return Err(bad("support outside frame"));
    }
    let mut reps = Vec::new();
    if p.count_x > 1 {
        reps.push(json!({"axis":0,"count":p.count_x,"pitch_mm":p.pitch_x_mm}));
    }
    if p.count_y > 1 {
        reps.push(json!({"axis":1,"count":p.count_y,"pitch_mm":p.pitch_y_mm}));
    }
    let mut families = vec![
        json!({"key":"support","role":"pilotis","origin_mm":[px,py,pz],"shape":{"kind":"trapezoid_prism","bottom_width_mm":p.bottom_width_mm,"top_width_mm":p.top_width_mm,"depth_mm":p.depth_mm,"height_mm":p.height_mm},"repeats":reps,"claims":f.claim_refs,"appearance_hint":"concrete"}),
    ];
    families.push(shape(
        "transfer",
        "floor",
        [x, y, f.platform_z_mm],
        [f.length_mm, f.depth_mm, f.platform_thickness_mm],
        &f.claim_refs,
    ));
    let section = if let Some(g) = &f.section_stack {
        if !f.slab_elevations_mm.is_empty() {
            return Err(bad(
                "legacy uniform slabs cannot coexist with section stack",
            ));
        }
        let (parts, zones, audit) = crate::reference_section_stack::compile(
            g,
            f.origin_mm,
            f.length_mm,
            f.depth_mm,
            front_inset,
            end_inset,
            f.platform_z_mm + f.platform_thickness_mm,
            f.roof_z_mm,
            &f.claim_refs,
        )?;
        families.extend(parts);
        Some((zones, audit))
    } else {
        None
    };
    for (n, &height) in f.slab_elevations_mm.iter().enumerate() {
        families.push(shape(
            &format!("slab-{n:03}"),
            "floor",
            [x, y + front_inset, height],
            [
                f.length_mm - end_inset,
                f.depth_mm - front_inset,
                f.slab_thickness_mm,
            ],
            &f.claim_refs,
        ));
    }
    families.push(shape(
        "roof-deck",
        "roof",
        [x, y, f.roof_z_mm],
        [f.length_mm, f.depth_mm, f.roof_thickness_mm],
        &f.claim_refs,
    ));
    let r = f.roof_z_mm + f.roof_thickness_mm;
    let t = f.parapet_thickness_mm;
    for (key, origin, s) in [
        (
            "parapet-a",
            [x, y, r],
            [f.length_mm, t, f.parapet_height_mm],
        ),
        (
            "parapet-b",
            [x, y + f.depth_mm - t, r],
            [f.length_mm, t, f.parapet_height_mm],
        ),
        (
            "parapet-c",
            [x, y + t, r],
            [t, f.depth_mm - 2 * t, f.parapet_height_mm],
        ),
        (
            "parapet-d",
            [x + f.length_mm - t, y + t, r],
            [t, f.depth_mm - 2 * t, f.parapet_height_mm],
        ),
    ] {
        families.push(shape(key, "roof", origin, s, &f.claim_refs));
    }
    let req = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint","claims":f.claims,"families":families});
    let mut plan = prepare_assembly(req.to_string().as_bytes())?;
    if let Some((zones, audit)) = section {
        plan["section_voids"] = json!(zones);
        plan["section_stack_audit"] = audit;
    }
    Ok(plan)
}
/// Only internal reviewed plan output reaches this concatenation. It may
/// contain only create-Box/create-Extrude; no external command wire accepted.
fn append(
    plan: &Value,
    prefix: &str,
    translation: [i64; 3],
    commands: &mut Vec<Value>,
    components: &mut Vec<Value>,
) -> Result<()> {
    let cs = plan["components"]
        .as_array()
        .ok_or_else(|| bad("internal component manifest missing"))?;
    if commands.len() + cs.len() > MAX_COMPONENTS {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "reference draft exceeds total component budget",
        ));
    }
    let before = commands.len();
    for c in cs {
        let mut row = c.clone();
        let id = row["id"]
            .as_str()
            .ok_or_else(|| bad("internal id missing"))?;
        row["id"] = json!(format!("{prefix}-{id}"));
        let origin = row["origin_mm"]
            .as_array()
            .ok_or_else(|| bad("internal origin missing"))?;
        let pos = (0..3)
            .map(|i| {
                origin[i]
                    .as_i64()
                    .and_then(|v| v.checked_add(translation[i]))
                    .filter(|v| bounded(*v))
                    .ok_or_else(|| bad("translated origin invalid"))
            })
            .collect::<Result<Vec<_>>>()?;
        row["origin_mm"] = json!(pos);
        row["source_stage"] = json!(prefix);
        components.push(row);
    }
    for b in plan["batches"]
        .as_array()
        .ok_or_else(|| bad("internal batches missing"))?
    {
        for c in b["commands"]
            .as_array()
            .ok_or_else(|| bad("internal commands missing"))?
        {
            let mut c = c.clone();
            let id = c["id"]
                .as_str()
                .ok_or_else(|| bad("internal body id missing"))?;
            c["id"] = json!(format!("{prefix}-{id}"));
            if translation != [0, 0, 0] {
                if c["type"] != "box" {
                    return Err(bad("translated evidence requires rectangular candidates"));
                }
                for (i, k) in ["x", "y", "z"].iter().enumerate() {
                    let old = c["placement"]["origin"][*k]
                        .as_f64()
                        .ok_or_else(|| bad("internal placement invalid"))?;
                    c["placement"]["origin"][*k] = json!(old + translation[i] as f64 / 1000.);
                }
            }
            if !matches!(c["type"].as_str(), Some("box" | "extrude_profile_options")) {
                return Err(bad("unexpected internal operation"));
            }
            commands.push(c);
        }
    }
    if commands.len() - before != cs.len() {
        return Err(bad("internal component/command mismatch"));
    }
    Ok(())
}
pub fn plan_reference_session(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_REFERENCE_SESSION_BYTES)
        .map_err(|_| bad("strict reference task JSON required"))?;
    if !v.is_object() {
        return Err(bad("named reference request required"));
    }
    if v["evidence"].is_object()
        && (!v["evidence"]["frame"].is_object() || !v["evidence"]["frame"]["supports"].is_object())
    {
        return Err(bad("named frame and support inputs required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid reference task"))?;
    if r.schema != "tomoai.reference-session/1" {
        return Err(bad("unsupported reference task schema"));
    }
    let route = ask(&r.prompt);
    let AskOutcome::GoalIntake { goal, .. } = &route.outcome else {
        return Ok(
            json!({"schema":"tomoai.reference-session-report/1","state":"goal_not_admitted","route":route,"model_calls":0,"network_calls":0,"execution_authorized":false,"actual_geometry_generated":false}),
        );
    };
    if goal.goal_kind != GoalKind::ReferenceReconstruction {
        return Err(bad("reference reconstruction goal required"));
    }
    let Some(e) = r.evidence else {
        return Ok(
            json!({"schema":"tomoai.reference-session-report/1","state":"needs_evidence_adapter","route":route,"next_stage":"host_authorized_source_search_and_multimodal_observations","model_calls":0,"network_calls":0,"execution_authorized":false,"actual_geometry_generated":false}),
        );
    };
    if e.subject.trim().is_empty()
        || e.subject.len() > 256
        || e.subject.chars().any(char::is_control)
        || e.facades.len() > 2
    {
        return Err(bad("invalid reference subject or facade count"));
    }
    let f = &e.frame;
    if f.origin_mm.iter().any(|v| !bounded(*v))
        || !size(f.length_mm)
        || !size(f.depth_mm)
        || !bounded(f.roof_z_mm)
        || !bounded(f.platform_z_mm)
        || !size(f.platform_thickness_mm)
    {
        return Err(bad("frame bounds invalid"));
    }
    let [x, y, _] = f.origin_mm;
    let mut front_inset = 0i64;
    let mut end_inset = 0i64;
    let mut reports = Vec::new();
    let mut face_plans = Vec::new();
    let mut protected_voids = Vec::new();
    for face in &e.facades {
        let p = &face["facade"];
        let orient = p["orientation"]
            .as_str()
            .ok_or_else(|| bad("facade orientation invalid"))?;
        let o = p["origin_mm"]
            .as_array()
            .filter(|x| x.len() == 3)
            .ok_or_else(|| bad("facade origin invalid"))?;
        let at = |i: usize| {
            o[i].as_i64()
                .filter(|v| bounded(*v))
                .ok_or_else(|| bad("facade origin invalid"))
        };
        let [ox, oy, oz] = [at(0)?, at(1)?, at(2)?];
        let w = p["width_mm"]
            .as_i64()
            .filter(|v| size(*v))
            .ok_or_else(|| bad("facade width invalid"))?;
        let h = p["height_mm"]
            .as_i64()
            .filter(|v| size(*v))
            .ok_or_else(|| bad("facade height invalid"))?;
        let inset = p["glass_inset_mm"]
            .as_i64()
            .filter(|v| size(*v))
            .ok_or_else(|| bad("facade inset invalid"))?
            + p["glass_thickness_mm"]
                .as_i64()
                .filter(|v| size(*v))
                .ok_or_else(|| bad("facade glass invalid"))?;
        if oz < f.platform_z_mm + f.platform_thickness_mm || oz + h > f.roof_z_mm {
            return Err(bad("facade intrudes slab or roof datum"));
        }
        let key = match orient {
            "negative_y" if front_inset == 0 && ox == x && oy == y && w == f.length_mm => {
                front_inset = inset;
                "front"
            }
            "positive_x"
                if end_inset == 0
                    && ox == x + f.length_mm
                    && oy >= y
                    && oy + w == y + f.depth_mm =>
            {
                end_inset = inset;
                "end"
            }
            _ => {
                return Err(bad(
                    "facade plane does not bind to frame or duplicate orientation",
                ))
            }
        };
        let report = review_facade(face.to_string().as_bytes())?;
        if report["assembly"].is_object() {
            let wall = p["wall_depth_mm"]
                .as_i64()
                .ok_or_else(|| bad("facade wall depth missing"))? as f64
                / 1000.;
            for c in report["assembly"]["batches"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|b| b["commands"].as_array().unwrap())
            {
                let id = c["id"].as_str().ok_or_else(|| bad("facade id missing"))?;
                if !id.starts_with("fa-pane-") {
                    continue;
                }
                let q = &c["placement"]["origin"];
                let (px, py, pz) = (
                    q["x"].as_f64().unwrap(),
                    q["y"].as_f64().unwrap(),
                    q["z"].as_f64().unwrap(),
                );
                let (w, d, h) = (
                    c["width"].as_f64().unwrap(),
                    c["depth"].as_f64().unwrap(),
                    c["height"].as_f64().unwrap(),
                );
                let (lo, hi) = if key == "front" {
                    (
                        [px, oy as f64 / 1000., pz],
                        [px + w, oy as f64 / 1000. + wall, pz + h],
                    )
                } else {
                    (
                        [ox as f64 / 1000. - wall, py, pz],
                        [ox as f64 / 1000., py + d, pz + h],
                    )
                };
                if let Some(detail) = report["concept_detail_rows"].as_array().and_then(|rows| {
                    rows.iter().find(|v| {
                        v["pane_family"]
                            .as_str()
                            .is_some_and(|k| id == format!("{k}-000-000"))
                    })
                }) {
                    if key != "front" {
                        return Err(bad("detail voids require front facade"));
                    }
                    let m = |k: &str| {
                        detail[k]
                            .as_i64()
                            .map(|n| n as f64 / 1000.)
                            .ok_or_else(|| bad("detail slot integer coordinates"))
                    };
                    let dep = m("parapet_depth_mm")?;
                    let hp = m("parapet_height_mm")?;
                    let web = m("web_mm")?;
                    let left = m("left_slot_width_mm")?;
                    let lower = m("lower_slot_z_mm")?;
                    let upper = m("upper_slot_z_mm")?;
                    let pane = format!("{key}-{id}");
                    // The front parapet occupies an explicit small portion.
                    // Verify the full clear recess behind it, both actual
                    // open slots, and the opening above; no masking errors.
                    protected_voids.push(json!({"pane":pane,"scope":"clear_deep_recess","min_m":[lo[0],lo[1]+dep,lo[2]],"max_m":hi}));
                    protected_voids.push(json!({"pane":pane,"scope":"left_parapet_slot","min_m":[lo[0],lo[1],lower],"max_m":[lo[0]+left,lo[1]+dep,upper]}));
                    protected_voids.push(json!({"pane":pane,"scope":"right_parapet_slot","min_m":[lo[0]+left+web,lo[1],lower],"max_m":[hi[0],lo[1]+dep,upper]}));
                    protected_voids.push(json!({"pane":pane,"scope":"above_parapet","min_m":[lo[0],lo[1],lo[2]+hp],"max_m":[hi[0],lo[1]+dep,hi[2]]}));
                } else {
                    protected_voids
                        .push(json!({"pane":format!("{key}-{id}"),"min_m":lo,"max_m":hi}));
                }
            }
            face_plans.push((key, report["assembly"].clone()));
        }
        let mut stage = json!({"stage":key,"candidate_region_count":report["candidate_region_count"],"directly_supported_region_count":report["observed_region_count"],"omitted_repeated_regions":report["omitted_repeated_regions"],"assembly_state":report["assembly_state"],"image_sha256":report["source_image_sha256"],"periodic_grid":report["periodic_grid_summary"],"claim_ledger":report["assembly"]["claims"]});
        if report["concept_detail_rows"].is_array() {
            stage["concept_detail_rows"] = report["concept_detail_rows"].clone();
        }
        reports.push(stage);
    }
    // The right side may not occupy the front wall/recess zone. Require the
    // caller to declare actual visible return rather than shrink it silently.
    if front_inset > 0 && end_inset > 0 {
        let end = e
            .facades
            .iter()
            .find(|v| v["facade"]["orientation"] == "positive_x")
            .unwrap();
        if end["facade"]["origin_mm"][1].as_i64().unwrap() < y + front_inset {
            return Err(bad(
                "perpendicular facade infringes protected corner recess",
            ));
        }
    }
    let frame = plan_frame(f, front_inset, end_inset)?;
    let mut cmds = Vec::new();
    let mut components = Vec::new();
    append(&frame, "frame", [0; 3], &mut cmds, &mut components)?;
    for (k, p) in face_plans {
        append(&p, k, [0; 3], &mut cmds, &mut components)?;
    }
    let mut roof_state = json!({"state":"needs_roof_evidence"});
    if e.roof_visual.is_some() && (e.roof_grid.is_some() || e.roof_alignment.is_some()) {
        return Err(bad(
            "choose separate sampled or visual roof variant, no silent mixing",
        ));
    }
    if let Some(visual) = e.roof_visual.as_ref() {
        let (assembly, state) = plan_visual_roof(f, &e.facades, visual)?;
        append(&assembly, "visual-roof", [0; 3], &mut cmds, &mut components)?;
        roof_state = state;
        roof_state["claim_ledger"] = assembly["claims"].clone();
    } else if let Some(grid) = e.roof_grid {
        let rr = review_roof_grid(grid.to_string().as_bytes())?;
        roof_state = json!({"state":"separate_sampled_surface_candidate","candidate_cells":rr["candidate_cells"],"rectangle_count":rr["rectangles"],"input_sha256":rr["input_sha256"]});
        if let Some(a) = e.roof_alignment {
            if a.basis != "explicit_conceptual_translation"
                || a.translation_mm.iter().any(|x| !bounded(*x))
                || a.translation_mm[2] < f.roof_z_mm + f.roof_thickness_mm
            {
                return Err(bad("roof alignment not admitted"));
            }
            if rr["assembly"].is_object() {
                // Every roof-candidate rectangle must fit the conceptual deck.
                for c in rr["assembly"]["batches"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|b| b["commands"].as_array().unwrap())
                {
                    let o = &c["placement"]["origin"];
                    let ox = o["x"].as_f64().unwrap() * 1000. + a.translation_mm[0] as f64;
                    let oy = o["y"].as_f64().unwrap() * 1000. + a.translation_mm[1] as f64;
                    if ox < x as f64 - 1e-6
                        || oy < y as f64 - 1e-6
                        || ox + c["width"].as_f64().unwrap() * 1000.
                            > (x + f.length_mm) as f64 + 1e-6
                        || oy + c["depth"].as_f64().unwrap() * 1000.
                            > (y + f.depth_mm) as f64 + 1e-6
                    {
                        return Err(bad("roof candidate exceeds declared frame"));
                    }
                }
                append(
                    &rr["assembly"],
                    "roof",
                    a.translation_mm,
                    &mut cmds,
                    &mut components,
                )?;
                roof_state["state"] = json!("translated_concept_candidates");
                roof_state["translation_mm"] = json!(a.translation_mm);
                roof_state["claim_ledger"] = rr["assembly"]["claims"].clone();
            }
        }
    } else if e.roof_alignment.is_some() {
        return Err(bad("roof alignment without source grid"));
    }
    let batches=cmds.chunks(BATCH_CAP).enumerate().map(|(i,c)|json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":i*BATCH_CAP,"commands":c})).collect::<Vec<_>>();
    let mut report = json!({"schema":"tomoai.reference-session-report/1","state":"partial_isolated_plan","subject":e.subject,"prompt":r.prompt,"input_sha256":digest(bytes),
 "stage_reports":{"frame_components":frame["component_count"],"frame_claims":frame["claims"],"facades":reports,"roof":roof_state},"recess_protection_mm":{"front":front_inset,"end":end_inset},
 "components":components,"batches":batches,"protected_voids":protected_voids,"component_count":cmds.len(),"missing":["trusted automatic source search/provider","image plane calibration authenticity","observed structural layout","interior and unobserved facade","independent native readback","live desktop confirmation"],
 "model_calls":0,"network_calls":0,"execution_authorized":false,"actual_geometry_generated":false,"multi_batch_atomic":false});
    if frame["section_voids"].is_array() {
        report["protected_section_voids"] = frame["section_voids"].clone();
        report["stage_reports"]["section_stack"] = frame["section_stack_audit"].clone();
    }
    Ok(report)
}

fn plan_visual_roof(f: &Frame, faces: &[Value], r: &VisualRoof) -> Result<(Value, Value)> {
    if !size(r.depth_mm)
        || !size(r.setback_mm)
        || r.side_mapping != "screen_left_negative_y_screen_right_positive_x"
        || !matches!(
            r.height_basis.as_str(),
            "projective_facade_height_proxy_above_parapet_explicit_concept"
                | "projective_box_silhouette_fit_explicit_concept"
        )
    {
        return Err(bad("visual roof depth/setback/concept mapping required"));
    }
    let review =
        crate::local_roof_silhouette::review_roof_silhouette(r.image.to_string().as_bytes())?;
    if review["state"] != "visible_reference_candidates" {
        return Err(bad("visual roof silhouette not supported"));
    }
    let mut image = r.image.clone();
    image["schema"] = json!("tomoai.local-facade-plane-image/1");
    let planes = crate::local_facade_planes::estimate_planes(image.to_string().as_bytes())?;
    if planes["state"] != "candidate_only" || faces.len() != 2 {
        return Err(bad("visual roof requires both locally observed facades"));
    }
    let oriented = ["negative_y", "positive_x"];
    for (i, o) in oriented.iter().enumerate() {
        let face = faces
            .iter()
            .find(|v| v["facade"]["orientation"] == *o)
            .ok_or_else(|| bad("visual roof facade mapping absent"))?;
        if face["rgb_sha256"] != r.image["rgb_sha256"]
            || face["calibration"]["basis"] != "local_image_plane_estimate"
            || face["calibration"]["corners_px"] != planes["planes"][i]["corners_px"]
        {
            return Err(bad(
                "visual roof must use identical locally estimated facade chart",
            ));
        }
    }
    let claims = json!([
    {"id":"roof-image-outline","basis":"reference_image_estimate","reference":format!("Local RGB SHA {}",review["rgb_sha256"].as_str().unwrap()),"statement":"Visible above-ridge silhouette supports only a projected interval; no roof object or hidden area identified."},
    {"id":"roof-visual-concept","basis":"explicit_concept_assumption","reference":"Explicit depth/setback; facade plane height proxy above parapet","statement":"Rectangular protrusions based on projected facade chart, conditional depth/setback and height proxy; no surveyed physical heights, identity, material, date or hidden roof."}
    ]);
    let [x, y, _] = f.origin_mm;
    let t = f.parapet_thickness_mm;
    let z = f.roof_z_mm + f.roof_thickness_mm;
    let camera = if r.height_basis == "projective_box_silhouette_fit_explicit_concept" {
        Some(crate::reference_camera::fit_from_reference_frame(
            &json!({"origin_mm":f.origin_mm,"length_mm":f.length_mm,"depth_mm":f.depth_mm,"roof_z_mm":f.roof_z_mm,"roof_thickness_mm":f.roof_thickness_mm,"parapet_height_mm":f.parapet_height_mm}),
            faces,
        )?)
    } else {
        None
    };
    let mut fit_reports = Vec::new();
    let mut families = Vec::new();
    let mut footprints: Vec<([i64; 2], [i64; 2])> = Vec::new();
    for o in review["observations"]
        .as_array()
        .ok_or_else(|| bad("visual roof observations"))?
    {
        let side_match = o["side"].as_str().ok_or_else(|| bad("visual roof side"))?;
        let i = match side_match {
            "screen_left" => 0,
            "screen_right" => 1,
            _ => return Err(bad("visual roof side")),
        };
        let face = faces
            .iter()
            .find(|v| v["facade"]["orientation"] == oriented[i])
            .unwrap();
        let fc = &face["facade"];
        let w = fc["width_mm"]
            .as_i64()
            .filter(|&x| size(x))
            .ok_or_else(|| bad("visual facade width"))?;
        let h = fc["height_mm"]
            .as_i64()
            .filter(|&x| size(x))
            .ok_or_else(|| bad("visual facade height"))?;
        let start = o["projected_facade_u_interval"][0]
            .as_f64()
            .filter(|u| (0.0..=1.0).contains(u))
            .ok_or_else(|| bad("visual chart outside facade"))?;
        let end = o["projected_facade_u_interval"][1]
            .as_f64()
            .filter(|u| (0.0..=1.0).contains(u))
            .ok_or_else(|| bad("visual chart outside facade"))?;
        let proxy = o["facade_plane_normalized_height_proxy"]
            .as_f64()
            .filter(|v| *v > 0. && *v <= 0.5)
            .ok_or_else(|| bad("visual height proxy"))?;
        let a = (start * w as f64).round() as i64;
        let b = (end * w as f64).round() as i64;
        let height = (h as f64 * proxy).round() as i64 + f.parapet_height_mm;
        if b <= a || !size(height) {
            return Err(bad("collapsed visual roof concept"));
        }
        let ox = fc["origin_mm"][0]
            .as_i64()
            .ok_or_else(|| bad("visual facade origin"))?;
        let oy = fc["origin_mm"][1]
            .as_i64()
            .ok_or_else(|| bad("visual facade origin"))?;
        let (mut origin, mut dims) = if i == 0 {
            (
                [ox + a, y + t + r.setback_mm, z],
                [b - a, r.depth_mm, height],
            )
        } else {
            (
                [x + f.length_mm - t - r.setback_mm - r.depth_mm, oy + a, z],
                [r.depth_mm, b - a, height],
            )
        };
        if let Some(camera) = &camera {
            let q = &planes["planes"][i]["corners_px"];
            let rho = |n: usize, k: usize| q[n][k].as_f64().ok_or_else(|| bad("ridge coordinate"));
            let ridge = [[rho(0, 0)?, rho(0, 1)?], [rho(1, 0)?, rho(1, 1)?]];
            let target = std::array::from_fn(|k| o["pixel_bbox"][k].as_u64().unwrap_or(0) as f64);
            let pad = (r.image["height"]
                .as_u64()
                .ok_or_else(|| bad("roof image height"))? as f64
                * 0.008)
                .ceil()
                .max(2.);
            let (lo, hi) = if i == 0 {
                (x + t, x + f.length_mm - t)
            } else {
                (y + t, y + f.depth_mm - t)
            };
            let fit = crate::reference_roof_fit::fit_visual_box(
                camera, origin, dims, i, lo, hi, ridge, pad, target,
            )?;
            origin = fit.origin_mm;
            dims = fit.size_mm;
            fit_reports.push(json!({"id":o["id"],"fit":fit}));
        }
        let lo = [origin[0], origin[1]];
        let hi = [lo[0] + dims[0], lo[1] + dims[1]];
        if lo[0] < x + t
            || lo[1] < y + t
            || hi[0] > x + f.length_mm - t
            || hi[1] > y + f.depth_mm - t
        {
            return Err(bad("visual roof concept outside deck interior"));
        }
        if footprints
            .iter()
            .any(|(a, b)| (0..2).all(|i| hi[i].min(b[i]) > lo[i].max(a[i])))
        {
            return Err(bad("visual roof candidates overlap"));
        }
        footprints.push((lo, hi));
        families.push(json!({"key":o["id"],"role":"roof","origin_mm":origin,"shape":{"kind":"box","size_mm":dims},"repeats":[],"claims":["roof-image-outline","roof-visual-concept"],"appearance_hint":"neutral"}));
    }
    let a=prepare_assembly(json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint","claims":claims,"families":families}).to_string().as_bytes())?;
    Ok((
        a,
        json!({"state":"visual_reference_only_concept_candidates","silhouette_review":review,"assumed_depth_mm":r.depth_mm,"assumed_setback_mm":r.setback_mm,"height_basis":r.height_basis,"hidden_roof_complete":false,"projective_camera":camera,"silhouette_fit_reports":fit_reports}),
    ))
}

pub fn reference_session_schema() -> Value {
    fn closed(p: Value, optional: &[&str]) -> Value {
        let required = p
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !optional.contains(&k.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":required,"additionalProperties":false})
    }
    let positive = json!({"type":"integer","minimum":1,"maximum":1000000});
    let pos = json!({"type":"integer","minimum":-100000000,"maximum":100000000});
    let xyz = json!({"type":"array","minItems":3,"maxItems":3,"items":pos});
    let support = closed(
        json!({"first_origin_mm":xyz,"count_x":{"type":"integer","minimum":1,"maximum":128},"count_y":{"type":"integer","minimum":1,"maximum":128},"pitch_x_mm":positive,"pitch_y_mm":positive,
        "top_width_mm":positive,"bottom_width_mm":positive,"depth_mm":positive,"height_mm":positive}),
        &[],
    );
    let claim = closed(
        json!({"id":{"type":"string"},"basis":{"enum":["reported","reference_image_estimate","explicit_concept_assumption"]},"reference":{"type":"string"},"statement":{"type":"string"}}),
        &[],
    );
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":positive});
    let stack = closed(
        json!({
            "policy":{"const":"typical_three_level_axis_spine_concept_unknown_service_band"},
            "period_mm":positive,"clear_mm":positive,"internal_mm":positive,"fire_mm":positive,
            "ideal_length_mm":positive,"ideal_depth_mm":positive,
            "lower_slab_start_mm":positive,"upper_slab_stop_mm":positive,
            "corridor_edges_mm":pair,"corridor_partition_mm":positive,
            "lower_cycles":{"type":"integer","minimum":1,"maximum":12},
            "upper_cycles":{"type":"integer","minimum":1,"maximum":12}
        }),
        &[],
    );
    let frame = closed(
        json!({"origin_mm":xyz,"length_mm":positive,"depth_mm":positive,"platform_z_mm":pos,"platform_thickness_mm":positive,"roof_z_mm":pos,"roof_thickness_mm":positive,"slab_elevations_mm":{"type":"array","maxItems":128,"items":pos},"slab_thickness_mm":positive,"parapet_height_mm":positive,"parapet_thickness_mm":positive,
        "section_stack":stack,"supports":support,"claims":{"type":"array","minItems":1,"maxItems":256,"items":claim},"claim_refs":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"string"}}}),
        &["section_stack"],
    );
    let evidence = closed(
        json!({"subject":{"type":"string"},"frame":frame,"facades":{"type":"array","maxItems":2,"items":crate::facade_observation::facade_schema()},
       "roof_grid":crate::roof_evidence::roof_grid_schema(),"roof_visual":closed(json!({"image":closed(json!({"schema":{"const":"tomoai.local-roof-silhouette-image/1"},"width":{"type":"integer","minimum":80,"maximum":1024},"height":{"type":"integer","minimum":80,"maximum":1024},"rgb_sha256":{"type":"string","pattern":"^[a-f0-9]{64}$"},"rgb_hex":{"type":"string","maxLength":1800000,"pattern":"^[a-f0-9]+$"}}),&[]),"depth_mm":positive,"setback_mm":positive,"side_mapping":{"const":"screen_left_negative_y_screen_right_positive_x"},"height_basis":{"enum":["projective_facade_height_proxy_above_parapet_explicit_concept","projective_box_silhouette_fit_explicit_concept"]}}),&[]),"roof_alignment":closed(json!({"translation_mm":xyz,"basis":{"const":"explicit_conceptual_translation"}}),&[])}),
        &["roof_grid", "roof_alignment", "roof_visual"],
    );
    closed(
        json!({"schema":{"const":"tomoai.reference-session/1"},"prompt":{"type":"string"},"evidence":evidence}),
        &["evidence"],
    )
}
