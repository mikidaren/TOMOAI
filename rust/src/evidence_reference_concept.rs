//! Bounded evidence-derived pilotis reference concept. The host selects
//! source identities, not dimensions or component families. Physical
//! source candidates remain separate from explicit unknown-dimension and
//! uniform-floor conceptual policy. Never claims as-built reconstruction.
use crate::{
    ask::{ask, AskOutcome},
    goal::{GoalKind, GoalSource},
    local_facade_planes::estimate_planes,
    reference_numeric_ledger::review_numeric_ledger,
    reference_session::plan_reference_session,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub const MAX_EVIDENCE_CONCEPT_BYTES: usize = 8 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    prompt: String,
    ledger_json: String,
    ledger_sha256: String,
    envelope_source_id: String,
    station_source_id: String,
    support_source_id: String,
    terrace_source_id: String,
    image: Image,
    policy: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    source_image_sha256: String,
    rgb_sha256: String,
    width: usize,
    height: usize,
    rgb_hex: String,
}
fn h(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn rows<'a>(ledger: &'a Value, source: &str, role: &str) -> Vec<&'a Value> {
    ledger["observations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["source_id"] == source && o["role"] == role)
        .collect()
}
fn number(v: &Value) -> Result<i64> {
    v["normalized_value"]
        .as_i64()
        .filter(|n| *n > 0 && *n <= 1_000_000)
        .ok_or_else(|| bad("positive reported value required"))
}
pub(crate) fn unique<'a>(l: &'a Value, s: &str, role: &str) -> Result<&'a Value> {
    let obs = rows(l, s, role);
    let values = obs
        .iter()
        .map(|x| number(x))
        .collect::<Result<BTreeSet<_>>>()?;
    if obs.is_empty() || values.len() != 1 {
        return Err(bad("required selected-source value missing or conflicting"));
    }
    Ok(obs[0])
}
fn span(v: &Value) -> Result<[u64; 2]> {
    serde_json::from_value(v["number_byte_span"].clone()).map_err(|_| bad("source byte spans"))
}
pub(crate) fn pair<'a>(l: &'a Value, source: &str) -> Result<(&'a Value, &'a Value)> {
    let lengths = rows(l, source, "length");
    let widths = rows(l, source, "width");
    let mut pairs = Vec::new();
    for a in lengths {
        for b in &widths {
            if a["source_sha256"] != b["source_sha256"]
                || a["epoch"] != b["epoch"]
                || a["datum"] != b["datum"]
                || [a, *b].iter().any(|v| {
                    !matches!(
                        v["entity_scope_hint"].as_str(),
                        Some("building_envelope_lexical_context" | "scope_unresolved")
                    )
                })
            {
                continue;
            }
            let x = span(a)?;
            let y = span(b)?;
            if x[1] <= y[0] && y[0] - x[1] <= 128 {
                pairs.push((a, *b))
            }
        }
    }
    if pairs.len() != 1 {
        return Err(bad(
            "unique adjacent selected-source envelope pair required",
        ));
    }
    Ok(pairs[0])
}
pub(crate) fn same_scope(a: &Value, b: &Value) -> bool {
    a["source_id"] == b["source_id"]
        && a["source_sha256"] == b["source_sha256"]
        && a["epoch"] == b["epoch"]
        && a["datum"] == b["datum"]
}
fn snap125(n: i64) -> i64 {
    ((n + 62) / 125) * 125
}
pub fn prepare_evidence_concept(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_EVIDENCE_CONCEPT_BYTES)
        .map_err(|_| bad("strict evidence concept request"))?;
    if !v.is_object() {
        return Err(bad("named evidence concept required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid evidence concept"))?;
    if r.schema != "tomoai.evidence-reference-concept/1"
        || r.policy != "mixed_source_pilotis_uniform_slabs_visual_concept_v1"
        || r.ledger_sha256 != sha(r.ledger_json.as_bytes())
        || !h(&r.image.source_image_sha256)
        || !h(&r.image.rgb_sha256)
    {
        return Err(bad("frozen evidence and explicit concept policy required"));
    }
    if !matches!(ask(&r.prompt).outcome,AskOutcome::GoalIntake{goal,..} if goal.goal_kind==GoalKind::ReferenceReconstruction&&goal.source==GoalSource::PublicResearch)
    {
        return Err(bad("reference public research goal required"));
    }
    let ledger = review_numeric_ledger(r.ledger_json.as_bytes())?;
    let (l, d) = pair(&ledger, &r.envelope_source_id)?;
    let portals = unique(&ledger, &r.station_source_id, "portal_frame_count")?;
    let pitch = unique(&ledger, &r.station_source_id, "portal_frame_pitch")?;
    let cols = unique(&ledger, &r.station_source_id, "column_count")?;
    let support = unique(&ledger, &r.support_source_id, "support_height")?;
    let terrace = unique(&ledger, &r.terrace_source_id, "roof_terrace_elevation")?;
    let slabs = unique(&ledger, &r.terrace_source_id, "slab_level_count")?;
    if !same_scope(portals, pitch) || !same_scope(portals, cols) || !same_scope(terrace, slabs) {
        return Err(bad("station and terrace source scope inconsistent"));
    }
    let (lm, dm, nx, px, count, zs, zt, nlevels) = (
        number(l)?,
        number(d)?,
        number(portals)?,
        number(pitch)?,
        number(cols)?,
        number(support)?,
        number(terrace)?,
        number(slabs)?,
    );
    if !(2..=64).contains(&nx)
        || count % nx != 0
        || count / nx != 2
        || !(4..=48).contains(&nlevels)
        || lm <= dm
        || zs >= zt
        || dm < 4000
    {
        return Err(bad(
            "reported roles outside two-row conceptual pilotis policy",
        ));
    }
    let ny = count / nx;
    let available = lm
        - (nx - 1)
            .checked_mul(px)
            .ok_or_else(|| bad("station span overflow"))?;
    let top_width = (available.min(3000) / 125) * 125;
    let bottom_width = snap125(top_width * 3 / 5);
    let depth = (2625i64.min(dm / 8) / 125) * 125;
    let ymargin = snap125(dm / 5);
    let py = dm - 2 * ymargin - depth;
    let platform = 750;
    let roof = 500;
    let slab = 250;
    let parapet = 750;
    let parapet_t = 250;
    let platform_top = zs + platform;
    let roof_bottom = zt - roof;
    if available < 750
        || top_width <= bottom_width
        || bottom_width <= 0
        || top_width > px
        || depth < 250
        || py < depth
        || roof_bottom <= platform_top
        || parapet_t * 2 >= dm
    {
        return Err(bad("declared policy structural bounds conflict"));
    }
    let mut elevations = Vec::new();
    for i in 1..nlevels - 1 {
        let top = platform_top + snap125(i * (zt - platform_top) / (nlevels - 1));
        let bottom = top - slab;
        if bottom < platform_top
            || top > roof_bottom
            || elevations.last().is_some_and(|x| bottom < *x + slab)
        {
            return Err(bad("assumed uniform slab grid collapses"));
        }
        elevations.push(bottom);
    }
    let planes=estimate_planes(json!({"schema":"tomoai.local-facade-plane-image/1","width":r.image.width,"height":r.image.height,"rgb_sha256":r.image.rgb_sha256,"rgb_hex":r.image.rgb_hex}).to_string().as_bytes())?;
    if planes["state"] != "candidate_only" {
        return Err(bad("local image two-plane observation not supported"));
    }
    let reported = [
        ("reported-length", l),
        ("reported-depth", d),
        ("reported-portal-count", portals),
        ("reported-portal-pitch", pitch),
        ("reported-column-count", cols),
        ("reported-support-height", support),
        ("reported-terrace", terrace),
        ("reported-slab-count", slabs),
    ];
    let mut claims = Vec::new();
    let mut claim_refs = Vec::new();
    for (id, o) in reported {
        claim_refs.push(id);
        claims.push(json!({"id":id,"basis":"reported","reference":format!("{} SHA {} number span {}",o["source_id"].as_str().unwrap(),o["source_sha256"].as_str().unwrap(),o["number_byte_span"]),"statement":format!("Reported lexical {} {} {}, identity/datum not surveyed.",o["role"].as_str().unwrap(),o["normalized_value"],o["normalized_unit"].as_str().unwrap())}));
    }
    for(id,statement)in [("assumed-common-datum","Selected report groups share an assumed local ground zero; reported terrace is roof deck top, not whole-building maximum."),("assumed-pilotis-layout","Assume two parallel rows of portal supports with fixed X stations and explicit conceptual trapezoid sizes/row offsets."),("assumed-uniform-slabs","Assume reported slab count includes first platform and roof deck, evenly conceptually spaced middle slabs on 125mm inferred grid, not actual duplex or street levels."),("assumed-facade-depths","Wall500mm, glass setback650mm, glass thickness125mm, return775mm are visual concept assumptions, not source measurements.")]{
  claim_refs.push(id);claims.push(json!({"id":id,"basis":"explicit_concept_assumption","reference":"versioned mixed-source concept policy","statement":statement}));
 }
    let frame = json!({"origin_mm":[0,0,0],"length_mm":lm,"depth_mm":dm,"platform_z_mm":zs,"platform_thickness_mm":platform,"roof_z_mm":roof_bottom,"roof_thickness_mm":roof,"slab_elevations_mm":elevations,"slab_thickness_mm":slab,"parapet_height_mm":parapet,"parapet_thickness_mm":parapet_t,"supports":{"first_origin_mm":[0,ymargin,0],"count_x":nx,"count_y":ny,"pitch_x_mm":px,"pitch_y_mm":py,"top_width_mm":top_width,"bottom_width_mm":bottom_width,"depth_mm":depth,"height_mm":zs},"claims":claims,"claim_refs":claim_refs});
    let return_mm = 775;
    let mut faces = Vec::new();
    let mut layout_decisions = Vec::new();
    for i in 0..2 {
        let width = if i == 0 { lm } else { dm - return_mm };
        let height = roof_bottom - platform_top;
        let rw = (width * 300 / height).clamp(32, 800);
        let mut face = json!({"schema":"tomoai.facade-observation/1","source_image_sha256":r.image.source_image_sha256,"rgb_sha256":r.image.rgb_sha256,"width":r.image.width,"height":r.image.height,"rgb_hex":r.image.rgb_hex,"calibration":{"corners_px":planes["planes"][i]["corners_px"],"rectified_width":rw,"rectified_height":300,"basis":"local_image_plane_estimate"},"facade":{"orientation":if i==0{"negative_y"}else{"positive_x"},"origin_mm":if i==0{[0,0,platform_top]}else{[lm,return_mm,platform_top]},"width_mm":width,"height_mm":height,"wall_depth_mm":500,"glass_inset_mm":650,"glass_thickness_mm":125},"dark_luma_max":75,"min_region_pixels":12,"periodic_grid":true,"include_repeated_hypotheses":false});
        match crate::facade_observation::review_facade(face.to_string().as_bytes()){
            Ok(_)=>layout_decisions.push(json!({"side":i,"mode":"periodic_observed","reason":"stable repeated image evidence"})),
            Err(fault) if matches!(fault.message.as_str(),"no stable repeated horizontal period"|"no supported facade zone")=>{
                face["periodic_grid"]=json!(false);
                crate::facade_observation::review_facade(face.to_string().as_bytes())?;
                layout_decisions.push(json!({"side":i,"mode":"direct_observation_only","reason":fault.message,"explicit_no_repeated_inference":true}));
            },
            Err(fault)=>return Err(fault)
        }
        faces.push(face);
    }
    let roof_image = json!({"schema":"tomoai.local-roof-silhouette-image/1","width":r.image.width,"height":r.image.height,"rgb_sha256":r.image.rgb_sha256,"rgb_hex":r.image.rgb_hex});
    let roof_review =
        crate::local_roof_silhouette::review_roof_silhouette(roof_image.to_string().as_bytes())?;
    // Separate roof evidence candidate; if unsupported, do not generate hidden roof parts.
    let mut e = json!({"subject":ledger["subject"],"frame":frame,"facades":faces});
    if roof_review["state"] == "visible_reference_candidates" {
        e["roof_visual"] = json!({"image":roof_image,"depth_mm":4000,"setback_mm":3500,"side_mapping":"screen_left_negative_y_screen_right_positive_x","height_basis":"projective_box_silhouette_fit_explicit_concept"});
    }
    let session =
        json!({"schema":"tomoai.reference-session/1","prompt":r.prompt,"evidence":e}).to_string();
    let plan = plan_reference_session(session.as_bytes())?;
    if plan["state"] != "partial_isolated_plan" {
        return Err(bad("evidence-derived concept plan not admitted"));
    }
    Ok(
        json!({"schema":"tomoai.evidence-reference-concept-report/1","state":"evidence_derived_concept_not_reconstruction","effective_session_json":session,"effective_session_sha256":sha(session.as_bytes()),"ledger_sha256":r.ledger_sha256,"reported_inputs":{"length_mm":lm,"depth_mm":dm,"portal_count":nx,"portal_pitch_mm":px,"column_count":count,"support_height_mm":zs,"terrace_top_mm":zt,"reported_slab_count":nlevels},"assumed_derived_inputs":{"support_top_width_mm":top_width,"support_bottom_width_mm":bottom_width,"support_row_pitch_mm":py,"support_row_margin_mm":ymargin,"concept_interior_slab_bottoms_mm":e["frame"]["slab_elevations_mm"],"wall_depth_mm":500,"glass_inset_mm":650,"glass_thickness_mm":125,"roof_depth_setback_mm":[4000,3500],"common_local_zero_assumed":true},"component_count":plan["component_count"],"candidate_recesses":plan["protected_voids"].as_array().unwrap().len(),"roof_state":plan["stage_reports"]["roof"]["state"],"facade_layout_decisions":layout_decisions,"manual_component_table_or_frame_not_supplied":true,"physical_layout_not_verified":true,"local_only_contains_private_evidence":true,"actual_geometry_generated":false,"execution_authorized":false,"actual_model_calls":0,"actual_network_calls":0}),
    )
}
