//! One actual generated rectangular definition member -> bounded rectangular
//! subparts. Works with frozen initial legacy compiled drafts; no invented
//! historical recipe and no full-document regeneration.
use super::*;
use serde::{Deserialize, Serialize};
#[path = "component_split/facade_pattern.rs"]
pub mod facade_pattern;
#[path = "component_split/grouped_revision.rs"]
mod grouped_revision;
#[path = "component_split/stair_family_revision.rs"]
pub mod stair_family_revision;
pub(crate) fn read_current_floor_rect_bounds(
    body: &Value,
    instance: &Value,
) -> Result<([[i64; 3]; 2], [[f64; 3]; 2])> {
    grouped_revision::review_world_rect_bounds(body, instance)
}

#[path = "component_split/material.rs"]
mod material;
#[path = "component_split/material_groups.rs"]
pub mod material_groups;
#[path = "component_split/nominal_taper.rs"]
mod nominal_taper;
pub(crate) use nominal_taper::{
    bind_profile_storey_choice, profile_storey_agent_controls, run_profile_storey_verified,
};
#[path = "component_split/storey_core_revision.rs"]
pub mod storey_core_revision;
pub(crate) use nominal_taper::{load_world_profile_successor, VerifiedWorldProfile};
/// Host-only continuation of the current profile across explicitly selected,
/// cold verified tapered facade edit artifacts. The original profile proof is
/// bound once; each native successor is replayed without geometry authoring.
pub(crate) fn load_profile_storey_head(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    recovered: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
    previous_profile_edits: &[PathBuf],
) -> Result<VerifiedWorldProfile> {
    let mut h = load_world_profile_successor(
        draft,
        previous,
        attempt,
        recovered,
        manifest_raw,
        manifest_sha,
    )?;
    let mut seen = BTreeSet::new();
    for p in previous_profile_edits {
        if !p.is_absolute() {
            return Err(bad("explicit absolute previous profile edit required"));
        }
        let path = fs::canonicalize(p).map_err(|_| bad("previous profile edit directory"))?;
        if !seen.insert(path.clone()) {
            return Err(bad("duplicate previous profile edit directory"));
        }
        let r: Value = crate::request::strict_json_bounded(
            &read_bounded(&path.join("result.json"), 4 * 1024 * 1024)?,
            4 * 1024 * 1024,
        )
        .map_err(|_| bad("previous profile edit receipt JSON"))?;
        let ancestor = h.current_feedback_checkpoint()?;
        h = match r["schema"].as_str() {
            Some("tomoai.tapered-facade-grid-result/1") => {
                facade_pattern::tapered::replay_verified_successor(h, &path)?
            }
            Some("tomoai.profile-storey-core-revision-result/1") => {
                nominal_taper::replay_profile_storey_successor(h, &path)?
            }
            Some("tomoai.existing-palette-groups-result/1") => {
                material_groups::replay_profile_groups(h, &path)?
            }
            _ => return Err(bad("unsupported previous profile edit receipt")),
        };
        h.feedback_ancestors.push(ancestor);
    }
    Ok(h)
}
pub fn inspect_world_profile_successor(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    recovered: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
) -> Result<Value> {
    nominal_taper::inspect_world_profile_successor(
        draft,
        previous,
        attempt,
        recovered,
        manifest_raw,
        manifest_sha,
    )
}
#[path = "component_split/prewrite.rs"]
pub(crate) mod prewrite;
pub fn recover_world_profile(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    nominal_taper::recover_world_profile(
        draft,
        previous,
        attempt,
        manifest_raw,
        manifest_sha,
        native,
        pin,
        out,
        allowed,
    )
}
#[path = "component_split/resize.rs"]
mod resize;
#[path = "component_split/resize_world.rs"]
mod resize_world;
#[path = "component_split/scoped_box.rs"]
pub mod scoped_box;
#[path = "component_split/taper.rs"]
mod taper;
type Mm = [i64; 3];
struct Head {
    pins: Vec<InputPin>,
    candidate: Value,
    room_families: Value,
    cp: Value,
    cp_raw: Vec<u8>,
    binding: Value,
    receipt_sha: String,
    cp_sha: String,
    original_checkpoint_sha256: String,
    controls: Vec<Value>,
    placed: usize,
    previous_split_count: usize,
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(|| bad("split table missing"))
}
fn mm(v: &Value) -> Result<Mm> {
    serde_json::from_value(v.clone()).map_err(|_| bad("integer mm triple required"))
}
fn add(a: Mm, b: Mm) -> Result<Mm> {
    let mut r = [0; 3];
    for k in 0..3 {
        r[k] = a[k]
            .checked_add(b[k])
            .ok_or_else(|| bad("millimetre overflow"))?;
    }
    Ok(r)
}
fn names(s: &str) -> bool {
    (1..=16).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn load(draft: &Path, expected: Option<(&str, &str)>) -> Result<Head> {
    if !draft.is_absolute() {
        return Err(bad("absolute generated draft required"));
    }
    let draft = fs::canonicalize(draft).map_err(|_| bad("generated draft path"))?;
    let mut pins = Vec::new();
    let candidate_raw = pin_read(
        &mut pins,
        draft.join("agent-candidate.json"),
        8 * 1024 * 1024,
        None,
    )?;
    let receipt_raw = pin_read(
        &mut pins,
        draft.join("agent-draft-result.json"),
        4 * 1024 * 1024,
        expected.map(|p| p.0),
    )?;
    let binding_raw = pin_read(
        &mut pins,
        draft.join("agent-binding.json"),
        1024 * 1024,
        None,
    )?;
    let candidate: Value =
        serde_json::from_slice(&candidate_raw).map_err(|_| bad("candidate JSON"))?;
    let receipt: Value = serde_json::from_slice(&receipt_raw).map_err(|_| bad("receipt JSON"))?;
    let binding: Value = serde_json::from_slice(&binding_raw).map_err(|_| bad("binding JSON"))?;
    let cp_sha = str_key(&receipt["native_document"], "native_checkpoint_sha256")?.to_owned();
    if expected.is_some_and(|p| p.1 != cp_sha)
        || receipt["state"] != "isolated_native_document_verified"
        || receipt["binding"] != binding
        || receipt["candidate_sha256"] != digest(&candidate_raw)
        || binding["plan_sha256"] != digest(&candidate_raw)
        || receipt["project_write_authorized"] != false
        || candidate["schema"] != "tomoai.component-layout-plan/1"
        || candidate["evidence"]["state"] != "explicit_concept"
        || candidate["execution_authorized"] != false
        || candidate.get("declared_support").is_some()
        || candidate.get("fixed_window_families").is_some()
        || candidate["document_manifest_template"]["schema"]
            != "tomoai.reference-document-assembly/1"
        || binding["source_evidence"]
            .get("reported_envelope")
            .is_some()
    {
        return Err(bad(
            "verified flat rectangular generated concept without dependent family/support or bound envelope required",
        ));
    }
    let seed_path = draft.join("geometry/master.checkpoint.json");
    let seed = pin_read(
        &mut pins,
        seed_path.clone(),
        MAX_CP,
        Some(str_key(&receipt["geometry"], "checkpoint_sha256")?),
    )?;
    let cp_raw = pin_read(
        &mut pins,
        draft.join("document/master.checkpoint.json"),
        MAX_CP,
        Some(&cp_sha),
    )?;
    let cp: Value = serde_json::from_slice(&cp_raw).map_err(|_| bad("source checkpoint"))?;
    if cp["revision"] != receipt["native_document"]["native_revision"]
        || cp["cursor"] != rows(&cp["edits"])?.len()
    {
        return Err(bad("source revision not at verified history head"));
    }
    let rev = receipt["geometry"]["native_revision"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("seed revision"))?;
    let (seed_sha, bodies, bounds) = archive(&seed_path, rev)?;
    let cmds = crate::parametric_building::delta_commands(&candidate["assembly_plan"])?;
    if seed_sha != digest(&seed) || bodies.keys().ne(cmds.keys()) {
        return Err(bad("source seed mismatch"));
    }
    let mut manifest = candidate["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = json!(seed_sha);
    let proof = crate::reference_document_assembly::verify(
        &crate::reference_document_assembly::prepare(&encode(&manifest)?, &seed)?,
        &seed,
        &cp_raw,
    )?;
    if proof["native_graph_verified"] != true
        || proof["native_checkpoint_sha256"] != cp_sha
        || proof["source_body_archives_byte_identical"] != bodies.len()
    {
        return Err(bad("source graph differs from actual seed"));
    }
    verify_world(&candidate, &bounds)?;
    let g = graph(&cp)?;
    let mut native = BTreeMap::new();
    for o in rows(&g["objects"])? {
        let body: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("native body archive"))?;
        if native.insert(str_key(&body, "id")?.to_owned(), o).is_some() {
            return Err(bad("duplicate native body"));
        }
    }
    let mut components = BTreeMap::new();
    for c in rows(&candidate["assembly_plan"]["components"])? {
        if components.insert(str_key(c, "id")?, c).is_some() {
            return Err(bad("duplicate component"));
        }
    }
    let mut controls = Vec::new();
    for p in rows(&manifest["prototypes"])? {
        let key = str_key(p, "key")?;
        let prefix = format!("p{}-{key}-", key.len());
        let members = rows(&p["members"])?;
        let instances = rows(&p["instances"])?;
        let mut by_part = BTreeMap::<String, Vec<&str>>::new();
        for id in members {
            let id = id.as_str().ok_or_else(|| bad("member identity"))?;
            let c = components.get(id).ok_or_else(|| bad("member component"))?;
            let claims = rows(&c["claims"])?;
            if claims.len() != 1 {
                continue;
            }
            let Some(part) = claims[0].as_str().and_then(|s| s.strip_prefix(&prefix)) else {
                continue;
            };
            if names(part) {
                by_part.entry(part.into()).or_default().push(id);
            }
        }
        for (part, ids) in by_part {
            if ids.len() != 1 {
                continue;
            }
            let id = ids[0];
            let c = components[id];
            let o = native.get(id).ok_or_else(|| bad("member not native"))?;
            let origin = mm(&c["origin_mm"])?;
            let Some(w) = rows(&candidate["world_components"])?
                .iter()
                .find(|w| w["definition_body"] == id)
            else {
                continue;
            };
            let size = mm(&w["bounds_mm"]["size_mm"])?;
            if size.iter().any(|v| *v <= 0) {
                continue;
            }
            let end = add(origin, size)?;
            let actual = bounds[id];
            let cmd = command_bbox(&cmds[id])?;
            if (0..3).any(|k| {
                (origin[k] as f64 / 1000. - actual.0[k]).abs() > 1e-9
                    || (end[k] as f64 / 1000. - actual.1[k]).abs() > 1e-9
                    || (cmd.0[k] - actual.0[k]).abs() > 1e-9
                    || (cmd.1[k] - actual.1[k]).abs() > 1e-9
            }) {
                return Err(bad("accepted old box does not match actual source"));
            }
            let mat = rows(&manifest["bindings"])?
                .iter()
                .find(|b| b["body"] == id)
                .and_then(|b| {
                    rows(&manifest["materials"])
                        .ok()?
                        .iter()
                        .find(|m| m["key"] == b["material"])
                })
                .ok_or_else(|| bad("source material"))?;
            controls.push(json!({"prototype":key,"part":part,"role":c["role"],"size_mm":size,"first_world_origin_mm":w["bounds_mm"]["origin_mm"],"occurrence_count":instances.len(),"rgb":mat["rgb"],"body_id":id,"object_id":o["id"],"definition_id":o["owner"]["id"],"staged_origin_mm":origin}));
        }
    }
    if controls.is_empty() {
        return Err(bad("no single rectangular logical part in generated draft"));
    }
    verify_all_pins(&pins)?;
    let placed = rows(&candidate["world_components"])?.len();
    Ok(Head {
        pins,
        room_families: candidate["room_enclosure_families"]["families"].clone(),
        candidate,
        cp,
        cp_raw,
        binding,
        receipt_sha: digest(&receipt_raw),
        original_checkpoint_sha256: cp_sha.clone(),
        cp_sha,
        controls,
        placed,
        previous_split_count: 0,
    })
}
pub fn inspect_current(draft: &Path) -> Result<Value> {
    inspect_chain(draft, &[])
}
// Inspect all supported controls from one verified current chain, avoiding
// redundant reads of large native archives between independent tool offers.
pub(crate) fn inspect_agent_controls(draft: &Path, previous: &[PathBuf]) -> Result<Value> {
    inspect_agent_controls_with_facade(draft, previous, false)
}
pub(crate) fn inspect_agent_controls_with_facade(
    draft: &Path,
    previous: &[PathBuf],
    allow_facade_pattern: bool,
) -> Result<Value> {
    let candidate = read_bounded(&draft.join("agent-candidate.json"), 8 * 1024 * 1024)?;
    let c: Value = serde_json::from_slice(&candidate).map_err(|_| bad("component candidate"))?;
    if c["stair_plate_families"]["families"].is_array() {
        if !previous.is_empty() {
            return Err(bad(
                "further stair revisions require a bound current family recipe",
            ));
        }
        return stair_family_revision::inspect(draft);
    }
    let h = load_chain(draft, previous)?;
    let facade_count = h.placed;
    let facade = if allow_facade_pattern {
        Some(facade_pattern::eligible(&h)?)
    } else {
        None
    };
    let tiers = taper::inspect(&h)?;
    let nominal = nominal_taper::inspect(&h)?;
    let grouped = grouped_revision::controls(&h)?;
    let room_families = grouped_revision::room_controls(&h.room_families, &grouped);
    let mut controls = material::inspect(h, previous.len())?;
    if !room_families.is_empty() {
        controls["room_parameter_controls"] = json!(room_families);
    }
    controls["grouped_member_controls"] = json!(grouped);
    controls["verified_world_occurrence_count"] = json!(facade_count);
    if let Some(c) = facade {
        if !c.is_empty() && facade_count < 1024 {
            controls["facade_pattern_controls"] = json!(c);
            controls["facade_world_occurrences"] = json!(facade_count);
        }
    }
    for report in [&tiers, &nominal] {
        for key in ["receipt_sha256", "checkpoint_sha256", "revision"] {
            if report[key] != controls[key] {
                return Err(bad("tier controls changed during current inspection"));
            }
        }
    }
    if tiers["admitted"] == true && !rows(&tiers["tier_taper_controls"])?.is_empty() {
        controls["tier_taper_controls"] = tiers["tier_taper_controls"].clone();
    }
    if nominal["admitted"] == true {
        let eligible = rows(&nominal["tier_nominal_controls"])?;
        // Multi-station means physically contiguous existing Z intervals.
        // Expose only when at least one actual pair can share a station.
        let mut adjacent = BTreeSet::new();
        for row in eligible {
            let lo = mm(&row["world_nominal_bounds_mm"]["min_mm"])?;
            let hi = mm(&row["world_nominal_bounds_mm"]["max_mm"])?;
            for other in eligible {
                if row["instance"] == other["instance"] {
                    continue;
                }
                let ol = mm(&other["world_nominal_bounds_mm"]["min_mm"])?;
                let oh = mm(&other["world_nominal_bounds_mm"]["max_mm"])?;
                if hi[2] == ol[2] || oh[2] == lo[2] {
                    adjacent.insert(str_key(row, "instance")?);
                }
            }
        }
        let offered = eligible
            .iter()
            .filter(|r| r["instance"].as_str().is_some_and(|v| adjacent.contains(v)))
            .cloned()
            .collect::<Vec<_>>();
        if !offered.is_empty() {
            controls["tier_nominal_controls"] = json!(offered);
        }
    }
    Ok(controls)
}

pub(crate) fn frame(prompt: &str, controls: &Value) -> Result<Vec<u8>> {
    if controls["schema"] == "tomoai.stair-family-revision-controls/1" {
        return stair_family_revision::frame(prompt, controls);
    }

    let public=rows(&controls["controls"])?.iter().map(|v|json!({"prototype":v["prototype"],"part":v["part"],"role":v["role"],"size_mm":v["size_mm"],"first_world_origin_mm":v["first_world_origin_mm"],"occurrence_count":v["occurrence_count"],"rgb":v["rgb"],"material":v["material"]})).collect::<Vec<_>>();
    let mut packet = json!({"schema":"tomoai.component-split-turn/1","original":prompt,"current_controls":public,"offers":["split_rect_member","set_material","resize_member","stop"],"existing_palette":controls["palette_public"],"scope":"Replace one existing solid rectangular part with 2–64 distinct rectangular subparts. Every subpart origin is relative to the selected old box minimum (0,0,0), not world/staging; X,Y,Z positive integer mm sizes, all inside original size. No positive overlap; separate rails/posts at shared faces and leave requested visible gaps. No resize or movement of other components. Split inherits the current material. Alternatively set_material assigns one existing palette material to one current logical member; all its Block instances change together, no geometry changes. Choose only an exact palette name. resize_member changes one rectangular member preserving the same object/body and all shared instances. Give signed offset_mm relative to current minimum and positive size_mm; all values integer mm. Expansion or translation outside old volume requires exact native no-added-overlap and protected-void verification. Existing physical contacts may change, so do not claim bearing or structural safety. This creates editable concept detail, not measurement or structural verification. If uncertain or requested edit is unsupported, stop. Do not invent other fields or native IDs.","reply_contract":{"exactly_one_json_object":[{"type":"split_rect_member","prototype":"exact current prototype","part":"exact current part","parts":[{"key":"short unique lowercase ASCII","origin_mm":["X offset","Y offset","Z offset"],"size_mm":["positive X mm","positive Y mm","positive Z mm"]}]},{"type":"set_material","prototype":"exact current prototype","part":"exact current part","material":"exact existing palette name"},{"type":"resize_member","prototype":"exact current prototype","part":"exact current part","offset_mm":[0,0,0],"size_mm":["positive X mm","positive Y mm","positive Z mm"]},{"type":"stop","reason":"ambiguous_or_unsupported"}]}});
    if let Some(tiers) = controls.get("tier_taper_controls") {
        let public = rows(tiers)?.iter().map(|v|json!({
            "prototype":v["prototype"],"instance":v["instance"],"source_extent_mm":v["source_extent_mm"],
            "world_bounds_mm":v["world_bounds_mm"],"member_count":v["member_count"],"owned_void_count":v["owned_void_count"]
        })).collect::<Vec<_>>();
        if !public.is_empty() {
            packet["current_tier_controls"] = json!(public);
            packet["offers"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!("taper_tier"));
            packet["tier_taper_scope"] = json!("For a continuous tapered profile choose one listed instance; fork its shared prototype, preserving all other instances. The entire tier (all direct members, its owned protected voids) follows a single linear section mapping, with fixed existing Z bounds. Bottom/top XY offsets are relative to the original tier minimum, sizes positive; all values integer mm and grid-compatible, not guessed or snapped. Current native exact map requires 125 mm lattice factors at every member/void endpoint; the host proves actual geometry and overlap/void relations. Full-height source extent and view elevation are listed. Do not split/resize individual members instead if the requested taper cannot be satisfied. Select deform_owned_voids:true explicitly; no structural or survey claims.");
            packet["reply_contract"]["exactly_one_json_object"].as_array_mut().unwrap().insert(0,json!({
                "type":"taper_tier","prototype":"exact listed prototype","instance":"exact listed instance",
                "bottom_offset_mm":[0,0],"bottom_size_mm":["X mm","Y mm"],"top_offset_mm":[0,0],"top_size_mm":["X mm","Y mm"],"deform_owned_voids":true
            }));
        }
    }
    if let Some(tiers) = controls.get("tier_nominal_controls") {
        let public=rows(tiers)?.iter().map(|v|json!({
            "prototype":v["prototype"],"instance":v["instance"],"source_extent_mm":v["source_extent_mm"],
            "world_nominal_bounds_mm":v["world_nominal_bounds_mm"],"member_count":v["member_count"],
            "owned_void_count":v["owned_void_count"],"source_nominal_endpoint_deviation_mm_upper_bound":v["source_nominal_endpoint_deviation_mm_upper_bound"]
        })).collect::<Vec<_>>();
        if !public.is_empty() {
            packet["current_nominal_tiers"] = json!(public);
            packet["offers"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!("taper_world_profile"));
            packet["world_profile_scope"]=json!("For a continuous piecewise-planar silhouette of the existing editable concept, select 2–32 listed unique consecutive tier instances ordered bottom to top. Give exactly one more world XY rectangle station than instances. Each tier must keep its existing bottom/top Z from current nominal bounds; adjacent tiers share one station. Specify each station's world origin XY and positive width/depth in integer mm; use the user's desired profile, without inventing measured dimensions. This reconstructs the selected concept tier geometries from retained nominal sizes, not a surveyed or exact original-profile claim. Preserve all selected member/definition/instance identities and all other native rows; include deform_owned_voids:true so owned openings/air regions follow the same mapping. Unchanged boundary/whole-tier anchors may remain as they are; at least one selected tier must actually change. Actual native raw-material and void checks decide feasibility; no geometry authority, no support certification, no curved profile claim. Do not disguise the requested continuous profile as independent box resizes.");
            packet["reply_contract"]["exactly_one_json_object"].as_array_mut().unwrap().insert(0,json!({
                "type":"taper_world_profile","instances":["listed logical root in ascending Z"],
                "stations":[{"z_mm":"current boundary Z","origin_xy_mm":["world X mm","world Y mm"],"size_xy_mm":["positive width mm","positive depth mm"]}],
                "deform_owned_voids":true
            }));
        }
    }
    facade_pattern::model_frame(&mut packet, controls)?;
    grouped_revision::model_frame(&mut packet, controls)?;
    encode(&packet)
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    key: String,
    origin_mm: Mm,
    size_mm: Mm,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    TaperWorldProfile {
        instances: Vec<String>,
        stations: Vec<AgentStation>,
        deform_owned_voids: bool,
    },
    TaperTier {
        prototype: String,
        instance: String,
        bottom_offset_mm: [i64; 2],
        bottom_size_mm: [i64; 2],
        top_offset_mm: [i64; 2],
        top_size_mm: [i64; 2],
        deform_owned_voids: bool,
    },
    SplitRectMember {
        prototype: String,
        part: String,
        parts: Vec<Part>,
    },
    ResizeMember {
        prototype: String,
        part: String,
        offset_mm: Mm,
        size_mm: Mm,
    },
    SetMaterial {
        prototype: String,
        part: String,
        material: String,
    },
    Stop {
        reason: StopReason,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentStation {
    z_mm: i64,
    origin_xy_mm: [i64; 2],
    size_xy_mm: [i64; 2],
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum StopReason {
    AmbiguousOrUnsupported,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    receipt_sha256: String,
    checkpoint_sha256: String,
    revision: u64,
    prototype: String,
    part: String,
    parts: Vec<Part>,
}
fn boxes(parts: &[Part], size: Mm) -> Result<Vec<(Mm, Mm)>> {
    if !(2..=64).contains(&parts.len()) {
        return Err(bad("2..64 subparts required"));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for p in parts {
        let end = add(p.origin_mm, p.size_mm)?;
        if !names(&p.key)
            || !seen.insert(&p.key)
            || (0..3).any(|k| p.origin_mm[k] < 0 || p.size_mm[k] <= 0 || end[k] > size[k])
        {
            return Err(bad("subpart key, positive size or containment"));
        }
        if out
            .iter()
            .any(|(a, b): &(Mm, Mm)| (0..3).all(|k| p.origin_mm[k].max(a[k]) < end[k].min(b[k])))
        {
            return Err(bad("subparts have positive overlap"));
        }
        out.push((p.origin_mm, end));
    }
    Ok(out)
}
pub(crate) fn bind(raw: &[u8], controls: &Value) -> Result<Option<Vec<u8>>> {
    if controls["schema"] == "tomoai.stair-family-revision-controls/1" {
        return stair_family_revision::bind(raw, controls);
    }

    let value = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict split decision JSON"))?;
    if matches!(
        value["type"].as_str(),
        Some("revise_grouped_members" | "revise_room_parameters")
    ) {
        return grouped_revision::bind(raw, controls).map(Some);
    }
    if value["type"] == "refine_facade_pattern" {
        return facade_pattern::bind_model(raw, controls).map(Some);
    }
    let d: Decision = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict split decision JSON"))?,
    )
    .map_err(|_| bad("one split decision or stop required"))?;
    match d {
        Decision::Stop {
            reason: StopReason::AmbiguousOrUnsupported,
        } => Ok(None),
        Decision::TaperWorldProfile {
            instances,
            stations,
            deform_owned_voids,
        } => {
            if !(2..=32).contains(&instances.len())
                || stations.len() != instances.len() + 1
                || instances.iter().collect::<BTreeSet<_>>().len() != instances.len()
                || !deform_owned_voids
                || stations
                    .iter()
                    .any(|s| s.size_xy_mm.iter().any(|v| *v <= 0))
            {
                return Err(bad(
                    "choose consecutive current tiers and positive explicit world stations",
                ));
            }
            let offered = rows(&controls["tier_nominal_controls"])?;
            for (i, name) in instances.iter().enumerate() {
                let mut matches = offered.iter().filter(|v| v["instance"] == *name);
                let tier = matches
                    .next()
                    .ok_or_else(|| bad("selected nominal tier is not offered"))?;
                if matches.next().is_some() {
                    return Err(bad("ambiguous selected nominal tier"));
                }
                let lo = mm(&tier["world_nominal_bounds_mm"]["min_mm"])?;
                let hi = mm(&tier["world_nominal_bounds_mm"]["max_mm"])?;
                if stations[i].z_mm != lo[2] || stations[i + 1].z_mm != hi[2] || lo[2] >= hi[2] {
                    return Err(bad("each selected tier must preserve its current lower/upper Z station in order"));
                }
            }
            Ok(Some(encode(
                &json!({"schema":"tomoai.component-tier-world-profile/1",
                    "receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],
                    "instances":instances,"stations":stations,"deform_owned_voids":true,
                    "selected_nominal_concept_reconstruction":true
                }),
            )?))
        }
        Decision::TaperTier {
            prototype,
            instance,
            bottom_offset_mm,
            bottom_size_mm,
            top_offset_mm,
            top_size_mm,
            deform_owned_voids,
        } => {
            let tier = rows(&controls["tier_taper_controls"])?
                .iter()
                .find(|t| t["prototype"] == prototype && t["instance"] == instance)
                .ok_or_else(|| bad("selected exact tier not offered"))?;
            if !deform_owned_voids || bottom_size_mm.iter().chain(&top_size_mm).any(|v| *v <= 0) {
                return Err(bad(
                    "positive tier profile and explicit owned void transport required",
                ));
            }
            Ok(Some(encode(
                &json!({"schema":"tomoai.component-tier-taper/1",
                    "receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],
                    "revision":controls["revision"],"prototype":prototype,"instance":instance,
                    "source_extent_mm":tier["source_extent_mm"],
                    "bottom_offset_mm":bottom_offset_mm,"bottom_size_mm":bottom_size_mm,
                    "top_offset_mm":top_offset_mm,"top_size_mm":top_size_mm,"deform_owned_voids":true
                }),
            )?))
        }
        Decision::ResizeMember {
            prototype,
            part,
            offset_mm,
            size_mm,
        } => resize::bind(controls, &prototype, &part, offset_mm, size_mm).map(Some),
        Decision::SetMaterial {
            prototype,
            part,
            material,
        } => material::bind(controls, &prototype, &part, &material).map(Some),
        Decision::SplitRectMember {
            prototype,
            part,
            parts,
        } => {
            let c = rows(&controls["controls"])?
                .iter()
                .find(|c| c["prototype"] == prototype && c["part"] == part)
                .ok_or_else(|| bad("selected logical part absent"))?;
            boxes(&parts, mm(&c["size_mm"])?)?;
            Ok(Some(encode(
                &json!({"schema":"tomoai.component-split/1","receipt_sha256":controls["receipt_sha256"],"checkpoint_sha256":controls["checkpoint_sha256"],"revision":controls["revision"],"prototype":prototype,"part":part,"parts":parts}),
            )?))
        }
    }
}
fn fresh(checkpoint: &str, source: &str, p: &Part) -> Result<String> {
    let h = digest(&encode(&json!([
        "tomoai.component-split/1",
        checkpoint,
        source,
        p
    ]))?);
    Ok(format!(
        "{}-{}-8{}-a{}-{}",
        &h[..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    ))
}
// Compare a new identity-placed endpoint against the old exact binary64 sum;
// no tolerance expansion permits additional material beyond the old box.
fn sum_pair(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let v = s - a;
    (s, (a - (s - v)) + (b - v))
}
fn old_bounds(body: &Value) -> Result<([(f64, f64); 3], [(f64, f64); 3])> {
    let p = &body["placement"];
    if xyz(&p["x_axis"])? != [1., 0., 0.]
        || xyz(&p["y_axis"])? != [0., 1., 0.]
        || xyz(&p["normal"])? != [0., 0., 1.]
    {
        return Err(bad("old selected part not cardinal identity-oriented box"));
    }
    let o = xyz(&p["origin"])?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut vertices = Vec::new();
    for v in rows(&body["vertices"])? {
        let q = xyz(&v["position"])?;
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
        vertices.push(q);
    }
    if vertices.len() != 8
        || rows(&body["faces"])?.len() != 6
        || rows(&body["faces"])?.iter().any(|f| {
            f["surface"]["kind"] != "plane" || !rows(&f["inner_loops"]).is_ok_and(Vec::is_empty)
        })
        || rows(&body["edges"])?.len() != 12
        || rows(&body["edges"])?
            .iter()
            .any(|e| e["curve"]["kind"] != "line")
        || vertices
            .iter()
            .any(|q| (0..3).any(|k| q[k] != lo[k] && q[k] != hi[k]))
        || vertices
            .iter()
            .enumerate()
            .any(|(i, q)| vertices[..i].contains(q))
    {
        return Err(bad("old selected body not six-sided generated box"));
    }
    Ok((
        std::array::from_fn(|k| sum_pair(o[k], lo[k])),
        std::array::from_fn(|k| sum_pair(o[k], hi[k])),
    ))
}
fn contains_exact(old: &([(f64, f64); 3], [(f64, f64); 3]), new: ([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|k| {
        (new.0[k] > old.0[k].0 || new.0[k] == old.0[k].0 && old.0[k].1 <= 0.)
            && (new.1[k] < old.1[k].0 || new.1[k] == old.1[k].0 && old.1[k].1 >= 0.)
    })
}

// The archive's placement and its local endpoint coordinates are separate
// exact binary64 factors. Do not flatten them to one rounded endpoint when
// that would place new material outside the original member.
struct SplitChart {
    placement: Value,
    local_origin_mm: Mm,
}
fn local_box_bounds(body: &Value) -> Result<([f64; 3], [f64; 3])> {
    old_bounds(body)?; // cardinal frame and actual rectangular incidence
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in rows(&body["vertices"])? {
        let q = xyz(&v["position"])?;
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    Ok((lo, hi))
}
fn canonical_mm_factor(v: f64) -> Result<i64> {
    // This is recognition, not rounding geometry: the original factor must
    // equal the canonical re-encoding exactly.
    let m = (v * 1000.).round();
    if !m.is_finite() || m.abs() > (1_i64 << 26) as f64 || m / 1000. != v {
        return Err(bad("source chart factor is not canonical integer mm"));
    }
    Ok(m as i64)
}
fn split_chart(body: &Value, origin: Mm, size: Mm) -> Result<SplitChart> {
    let (lo, hi) = local_box_bounds(body)?;
    let placement = body["placement"].clone();
    let xyz = xyz(&placement["origin"])?;
    let mut local = [0; 3];
    let mut local_end = [0; 3];
    let mut frame_mm = [0; 3];
    for k in 0..3 {
        local[k] = canonical_mm_factor(lo[k])?;
        local_end[k] = canonical_mm_factor(hi[k])?;
        frame_mm[k] = canonical_mm_factor(xyz[k])?;
    }
    if add(frame_mm, local)? != origin || add(local, size)? != local_end {
        return Err(bad(
            "source chart factors do not match accepted logical box",
        ));
    }
    Ok(SplitChart {
        placement,
        local_origin_mm: local,
    })
}
struct PreparedSplit {
    chart: Option<SplitChart>,
    ids: Vec<String>,
    absolute: Vec<(Mm, Mm)>,
    commands: Vec<Value>,
    source: String,
    def: String,
    body_id: String,
    limits: ([(f64, f64); 3], [(f64, f64); 3]),
    occurrence_count: u64,
    next_count: usize,
}
fn prepare_split(h: &Head, c: &Value, parts: &[Part]) -> Result<PreparedSplit> {
    let size = mm(&c["size_mm"])?;
    let relative = boxes(parts, size)?;
    let origin = mm(&c["staged_origin_mm"])?;
    let occurrence_count = c["occurrence_count"]
        .as_u64()
        .ok_or_else(|| bad("occurrence count"))?;
    let placed = h.placed;
    let next_count = placed
        .checked_add((parts.len() - 1) * occurrence_count as usize)
        .filter(|n| *n <= 1024)
        .ok_or_else(|| bad("split occurrence budget"))?;
    let g = graph(&h.cp)?;
    let source = str_key(c, "object_id")?;
    let def = str_key(c, "definition_id")?;
    let body_id = str_key(c, "body_id")?;
    let old = rows(&g["objects"])?
        .iter()
        .find(|o| o["id"] == source)
        .ok_or_else(|| bad("source object missing"))?;
    if old["owner"]["id"] != def || old["mode"] != "definition_member" {
        return Err(bad("source owner changed"));
    }
    let old_body: Value = serde_json::from_str(str_key(&old["geometry"]["entity"], "archive")?)
        .map_err(|_| bad("source body JSON"))?;
    if old_body["id"] != body_id {
        return Err(bad("source body identity differs"));
    }
    let limits = old_bounds(&old_body)?;
    // Preserve the original canonical absolute path whenever it is already
    // an exact material subset. Only otherwise inherit the source chart.
    let mut needs_chart = false;
    for &(lo, hi) in &relative {
        let a = add(origin, lo)?;
        let b = add(origin, hi)?;
        if !contains_exact(
            &limits,
            (a.map(|v| v as f64 / 1000.), b.map(|v| v as f64 / 1000.)),
        ) {
            needs_chart = true;
        }
    }
    let chart = if needs_chart {
        Some(split_chart(&old_body, origin, size)?)
    } else {
        None
    };
    let mut commands = Vec::new();
    let mut ids = Vec::new();
    let mut absolute = Vec::new();
    let mut newids = BTreeSet::new();
    let old_allocated = rows(&h.cp["allocated_document"])?;
    for (p, (lo, hi)) in parts.iter().zip(relative) {
        let id = fresh(&h.cp_sha, source, p)?;
        if old_allocated.iter().any(|v| v == &id)
            || !newids.insert(id.clone())
            || [
                "objects",
                "definitions",
                "instances",
                "groups",
                "materials",
                "layers",
            ]
            .iter()
            .any(|t| rows(&g[*t]).is_ok_and(|a| a.iter().any(|v| v["id"] == id)))
        {
            return Err(bad("fresh replacement identity collision"));
        }
        let a = add(origin, lo)?;
        let b = add(origin, hi)?;
        let bid = format!("replace-{id}");
        if let Some(chart) = &chart {
            let ca = add(chart.local_origin_mm, lo)?;
            let cb = add(chart.local_origin_mm, hi)?;
            commands.push(json!({"type":"box_bounds_mm","id":bid,"min_mm":ca,"max_mm":cb}));
            commands.push(json!({"type":"set_placement","entity":bid,"placement":chart.placement}));
        } else {
            commands.push(json!({"type":"box_bounds_mm","id":bid,"min_mm":a,"max_mm":b}));
        }
        ids.push(id);
        absolute.push((a, b));
    }

    Ok(PreparedSplit {
        chart,
        ids,
        absolute,
        commands,
        source: source.into(),
        def: def.into(),
        body_id: body_id.into(),
        limits,
        occurrence_count,
        next_count,
    })
}
fn prove_split(
    h: &Head,
    prep: &PreparedSplit,
    parts: &[Part],
    seed: &Path,
    seed_raw: &[u8],
) -> Result<(Value, Value)> {
    let ids = &prep.ids;
    let source = prep.source.as_str();
    let def = prep.def.as_str();
    let body_id = prep.body_id.as_str();
    let limits = prep.limits;
    let g = graph(&h.cp)?;
    let old = rows(&g["objects"])?
        .iter()
        .find(|o| o["id"] == source)
        .ok_or_else(|| bad("source object absent"))?;
    let (sha, _, bounds) = archive(seed, prep.commands.len())?;
    let seed_raw = seed_raw.to_vec();
    if digest(&seed_raw) != sha {
        return Err(bad("subpart checkpoint changed"));
    }
    let scp: Value = serde_json::from_slice(&seed_raw).map_err(|_| bad("subpart archive"))?;
    let raw_parts = raw_archives(&scp)?;
    let expected_ids = ids
        .iter()
        .map(|id| format!("replace-{id}"))
        .collect::<BTreeSet<_>>();
    if raw_parts.keys().cloned().collect::<BTreeSet<_>>() != expected_ids
        || bounds.keys().cloned().collect::<BTreeSet<_>>() != expected_ids
    {
        return Err(bad("native replacement identity inventory differs"));
    }
    let mut replacements = Vec::new();
    let mut new_rows = Vec::new();
    let mut observed = Vec::<([f64; 3], [f64; 3])>::new();
    for ((id, p), (a, b)) in ids.iter().zip(parts).zip(prep.absolute.iter().copied()) {
        let bid = format!("replace-{id}");
        let text = raw_parts
            .get(&bid)
            .ok_or_else(|| bad("native subpart archive missing"))?;
        let actual = if let Some(chart) = &prep.chart {
            let body: Value =
                serde_json::from_str(text).map_err(|_| bad("native child chart archive"))?;
            if body["placement"] != chart.placement {
                return Err(bad("native child does not inherit source chart"));
            }
            let actual = local_box_bounds(&body)?;
            let ca = add(chart.local_origin_mm, p.origin_mm)?;
            let cb = add(ca, p.size_mm)?;
            if actual != (ca.map(|v| v as f64 / 1000.), cb.map(|v| v as f64 / 1000.)) {
                return Err(bad("native child local endpoints differ"));
            }
            // Exact containment follows from same source placement plus
            // literal child-local endpoint ordering within the certified box.
            actual
        } else {
            let actual = *bounds
                .get(&bid)
                .ok_or_else(|| bad("native subpart missing"))?;
            if (0..3)
                .any(|k| actual.0[k] != a[k] as f64 / 1000. || actual.1[k] != b[k] as f64 / 1000.)
                || !contains_exact(&limits, actual)
            {
                return Err(bad("native subpart endpoint containment"));
            }
            actual
        };
        if observed
            .iter()
            .any(|x| (0..3).all(|k| actual.0[k].max(x.0[k]) < actual.1[k].min(x.1[k])))
        {
            return Err(bad("native subpart positive overlap"));
        }
        observed.push(actual);
        let entity = json!({"kind":"body","archive":text});
        replacements.push(json!({"new_object":id,"name":p.key,"replacement":entity}));
        let mut row = old.clone();
        row["id"] = json!(id);
        row["name"] = json!(p.key);
        row["geometry"]["entity"] = entity;
        new_rows.push(row);
    }
    let mut expected = g.clone();
    let os = expected["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("objects"))?;
    let i = os
        .iter()
        .position(|o| o["id"] == source)
        .ok_or_else(|| bad("source object"))?;
    os.splice(i..=i, new_rows);
    let d = expected["definitions"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|v| v["id"] == def))
        .ok_or_else(|| bad("source definition"))?;
    let members = d["members"]
        .as_array_mut()
        .ok_or_else(|| bad("definition members"))?;
    let i = members
        .iter()
        .position(|v| v == source)
        .ok_or_else(|| bad("source membership"))?;
    members.splice(i..=i, ids.iter().map(|id| json!(id)));
    for group in expected["groups"]
        .as_array_mut()
        .ok_or_else(|| bad("groups"))?
    {
        let m = group["members"]
            .as_array_mut()
            .ok_or_else(|| bad("group members"))?;
        if let Some(i) = m.iter().position(|v| v == source) {
            m.splice(i..=i, ids.iter().map(|id| json!(id)));
        }
    }
    let command = json!({"type":"document_edit","edit":{"kind":"block","edit":{"operation":"replace_definition_members","definition":def,"source_object":source,"expected_entity":body_id,"replacements":replacements}}});

    Ok((expected, command))
}
fn verify_split_history(
    h: &Head,
    prep: &PreparedSplit,
    after: &Value,
    expected: &Value,
) -> Result<()> {
    let old_allocated = rows(&h.cp["allocated_document"])?;
    let mut expected_history = h.cp.clone();
    let mut allocated = old_allocated
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("allocated identity"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if allocated.len() != old_allocated.len() {
        return Err(bad("allocated identity duplicate"));
    }
    allocated.extend(prep.ids.iter().cloned());
    expected_history["allocated_document"] = json!(allocated);
    super::component_refinement::verify_atomic_transition(&expected_history, after, expected)?;

    Ok(())
}
pub const MAX_COMPONENT_PREDECESSORS: usize = 64;
/// Verify a caller-chosen ordered chain of actual isolated successor packages.
/// No predecessor command is executed; every past graph and selected native
/// seed is checked against the already verified current head.
fn load_chain(draft: &Path, previous: &[PathBuf]) -> Result<Head> {
    if previous.len() > MAX_COMPONENT_PREDECESSORS {
        return Err(bad("split continuation depth exceeds 64"));
    }
    let mut h = load(draft, None)?;
    let mut seen = BTreeSet::new();
    for selected in previous {
        if !selected.is_absolute() {
            return Err(bad("absolute predecessor directory required"));
        }
        let selected = fs::canonicalize(selected).map_err(|_| bad("predecessor directory"))?;
        if !seen.insert(selected.clone()) {
            return Err(bad("duplicate predecessor directory"));
        }
        let raw = pin_read(
            &mut h.pins,
            selected.join("result.json"),
            4 * 1024 * 1024,
            None,
        )?;
        let prior: Value =
            serde_json::from_slice(&raw).map_err(|_| bad("prior split receipt JSON"))?;
        if prior["schema"] == "tomoai.grouped-member-revision-result/1" {
            h = grouped_revision::replay(h, &selected, &raw, &prior)?;
            continue;
        }
        if prior["schema"] == "tomoai.facade-pattern-result/1" {
            h = facade_pattern::replay(h, &selected, &raw, &prior)?;
            continue;
        }
        if prior["schema"] == "tomoai.component-resize-result/1"
            || prior["schema"] == "tomoai.component-resize-world-result/1"
        {
            resize::replay(&mut h, &selected, &raw, &prior)?;
            continue;
        }
        if prior["schema"] == "tomoai.component-material-result/1" {
            material::replay(&mut h, &selected, &raw, &prior)?;
            continue;
        }
        let rev = h.cp["revision"]
            .as_u64()
            .ok_or_else(|| bad("previous head revision"))?;
        let next_rev = rev
            .checked_add(1)
            .ok_or_else(|| bad("split revision overflow"))?;
        if prior["schema"] != "tomoai.component-split-result/1"
            || prior["state"] != "isolated_same_history_component_split_verified"
            || prior["source_checkpoint_sha256"] != h.cp_sha
            || prior["source_receipt_sha256"] != h.receipt_sha
            || prior["source_revision"] != rev
            || prior["successor_revision"] != next_rev
            || prior["source_binding"] != h.binding
            || prior["new_full_document_generated"] != false
            || prior["project_write_authorized"] != false
            || prior["single_undo"] != true
            || prior["native_undo_steps"] != 1
            || prior["old_occurrences"] != h.placed
            || prior["protected_voids_preserved_by_subset"]
                != rows(&h.candidate["world_protected_voids"])?.len()
        {
            return Err(bad(
                "prior split receipt does not name current verified head",
            ));
        }
        let c = h
            .controls
            .iter()
            .find(|c| {
                c["object_id"] == prior["source_object"] && c["body_id"] == prior["source_body_id"]
            })
            .ok_or_else(|| bad("prior split target retired or unknown"))?
            .clone();
        let parts: Vec<Part> = serde_json::from_value(prior["new_parts"].clone())
            .map_err(|_| bad("prior typed parts"))?;
        let prep = prepare_split(&h, &c, &parts)?;
        if prior["new_objects"] != json!(prep.ids)
            || prior["world_occurrences_checked"] != prep.next_count
            || prior["affected_block_occurrences"] != prep.occurrence_count
            || prior["original_material_subset_verified"] != true
        {
            return Err(bad("prior split member lineage or count differs"));
        }
        let source = pin_read(
            &mut h.pins,
            selected.join("source.checkpoint.json"),
            MAX_CP,
            Some(&h.cp_sha),
        )?;
        if source != h.cp_raw {
            return Err(bad(
                "prior frozen source differs from verified current head",
            ));
        }
        let seed_path = selected.join("subparts.checkpoint.json");
        let seed = pin_read(&mut h.pins, seed_path.clone(), MAX_CP, None)?;
        let (expected, command) = prove_split(&h, &prep, &parts, &seed_path, &seed)?;
        let seed_batch = pin_read(
            &mut h.pins,
            selected.join("subparts.batch.json"),
            4 * 1024 * 1024,
            None,
        )?;
        let batch = pin_read(
            &mut h.pins,
            selected.join("split.batch.json"),
            16 * 1024 * 1024,
            None,
        )?;
        if serde_json::from_slice::<Value>(&seed_batch).map_err(|_| bad("prior seed batch"))?
            != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":prep.commands})
            || serde_json::from_slice::<Value>(&batch).map_err(|_| bad("prior split batch"))?
                != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":[command]})
        {
            return Err(bad(
                "prior native batches differ from reconstructed selected lineage",
            ));
        }
        let cp_sha = str_key(&prior, "successor_checkpoint_sha256")?.to_owned();
        let after_raw = pin_read(
            &mut h.pins,
            selected.join("successor.checkpoint.json"),
            MAX_CP,
            Some(&cp_sha),
        )?;
        let after: Value =
            serde_json::from_slice(&after_raw).map_err(|_| bad("prior successor JSON"))?;
        if after["revision"] != next_rev || graph(&after)? != &expected {
            return Err(bad("prior successor graph differs"));
        }
        verify_split_history(&h, &prep, &after, &expected)?;
        // Logical keys are derived from the previously current parent key, never
        // from source labels supplied by a model or a stale retired UUID.
        let parent = str_key(&c, "part")?;
        let world = mm(&c["first_world_origin_mm"])?;
        let stage = mm(&c["staged_origin_mm"])?;
        let index = h
            .controls
            .iter()
            .position(|v| v["object_id"] == c["object_id"])
            .ok_or_else(|| bad("prior current member absent"))?;
        let mut children = Vec::new();
        for (id, p) in prep.ids.iter().zip(&parts) {
            let mut v = c.clone();
            let child = format!("{parent}/{}", p.key);
            if h.controls
                .iter()
                .any(|o| o["prototype"] == c["prototype"] && o["part"] == child)
            {
                return Err(bad("logical child key collision"));
            }
            v["part"] = json!(child);
            v["body_id"] = json!(format!("replace-{id}"));
            v["object_id"] = json!(id);
            v["staged_origin_mm"] = json!(add(stage, p.origin_mm)?);
            v["first_world_origin_mm"] = json!(add(world, p.origin_mm)?);
            v["size_mm"] = json!(p.size_mm);
            children.push(v);
        }
        h.controls.splice(index..=index, children);
        h.placed = prep.next_count;
        h.previous_split_count += 1;
        h.cp = after;
        h.cp_raw = after_raw;
        h.cp_sha = cp_sha;
        h.receipt_sha = digest(&raw);
    }
    verify_all_pins(&h.pins)?;
    Ok(h)
}
pub fn inspect_nominal_taper_tiers(draft: &Path, previous: &[PathBuf]) -> Result<Value> {
    let h = load_chain(draft, previous)?;
    nominal_taper::inspect(&h)
}

pub fn inspect_taper_tiers(draft: &Path, previous: &[PathBuf]) -> Result<Value> {
    let h = load_chain(draft, previous)?;
    taper::inspect(&h)
}

pub fn inspect_chain(draft: &Path, previous: &[PathBuf]) -> Result<Value> {
    let h = load_chain(draft, previous)?;
    let grouped = grouped_revision::controls(&h)?;
    let mut report = material::inspect(h, previous.len())?;
    report["grouped_member_controls"] = json!(grouped);
    Ok(report)
}
pub fn run_local(
    raw: &[u8],
    draft: &Path,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    run_chain_local(raw, draft, &[], native, pin, out, allowed)
}
pub fn run_chain_local(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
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
        return Err(bad("explicit isolated split and pinned native required"));
    }
    let value = crate::request::strict_json_bounded(raw, 32768)
        .map_err(|_| bad("strict component edit request"))?;
    if value["schema"] == "tomoai.stair-family-revision/1" {
        if !previous.is_empty() {
            return Err(bad("stair revision requires its current bound recipe"));
        }
        let req = serde_json::from_value(value).map_err(|_| bad("bound stair request shape"))?;
        return stair_family_revision::run(&req, draft, native, pin, out);
    }
    if value["schema"] == "tomoai.grouped-member-revision/1" {
        return grouped_revision::run(raw, draft, previous, native, pin, out);
    }
    if value["schema"] == "tomoai.component-facade-pattern/1" {
        return facade_pattern::run_bound(value, draft, previous, native, pin, out, allowed);
    }
    if value["schema"] == "tomoai.component-resize/1"
        || value["schema"] == "tomoai.component-resize-world/1"
    {
        return resize::run(value, draft, previous, native, pin, out);
    }
    if value["schema"] == "tomoai.component-tier-world-profile/1" {
        return nominal_taper::run_profile(value, draft, previous, native, pin, out);
    }
    if value["schema"] == "tomoai.component-tier-nominal-reconstruct/1" {
        return nominal_taper::run(value, draft, previous, native, pin, out);
    }
    if value["schema"] == "tomoai.component-tier-taper/1" {
        return taper::run(value, draft, previous, native, pin, out);
    }
    if value["schema"] == "tomoai.component-material/1" {
        return material::run(value, draft, previous, native, pin, out);
    }
    let r: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768).map_err(|_| bad("strict split request"))?,
    )
    .map_err(|_| bad("split request"))?;
    if r.schema != "tomoai.component-split/1" {
        return Err(bad("split schema"));
    }
    let h = load_chain(draft, previous)?;
    if h.receipt_sha != r.receipt_sha256 || h.cp_sha != r.checkpoint_sha256 {
        return Err(bad("split current chain pin mismatch"));
    }
    if h.cp["revision"] != r.revision {
        return Err(bad("split source revision changed"));
    }
    let c = h
        .controls
        .iter()
        .find(|c| c["prototype"] == r.prototype && c["part"] == r.part)
        .ok_or_else(|| bad("selected single member absent"))?;

    let prep = prepare_split(&h, c, &r.parts)?;
    let ids = &prep.ids;
    let commands = &prep.commands;
    let source = &prep.source;
    let body_id = &prep.body_id;
    let placed = h.placed;
    let next_count = prep.next_count;
    let occurrence_count = prep.occurrence_count;
    verify_all_pins(&h.pins)?;
    fs::create_dir(out).map_err(|_| bad("new isolated split directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("split output directory"))?;
    // Freeze the exact admitted local decision before any native seed attempt.
    write_new(&dir.join("request.json"), raw)?;
    let seed_batch = dir.join("subparts.batch.json");
    json_new(
        &seed_batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}),
    )?;
    let seed = dir.join("subparts.checkpoint.json");
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed before seeds"));
    }
    let result = execute_stage(native, &dir, &seed_batch, None, &seed, 0)?;
    if result["ok"] != true || result["revision"] != prep.commands.len() {
        return Err(bad("native subpart generation failed"));
    }

    let seed_raw = read_bounded(&seed, MAX_CP)?;
    let (expected, command) = prove_split(&h, &prep, &r.parts, &seed, &seed_raw)?;
    verify_all_pins(&h.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed"));
    }
    let frozen = dir.join("source.checkpoint.json");
    write_new(&frozen, &h.cp_raw)?;
    let batch = dir.join("split.batch.json");
    json_new(
        &batch,
        &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]}),
    )?;
    let successor = dir.join("successor.checkpoint.json");
    let report = execute_stage(native, &dir, &batch, Some(&frozen), &successor, 1)?;
    let after_raw = read_bounded(&successor, MAX_CP)?;
    let after: Value = serde_json::from_slice(&after_raw).map_err(|_| bad("successor archive"))?;
    let rev = r
        .revision
        .checked_add(1)
        .ok_or_else(|| bad("revision overflow"))?;
    if report["ok"] != true
        || report["base_revision"] != r.revision
        || report["revision"] != rev
        || report["command_count"] != 1
        || after["revision"] != rev
        || graph(&after)? != &expected
    {
        return Err(bad("native split graph differs"));
    }

    verify_split_history(&h, &prep, &after, &expected)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed after split"));
    }
    verify_all_pins(&h.pins)?;
    let mut result = json!({"schema":"tomoai.component-split-result/1","state":"isolated_same_history_component_split_verified","source_checkpoint_sha256":h.cp_sha,"source_receipt_sha256":h.receipt_sha,"source_revision":r.revision,"successor_revision":rev,"successor_checkpoint_sha256":digest(&after_raw),"source_object":source,"source_body_id":body_id,"new_objects":ids,"new_parts":r.parts,"old_occurrences":placed,"world_occurrences_checked":next_count,"world_count_basis":"exact_verified_flat_graph_and_subset_of_original_definition_bounds","flattened_world_occurrence_query_verified":false,"affected_block_occurrences":occurrence_count,"protected_voids_preserved_by_subset":rows(&h.candidate["world_protected_voids"])?.len(),"original_material_subset_verified":true,"new_full_document_generated":false,"native_undo_steps":1,"single_undo":true,"source_binding":h.binding,"project_write_authorized":false,"structural_verified":false,"source_fidelity_verified":false,"verified_previous_splits":h.previous_split_count,"verified_previous_edits":previous.len()});
    if prep.chart.is_some() {
        result["material_subset_coordinate_basis"] = json!("exact_inherited_source_local_chart");
        result["seed_command_count"] = json!(prep.commands.len());
    }
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_subparts_and_binary64_containment() {
        let p = |key: &str, o: Mm, s: Mm| Part {
            key: key.into(),
            origin_mm: o,
            size_mm: s,
        };
        let parts = vec![
            p("low", [0, 0, 0], [1000, 500, 250]),
            p("high", [0, 0, 750], [1000, 500, 250]),
        ];
        assert_eq!(boxes(&parts, [1000, 500, 1000]).unwrap().len(), 2);
        let overlap = vec![parts[0].clone(), p("bad", [0, 0, 100], [1000, 500, 250])];
        assert!(boxes(&overlap, [1000, 500, 1000]).is_err());
        let over = vec![parts[0].clone(), p("bad", [0, 0, 900], [1000, 500, 250])];
        assert!(boxes(&over, [1000, 500, 1000]).is_err());
        let old = ([(0., 0.); 3], [sum_pair(0.2, 3.), (1., 0.), (1., 0.)]);
        let f = old.1[0];
        assert!(
            !contains_exact(&old, ([0.; 3], [f.0, 1., 1.])),
            "rounded upward max may not grow original solid"
        );
    }
    #[test]
    #[ignore = "requires pinned actual native carrier and fresh isolated output; no provider"]
    fn actual_split_inherits_nonflattenable_source_chart() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_SPLIT_CHART_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let p = |key: &str, o: Mm, s: Mm| {
            json!({"key":key,"role":"wall","rect":{"origin_mm":o,"size_mm":s},
            "repeats":[],"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"Generic conceptual rectangle; not measured."})
        };
        let input = json!({"schema":"tomoai.component-layout/1","units":"mm","destination":"new_isolated_checkpoint",
            "building_key":"chart-example","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,170,160]}],
            "prototypes":[{"key":"module","extent_mm":[3200,1000,1000],"parts":[
                p("beam",[200,0,0],[3000,1000,1000]),p("base",[0,0,0],[200,1000,1000])],
                "protected_voids":[]}],
            "instances":[{"key":"module-a","prototype":"module","group":"level-a","origin_mm":[0,0,0]}]});
        let args = encode(&input).unwrap();
        let candidate = crate::component_layout::prepare_component_layout(&args).unwrap();
        let binding = json!({"tool":"component_layout","receipt_id":1,"arguments_sha256":digest(&args),
            "plan_sha256":digest(&encode(&candidate).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        super::super::run_agent_draft(&candidate, &binding, &native, &pin, &draft).unwrap();
        let h = load_chain(&draft, &[]).unwrap();
        let c = h.controls.iter().find(|c| c["part"] == "beam").unwrap();
        let parts = vec![
            Part {
                key: "left".into(),
                origin_mm: [0, 0, 0],
                size_mm: [1000, 1000, 1000],
            },
            Part {
                key: "right".into(),
                origin_mm: [2000, 0, 0],
                size_mm: [1000, 1000, 1000],
            },
        ];
        let prep = prepare_split(&h, c, &parts).unwrap();
        assert!(
            prep.chart.is_some(),
            "source factor regression must actually exercise chart"
        );
        assert_eq!(prep.commands.len(), 4);
        let raw = encode(
            &json!({"schema":"tomoai.component-split/1","receipt_sha256":h.receipt_sha,
            "checkpoint_sha256":h.cp_sha,"revision":h.cp["revision"],"prototype":c["prototype"],
            "part":c["part"],"parts":parts}),
        )
        .unwrap();
        let out = root.join("edited");
        let result = run_chain_local(&raw, &draft, &[], &native, &pin, &out, true).unwrap();
        assert_eq!(
            result["material_subset_coordinate_basis"],
            "exact_inherited_source_local_chart"
        );
        assert_eq!(result["native_undo_steps"], 1);
        assert_eq!(result["world_occurrences_checked"], 3);
        assert_eq!(fs::read(out.join("request.json")).unwrap(), raw);
        let cp = read_bounded(&out.join("successor.checkpoint.json"), MAX_CP).unwrap();
        let successor = load_chain(&draft, &[out]).unwrap();
        assert_eq!(successor.cp_raw, cp);
        assert_eq!(
            read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP).unwrap(),
            h.cp_raw
        );
    }

    #[test]
    fn tier_decision_binds_only_offered_current_instance_and_host_pins() {
        let mut controls = json!({"receipt_sha256":"host-receipt","checkpoint_sha256":"host-checkpoint","revision":15,
            "controls":[],"palette_public":[],
            "tier_taper_controls":[{"prototype":"module","instance":"left","source_extent_mm":[4000,4000,3000],
                "world_bounds_mm":{"min_mm":[0,0,0],"max_mm":[4000,4000,3000]},
                "member_count":6,"owned_void_count":1}]});
        let mut decision = json!({"type":"taper_tier","prototype":"module","instance":"left",
            "bottom_offset_mm":[0,0],"bottom_size_mm":[4000,4000],
            "top_offset_mm":[1000,1000],"top_size_mm":[2000,2000],"deform_owned_voids":true});
        let bound: Value = serde_json::from_slice(
            &bind(&encode(&decision).unwrap(), &controls)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bound["schema"], "tomoai.component-tier-taper/1");
        assert_eq!(bound["source_extent_mm"], json!([4000, 4000, 3000]));
        assert_eq!(bound["receipt_sha256"], "host-receipt");
        assert_eq!(bound["checkpoint_sha256"], "host-checkpoint");
        assert_eq!(bound["revision"], 15);
        decision["instance"] = json!("not-offered");
        assert!(bind(&encode(&decision).unwrap(), &controls).is_err());
        decision["instance"] = json!("left");
        decision["deform_owned_voids"] = json!(false);
        assert!(bind(&encode(&decision).unwrap(), &controls).is_err());
        decision["deform_owned_voids"] = json!(true);
        controls
            .as_object_mut()
            .unwrap()
            .remove("tier_taper_controls");
        assert!(bind(&encode(&decision).unwrap(), &controls).is_err());
        let public: Value =
            serde_json::from_slice(&frame("Taper the tier", &controls).unwrap()).unwrap();
        assert!(public["current_tier_controls"].is_null());
        assert!(!public["offers"]
            .as_array()
            .unwrap()
            .contains(&json!("taper_tier")));
    }
    #[test]
    #[ignore = "requires actual previously generated public flat draft; read-only"]
    fn actual_legacy_draft_controls_and_model_projection() {
        let path = PathBuf::from(std::env::var_os("TOMOAI_SPLIT_DRAFT").unwrap());
        let v = inspect_current(&path).unwrap();
        assert!(rows(&v["controls"]).unwrap().len() > 1);
        let f = frame(
            "Refine one existing rectangular screen into open parts.",
            &v,
        )
        .unwrap();
        let packet = String::from_utf8(f).unwrap();
        for key in [
            "checkpoint_sha256",
            "receipt_sha256",
            "object_id",
            "definition_id",
            "staged_origin_mm",
        ] {
            assert!(!packet.contains(key));
        }
        let c = rows(&v["controls"])
            .unwrap()
            .iter()
            .find(|c| mm(&c["size_mm"]).unwrap().iter().all(|n| *n >= 4))
            .unwrap();
        let size = mm(&c["size_mm"]).unwrap();
        let half = size[0] / 4;
        let selected = json!({"type":"split_rect_member","prototype":c["prototype"],"part":c["part"],"parts":[{"key":"left-piece","origin_mm":[0,0,0],"size_mm":[half,size[1],size[2]]},{"key":"right-piece","origin_mm":[size[0]-half,0,0],"size_mm":[half,size[1],size[2]]}]});
        assert!(bind(&encode(&selected).unwrap(), &v).unwrap().is_some());
    }
    #[test]
    #[ignore = "requires actual public original draft and one native successor; read-only"]
    fn actual_prior_split_retired_parent_and_current_children() {
        let original = PathBuf::from(std::env::var_os("TOMOAI_SPLIT_DRAFT").unwrap());
        let previous = PathBuf::from(std::env::var_os("TOMOAI_SPLIT_PREVIOUS").unwrap());
        let initial = inspect_current(&original).unwrap();
        let next = inspect_chain(&original, &[previous.clone()]).unwrap();
        let prior: Value =
            serde_json::from_slice(&fs::read(previous.join("result.json")).unwrap()).unwrap();
        let old = rows(&initial["controls"])
            .unwrap()
            .iter()
            .find(|v| v["object_id"] == prior["source_object"])
            .unwrap();
        assert!(!rows(&next["controls"])
            .unwrap()
            .iter()
            .any(|v| v["object_id"] == old["object_id"]));
        for (id, part) in rows(&prior["new_objects"])
            .unwrap()
            .iter()
            .zip(rows(&prior["new_parts"]).unwrap())
        {
            let child = rows(&next["controls"])
                .unwrap()
                .iter()
                .find(|v| v["object_id"] == *id)
                .unwrap();
            assert_eq!(
                child["part"],
                format!(
                    "{}/{}",
                    old["part"].as_str().unwrap(),
                    part["key"].as_str().unwrap()
                )
            );
            assert_eq!(child["size_mm"], part["size_mm"]);
        }
        assert_eq!(
            next["checkpoint_sha256"],
            prior["successor_checkpoint_sha256"]
        );
        assert_eq!(next["revision"], prior["successor_revision"]);
        assert!(inspect_chain(&original, &[previous.clone(), previous]).is_err());
    }
}

/// Local-only recovery of exact retained scratch seeds; no model or seed replay.
pub fn recover_grouped_from_retained_seeds(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    native: &Path,
    pin: &str,
    attempt: &Path,
    out: &Path,
) -> Result<Value> {
    grouped_revision::recover(raw, draft, previous, native, pin, attempt, out)
}
