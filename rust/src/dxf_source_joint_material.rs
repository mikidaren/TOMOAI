//! Local source-bound joint ownership between exact horizontal plate material
//! and gross rectangular beams. Cells are only analytic intersection witnesses;
//! the plate remains its original one-body exact native profile with holes.
use crate::{
    dxf_component_draft::{box_overlap, box_volume, joint_plate_cells, JointPlateCells},
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::{digest_file, MAX_NATIVE_CHECKPOINT_BYTES},
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, sha: &str) -> Result<Value> {
    if !p.is_absolute() || digest_file(p, u64::MAX)? != sha {
        return Err(bad("joint source artifact pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("joint source artifact read"))?)
        .map_err(|_| bad("joint source artifact JSON"))
}
fn path(v: &Value) -> Result<PathBuf> {
    v.as_str()
        .map(PathBuf::from)
        .ok_or_else(|| bad("joint source path"))
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("joint source pin"))
}
fn in_scope(label: &Value, scope: &Value) -> bool {
    let p = label["native_row"]["nominal_world_anchor_metres"].as_array();
    let b = scope["grid_bounds_xy_m"].as_array();
    let (Some(p), Some(b)) = (p, b) else {
        return false;
    };
    let Some(x) = p.first().and_then(Value::as_f64) else {
        return false;
    };
    let Some(y) = p.get(1).and_then(Value::as_f64) else {
        return false;
    };
    b.len() == 4
        && b[0].as_f64().is_some_and(|v| x >= v)
        && b[1].as_f64().is_some_and(|v| y >= v)
        && b[2].as_f64().is_some_and(|v| x <= v)
        && b[3].as_f64().is_some_and(|v| y <= v)
}
fn registered_scopes<'a>(inv: &'a Value, reg: &Value) -> Vec<&'a Value> {
    inv["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| {
            reg["source_sheet_comparisons"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| {
                    r["source_id"] == inv["source_id"]
                        && r["source_sha256"] == inv["source_sha256"]
                        && r["sheet_grid_candidate_id"] == s["sheet_grid_candidate_id"]
                        && r["comparison"]["nominal_mapping"].is_object()
                })
        })
        .collect()
}
fn continuous_joint_notes(inv: &Value, reg: &Value) -> Vec<Value> {
    let scopes = registered_scopes(inv, reg);
    let note=regex::Regex::new(r"(?i)(?:\u{677f}.*\u{6881}\u{9876}.*(?:\u{8fde}\u{7eed}|\u{901a}\u{957f})|slab.*continuous.*beam top|slab.*beam top.*continuous)").unwrap();
    inv["native_label_evidence"]["labels"].as_array().into_iter().flatten().filter_map(|l|{
        let t=l["native_row"]["display_text"].as_str()?;
        if !note.is_match(t)||t.contains("\u{4e0d}\u{8fde}\u{7eed}")||t.contains("\u{65ad}\u{5f00}")||t.to_ascii_lowercase().contains("not continuous"){return None;}
        let scoped=scopes.iter().filter(|s|in_scope(l,s)).collect::<Vec<_>>();
        let [s]=scoped.as_slice()else{return None;};
        // Bind to actual registered structural/column/slab plan, not source
        // text in an arbitrary detached region or model-provided instruction.
        let role=s["title_candidates"].as_array().into_iter().flatten().any(|v|{
            let raw=v["raw_text"].as_str().unwrap_or("");let low=raw.to_ascii_lowercase();
            (raw.contains("\u{7ed3}\u{6784}")||raw.contains("\u{67f1}")||low.contains("structur")||low.contains("column"))&&(raw.contains("\u{5e73}\u{9762}")||low.contains("plan"))&&!raw.contains("\u{539f}\u{70b9}")&&!low.contains("origin")
        });
        role.then(||json!({"actual_source_label":l,"actual_registered_joint_note_scope_id":s["sheet_grid_candidate_id"],"actual_scope_title_candidates":s["title_candidates"]}))
    }).collect()
}
fn local_same_top_notes(inv: &Value, scope: &Value, table: &Value, top: i64) -> Vec<Value> {
    let units = table["actual_tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["table_role"] == "structural_elevation")
        .filter_map(|r| r["source_unit_to_metres"].as_f64().map(f64::to_bits))
        .collect::<std::collections::BTreeSet<_>>();
    let unit = (units.len() == 1).then(|| f64::from_bits(*units.iter().next().unwrap()));
    let note=regex::Regex::new(r"(?i)(?:\u{677f}\u{9762}.*\u{6881}\u{9876}|\u{6881}\u{9876}.*\u{677f}\u{9762}|slab (?:face|top).*beam top|beam top.*slab (?:face|top)).*?\bH\s*=\s*([+-]?\d+(?:\.\d+)?)(?:\s*(mm|m)\b)?").unwrap();
    let actual=inv["native_label_evidence"]["labels"].as_array().into_iter().flatten().filter_map(|l|{
        if !in_scope(l,scope){return None;}
        let t=l["native_row"]["display_text"].as_str()?;let c=note.captures(t)?;
        let z=c[1].parse::<f64>().ok()?*c.get(2).map(|v|if v.as_str().eq_ignore_ascii_case("mm"){0.001}else{1.}).or(unit)?*1000.;
        Some(json!({"actual_source_label":l,"actual_declared_common_top_mm":z,"measurement_verified":false}))
    }).collect::<Vec<_>>();
    if actual.iter().all(|v| {
        v["actual_declared_common_top_mm"]
            .as_f64()
            .is_some_and(|z| (z - top as f64).abs() <= 0.5)
    }) {
        actual
    } else {
        vec![]
    }
}

/// Only a true actual native plate receipt can supply material cells. This is
/// source-specific and must not be populated with arbitrary boxes from a model.
pub(crate) fn plate_ownership(
    plate_receipt: &Path,
    plate_pin: &str,
    registration: &Path,
    registration_sha: &str,
    level_table: &Path,
    level_sha: &str,
    inventories: &[InventoryPin],
    native: &Path,
    native_sha: &str,
) -> Result<Vec<JointPlateCells>> {
    let plate = read(plate_receipt, plate_pin)?;
    if plate["schema"] != "tomoai.dxf-component-draft/1"
        || plate["native_geometry_written"] != true
        || plate["joint_material_partition_verified"] != false
        || plate["append_eligible"] != false
        || plate["native_result"]["native_document"]["native_graph_verified"] != true
    {
        return Err(bad("actual isolated gross source plate required"));
    }
    let root = plate_receipt
        .parent()
        .ok_or_else(|| bad("plate receipt owner"))?;
    let cp = root.join("native/document/master.checkpoint.json");
    let cp_sha = text(&plate["native_checkpoint_sha256"])?;
    if digest_file(&cp, MAX_NATIVE_CHECKPOINT_BYTES as u64)? != cp_sha
        || plate["native_result"]["native_document"]["native_checkpoint_sha256"] != cp_sha
    {
        return Err(bad("actual plate checkpoint pin differs"));
    }
    let witness = read(
        &root.join(text(&plate["source_collection"])?),
        text(&plate["source_collection_sha256"])?,
    )?;
    if witness["schema"] != "tomoai.dxf-explicit-source-plate-witness/1"
        || witness["registration_sha256"] != registration_sha
        || witness["level_table_sha256"] != level_sha
    {
        return Err(bad("plate registration or level source differs"));
    }
    let ip: InventoryPin = serde_json::from_value(witness["source"].clone())
        .map_err(|_| bad("plate source inventory pin"))?;
    if !inventories.iter().any(|p| {
        p.source_id == ip.source_id
            && p.source_sha256 == ip.source_sha256
            && p.inventory_sha256 == ip.inventory_sha256
    }) {
        return Err(bad("joint plate same actual source required"));
    }
    let inv = load_inventory(&ip, native, native_sha)?;
    let reg = read(registration, registration_sha)?;
    let table = read(level_table, level_sha)?;
    let common = continuous_joint_notes(&inv, &reg);
    if common.is_empty() {
        return Ok(vec![]);
    }
    let scopes = registered_scopes(&inv, &reg);
    let actual = plate["native_result"]["analytic_occurrence_proof"]["actual_world_components"]
        .as_array()
        .ok_or_else(|| bad("actual plate analytic proof"))?;
    let mut result = Vec::new();
    for row in plate["accepted_component_candidates"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if row["class"] != "slab"
            || row["native_binding_verified"] != true
            || row["native_part_count"] != 1
            || row["source_id"] != ip.source_id
        {
            return Err(bad("joint requires one actual native plate material body"));
        }
        let scope_id = text(&row["source_scope_id"])?;
        let Some(scope) = scopes
            .iter()
            .find(|s| s["sheet_grid_candidate_id"] == scope_id)
        else {
            continue;
        };
        let body = actual
            .iter()
            .find(|r| r["instance"] == row["native_instance_key"])
            .ok_or_else(|| bad("actual plate occurrence proof missing"))?;
        let shape = &body["shape"];
        if shape["kind"] != "planar_plate_prism" {
            return Err(bad("actual plate profile carrier differs"));
        }
        let origin: [i64; 3] = serde_json::from_value(shape["origin_mm"].clone())
            .map_err(|_| bad("actual plate world origin"))?;
        let depth = shape["depth_mm"]
            .as_i64()
            .ok_or_else(|| bad("actual plate depth"))?;
        let top = origin[2]
            .checked_add(depth)
            .ok_or_else(|| bad("actual plate top"))?;
        let notes = local_same_top_notes(&inv, scope, &table, top);
        if notes.is_empty() {
            continue;
        }
        let lift = |v: &Value| -> Result<Vec<[i64; 2]>> {
            let ring: Vec<[i64; 2]> =
                serde_json::from_value(v.clone()).map_err(|_| bad("actual plate ring"))?;
            Ok(ring
                .into_iter()
                .map(|p| [p[0] + origin[0], p[1] + origin[1]])
                .collect())
        };
        let outer = lift(&shape["profile"]["outer_mm"])?;
        let holes = shape["profile"]["holes_mm"]
            .as_array()
            .ok_or_else(|| bad("actual plate holes"))?
            .iter()
            .map(lift)
            .collect::<Result<Vec<_>>>()?;
        let canonical = |r: &[[i64; 2]]| {
            let mut edges = r
                .iter()
                .copied()
                .zip(r.iter().copied().cycle().skip(1))
                .take(r.len())
                .map(|(a, b)| if a <= b { [a, b] } else { [b, a] })
                .collect::<Vec<_>>();
            edges.sort_unstable();
            edges
        };
        let declared = &row["nominal_source_plate_profile_mm"];
        let declared_outer: Vec<[i64; 2]> = serde_json::from_value(declared["outer"].clone())
            .map_err(|_| bad("source outer ring"))?;
        let declared_holes: Vec<Vec<[i64; 2]>> = serde_json::from_value(declared["holes"].clone())
            .map_err(|_| bad("source hole rings"))?;
        let mut a = holes.iter().map(|r| canonical(r)).collect::<Vec<_>>();
        let mut b = declared_holes
            .iter()
            .map(|r| canonical(r))
            .collect::<Vec<_>>();
        a.sort();
        b.sort();
        if canonical(&outer) != canonical(&declared_outer)
            || a != b
            || row["nominal_thickness_mm"] != depth
        {
            return Err(bad("actual native plate and source profile differ"));
        }
        let cells = joint_plate_cells(outer, holes, origin[2], top)
            .ok_or_else(|| bad("actual plate orthogonal material intersection witness"))?;
        let volume = cells.iter().copied().map(box_volume).sum::<i128>();
        let area2 = row["nominal_source_area_twice_mm2"]
            .as_str()
            .and_then(|v| v.parse::<i128>().ok())
            .ok_or_else(|| bad("actual plate nominal area"))?;
        if 2 * volume != area2 * i128::from(depth) {
            return Err(bad(
                "plate material witness volume differs from actual source profile",
            ));
        }
        result.push(JointPlateCells{scope_id:scope_id.to_owned(),top_mm:top,cells,evidence:json!({"actual_plate_receipt_sha256":plate_pin,"actual_plate_checkpoint_sha256":cp_sha,"actual_plate_component_id":row["component_id"],"source_id":ip.source_id,"source_sha256":ip.source_sha256,"actual_scope_id":scope_id,"actual_common_top_mm":top,"actual_plate_body_occurrence":row["native_occurrences"],"actual_continuous_plate_joint_notes":common,"actual_local_shared_top_notes":notes,"actual_plate_material_volume_mm3":volume.to_string(),"material_cells_are_intersection_witness_only":true,"structural_contact_verified":false})});
    }
    for (i, p) in result.iter().enumerate() {
        if result[..i].iter().any(|q| {
            p.cells
                .iter()
                .any(|a| q.cells.iter().any(|b| box_overlap(*a, *b)))
        }) {
            return Err(bad("joint plate material ownership overlaps"));
        }
    }
    Ok(result)
}
// The admitted plate remains one native body. Only its actual joint proof
// supplies cells for subsequent envelope material intersection.
pub(crate) fn envelope_plate_cells(
    supports: &[(PathBuf, String, Value)],
) -> Result<Vec<(crate::dxf_component_draft::SolidBox, Value)>> {
    let mut result = Vec::new();
    for (path, _, plate) in supports.iter().filter(|(_, _, d)| {
        d["joint_material_partition_verified"] == true
            && d["previous_gross_plate_receipt_sha256"].is_string()
    }) {
        let proof_path = path
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| bad("joint plate support owner"))?
            .join("joint-material-proof.json");
        let proof = read(&proof_path, text(&plate["joint_material_proof_sha256"])?)?;
        if proof["state"] != "actual_joint_material_partition_verified"
            || proof["actual_beam_plate_positive_overlap_count"] != 0
            || proof["gross_plate_receipt_sha256"] != plate["previous_gross_plate_receipt_sha256"]
            || proof["plate_checkpoint_sha256"] != plate["native_checkpoint_sha256"]
            || !supports.iter().any(|(_, sha, d)| {
                proof["beam_receipt_sha256"] == sha.as_str()
                    && proof["beam_checkpoint_sha256"] == d["native_checkpoint_sha256"]
                    && d["joint_material_partition_verified"] == true
            })
        {
            return Err(bad(
                "joint envelope plate support differs from actual material proof",
            ));
        }
        let owners = proof["actual_material_ownership"]
            .as_array()
            .ok_or_else(|| bad("joint envelope actual plate ownership"))?;
        for row in plate["accepted_component_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let owner = owners
                .iter()
                .find(|o| {
                    let v = &o["actual_source_owner"];
                    v["actual_plate_component_id"] == row["component_id"]
                        && v["actual_plate_checkpoint_sha256"] == plate["native_checkpoint_sha256"]
                        && v["actual_plate_receipt_sha256"]
                            == plate["previous_gross_plate_receipt_sha256"]
                        && v["actual_scope_id"] == row["source_scope_id"]
                })
                .ok_or_else(|| bad("joint envelope actual plate component missing"))?;
            let outer =
                serde_json::from_value(row["nominal_source_plate_profile_mm"]["outer"].clone())
                    .map_err(|_| bad("joint envelope actual plate outer"))?;
            let holes =
                serde_json::from_value(row["nominal_source_plate_profile_mm"]["holes"].clone())
                    .map_err(|_| bad("joint envelope actual plate holes"))?;
            let top = owner["actual_source_owner"]["actual_common_top_mm"]
                .as_i64()
                .ok_or_else(|| bad("joint envelope actual plate top"))?;
            let depth = row["nominal_thickness_mm"]
                .as_i64()
                .ok_or_else(|| bad("joint envelope actual plate thickness"))?;
            let mut cells = joint_plate_cells(outer, holes, top - depth, top)
                .ok_or_else(|| bad("joint envelope actual plate region"))?;
            let mut stored: Vec<crate::dxf_component_draft::SolidBox> =
                serde_json::from_value(owner["actual_material_intersection_cells_mm"].clone())
                    .map_err(|_| bad("joint envelope actual plate cells"))?;
            cells.sort_unstable();
            stored.sort_unstable();
            if cells != stored {
                return Err(bad(
                    "joint envelope material differs from verified source profile",
                ));
            }
            for cell in cells {
                result.push((
                    cell,
                    json!({"component_id":row["component_id"],"class":"slab",
                    "actual_material_box_mm":cell,"native_occurrences":row["native_occurrences"],
                    "actual_joint_plate_material_intersection_witness":true,
                    "joint_material_proof_sha256":plate["joint_material_proof_sha256"]}),
                ));
            }
        }
    }
    Ok(result)
}
/// Build the typed explicit plate request only from existing host horizontal
/// plan output; the model does not supply coordinates or source references.
fn plate_request(slab: &Value, out: &Path) -> Result<Value> {
    let s = &slab["scoped_registration"];
    let source = s["inventories"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["source_id"] == "structural")
        .ok_or_else(|| bad("joint structural source"))?;
    let selections=s["selections"].as_array().into_iter().flatten().filter(|r|r["allowed_classes"]==json!(["slab"])).map(|v|json!({"scope_id":v["sheet_grid_candidate_id"],"upper_level_key":v["vertical_level_binding"]["upper_level_key"],"owner_nominal_level_m":v["owner_nominal_level_m"]})).collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.dxf-explicit-source-plate-request/1","source":source,"registration":s["registration"],"registration_sha256":s["registration_sha256"],"level_table":s["level_table_receipt"]["path"],"level_table_sha256":s["level_table_receipt"]["sha256"],"native":slab["native"],"native_sha256":slab["native_sha256"],"out":out,"allow_isolated_draft":true,"selections":selections}),
    )
}
pub(crate) fn applicable(slab: &Value) -> Result<bool> {
    let s = &slab["scoped_registration"];
    let p = plate_request(slab, Path::new("."))?;
    let ip: InventoryPin = serde_json::from_value(p["source"].clone())
        .map_err(|_| bad("joint structural source pin"))?;
    let inv = load_inventory(&ip, &path(&slab["native"])?, text(&slab["native_sha256"])?)?;
    let reg = read(&path(&s["registration"])?, text(&s["registration_sha256"])?)?;
    Ok(!continuous_joint_notes(&inv, &reg).is_empty())
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("joint receipt encoding"))?,
    )
    .map_err(|_| bad("joint receipt write"))
}
/// One owned horizontal stage: exact plate first, beam material carved only in
/// true plate domain, then an existing progressive append of both pinned
/// original native CPs. Partial evidence never falls back to gross overlap.
pub(crate) fn run_joint(
    beam: &Value,
    slab: &Value,
    out: &Path,
    prior: Option<Value>,
) -> Result<Value> {
    if out.exists() {
        return Err(bad("fresh source joint stage output"));
    }
    if beam["native_sha256"] != slab["native_sha256"]
        || beam["scoped_registration"]["registration_sha256"]
            != slab["scoped_registration"]["registration_sha256"]
        || beam["scoped_registration"]["level_table_receipt"]
            != slab["scoped_registration"]["level_table_receipt"]
    {
        return Err(bad("same horizontal source joint requests required"));
    }
    fs::create_dir(out).map_err(|_| bad("joint source stage output directory"))?;
    let plate_out = out.join("plate");
    let plate = crate::dxf_source_explicit_plates::run_explicit_plate_request(
        &serde_json::to_vec(&plate_request(slab, &plate_out)?)
            .map_err(|_| bad("joint plate request encoding"))?,
    )?;
    let plate_path = plate_out.join("component-draft.json");
    let plate_sha = digest_file(&plate_path, u64::MAX)?;
    let beam_out = out.join("beam");
    let mut beam_req = beam.clone();
    beam_req["out"] = json!(beam_out);
    beam_req["native_append_stage"] = json!(true);
    beam_req["scoped_registration"]["source_plate_material_ownership"] =
        json!({"path":plate_path,"sha256":plate_sha});
    let beam_receipt = crate::dxf_component_draft::run_draft_request(
        &serde_json::to_vec(&beam_req).map_err(|_| bad("joint beam request encoding"))?,
    )?;
    if beam_receipt["native_geometry_written"] != true
        || beam_receipt["joint_material_partition_verified"] != true
    {
        return Err(bad(
            "joint beam actual native material unresolved; plate remains isolated",
        ));
    }
    if beam_receipt["source_plate_joint_material_ownership"]
        .as_array()
        .map(Vec::len)
        != plate["accepted_component_candidates"]
            .as_array()
            .map(Vec::len)
    {
        return Err(bad(
            "joint ownership incomplete; unverified plates remain isolated",
        ));
    }
    let beam_path = beam_out.join("component-draft.json");
    let beam_sha = digest_file(&beam_path, u64::MAX)?;
    let proof = json!({"schema":"tomoai.dxf-source-beam-plate-joint/1","state":"actual_joint_material_partition_verified","gross_plate_receipt_sha256":plate_sha,"plate_checkpoint_sha256":plate["native_checkpoint_sha256"],"beam_receipt_sha256":beam_sha,"beam_checkpoint_sha256":beam_receipt["native_checkpoint_sha256"],"actual_beam_plate_positive_overlap_count":0,"actual_material_ownership":beam_receipt["source_plate_joint_material_ownership"],"plate_remains_single_exact_native_brep":true,"gross_beam_nominal_parameters_preserved":true,"measurement_verified":false,"structural_contact_verified":false});
    let proof_path = out.join("joint-material-proof.json");
    save(&proof_path, &proof)?;
    let proof_sha = digest_file(&proof_path, u64::MAX)?;
    // Original isolated gross receipt stays immutable. This actual verified
    // joint successor authorizes use of precisely its original native CP.
    let mut admitted = plate.clone();
    admitted["append_eligible"] = json!(true);
    admitted["joint_material_partition_verified"] = json!(true);
    admitted["joint_material_proof_sha256"] = json!(proof_sha);
    admitted["previous_gross_plate_receipt_sha256"] = json!(plate_sha);
    let admitted_path = plate_out.join("joint-admitted-component-draft.json");
    save(&admitted_path, &admitted)?;
    let admitted_sha = digest_file(&admitted_path, u64::MAX)?;
    let mut append = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":beam["native"],"native_sha256":beam["native_sha256"],"out":out.join("append"),"stages":[
        {"component_draft_path":admitted_path,"component_draft_sha256":admitted_sha,"checkpoint_path":plate_out.join("native/document/master.checkpoint.json"),"checkpoint_sha256":plate["native_checkpoint_sha256"]},
        {"component_draft_path":beam_path,"component_draft_sha256":beam_sha,"checkpoint_path":beam_out.join("native/document/master.checkpoint.json"),"checkpoint_sha256":beam_receipt["native_checkpoint_sha256"]}]});
    if let Some(prior) = prior {
        append["prior"] = prior;
    }
    let result = crate::dxf_progressive_append::run_append_request(
        &serde_json::to_vec(&append).map_err(|_| bad("joint append request encoding"))?,
    )?;
    let mut result = result;
    result["joint_material_proof_sha256"] = json!(proof_sha);
    result["joint_material_proof_leaf"] = json!("joint-material-proof.json");
    result["actual_joint_beam_plate_verified"] = json!(true);
    result["original_progressive_append_sha256"] = json!(digest_file(
        &out.join("append/progressive-component-draft.json"),
        u64::MAX
    )?);
    save(&out.join("progressive-component-draft.json"), &result)?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual retained local source beam/slab plans and optional prior native progressive receipt"]
    fn actual_retained_source_beam_plate_joint_append() {
        let beam = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_BEAM_REQUEST").unwrap());
        let slab = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_SLAB_REQUEST").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_JOINT_OUT").unwrap());
        let bp = digest_file(&beam, u64::MAX).unwrap();
        let sp = digest_file(&slab, u64::MAX).unwrap();
        let br = read(&beam, &bp).unwrap();
        let sr = read(&slab, &sp).unwrap();
        assert!(applicable(&sr).unwrap());
        let prior = std::env::var_os("TOMOAI_ACTUAL_JOINT_PRIOR").map(|p| {
            let p = PathBuf::from(p);
            json!({"receipt_path":p,"receipt_sha256":digest_file(&p,u64::MAX).unwrap()})
        });
        let result = run_joint(&br, &sr, &out, prior).unwrap();
        assert_eq!(result["actual_joint_beam_plate_verified"], true);
        assert_eq!(result["native_graph_verified"], true);
        assert_eq!(result["source_stages_unchanged"], true);
        let proof = read(
            &out.join("joint-material-proof.json"),
            text(&result["joint_material_proof_sha256"]).unwrap(),
        )
        .unwrap();
        assert_eq!(proof["actual_beam_plate_positive_overlap_count"], 0);
        assert_eq!(proof["plate_remains_single_exact_native_brep"], true);
        let plate_path = out.join("plate/joint-admitted-component-draft.json");
        let plate = read(&plate_path, &digest_file(&plate_path, u64::MAX).unwrap()).unwrap();
        assert_eq!(plate["joint_material_partition_verified"], true);
        assert!(plate["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["native_part_count"] == 1));
        let beam_path = out.join("beam/component-draft.json");
        let beam_receipt = read(&beam_path, &digest_file(&beam_path, u64::MAX).unwrap()).unwrap();
        assert!(beam_receipt["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["source_plate_joint_material_trim_volume_mm3"]
                .as_str()
                .and_then(|v| v.parse::<i128>().ok())
                .is_some_and(|v| v > 0)));
        assert_eq!(digest_file(&beam, u64::MAX).unwrap(), bp);
        assert_eq!(digest_file(&slab, u64::MAX).unwrap(), sp);
    }
    #[test]
    #[ignore = "actual retained source envelope after native beam-plate material append"]
    fn actual_retained_source_envelope_after_joint_append() {
        let joint = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_ENVELOPE_JOINT").unwrap());
        let source = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_ENVELOPE_PLAN").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_ENVELOPE_OUT").unwrap());
        fs::create_dir(&out).unwrap();
        let prior_path = joint.join("progressive-component-draft.json");
        let mut prior_sha = digest_file(&prior_path, u64::MAX).unwrap();
        let prior_initial = prior_sha.clone();
        let mut prior = prior_path;
        let plate_path = joint.join("plate/joint-admitted-component-draft.json");
        let beam_path = joint.join("beam/component-draft.json");
        let joint_supports = [plate_path, beam_path].map(|p| {
            let sha = digest_file(&p, u64::MAX).unwrap();
            let d = read(&p, &sha).unwrap();
            (p, sha, d)
        });
        let cells = envelope_plate_cells(&joint_supports).unwrap();
        assert!(!cells.is_empty());
        let mut total_count = 0usize;
        let mut trimmed = 0usize;
        let p = source.join("envelope-plan.json");
        let plan = read(&p, &digest_file(&p, u64::MAX).unwrap()).unwrap();
        for (index, row) in plan["actual_source_level_selections"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let Some(leaf) = row["request_leaf"].as_str() else {
                continue;
            };
            let p = source.join(leaf);
            let pin = digest_file(&p, u64::MAX).unwrap();
            let mut req = read(&p, &pin).unwrap();
            let stage = out.join(format!("envelope-{index}"));
            req["out"] = json!(stage);
            req["native_append_stage"] = json!(true);
            let supports = req["scoped_registration"]["support_component_receipts"]
                .as_array_mut()
                .unwrap();
            for (p, sha, _) in &joint_supports {
                supports.push(json!({"path":p,"sha256":sha}));
            }
            let d =
                crate::dxf_component_draft::run_draft_request(&serde_json::to_vec(&req).unwrap())
                    .unwrap();
            assert_eq!(digest_file(&p, u64::MAX).unwrap(), pin);
            assert_eq!(d["native_geometry_written"], true);
            for row in d["accepted_component_candidates"].as_array().unwrap() {
                total_count += 1;
                let boxes: Vec<crate::dxf_component_draft::SolidBox> =
                    serde_json::from_value(row["actual_material_boxes_mm"].clone()).unwrap();
                assert!(boxes
                    .iter()
                    .all(|b| cells.iter().all(|(c, _)| !box_overlap(*b, *c))));
                if row["prior_verified_rectangular_material_trim_evidence"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|e| {
                        e["verified_prior_material"]
                            ["actual_joint_plate_material_intersection_witness"]
                            == true
                    })
                {
                    trimmed += 1;
                }
            }
            let draft_path = stage.join("component-draft.json");
            let append_dir = out.join(format!("append-{index}"));
            let append = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":req["native"],"native_sha256":req["native_sha256"],"out":append_dir,
                "prior":{"receipt_path":prior,"receipt_sha256":prior_sha},"stages":[{"component_draft_path":draft_path,"component_draft_sha256":digest_file(&draft_path,u64::MAX).unwrap(),
                    "checkpoint_path":stage.join("native/document/master.checkpoint.json"),"checkpoint_sha256":d["native_checkpoint_sha256"]}]});
            let a = crate::dxf_progressive_append::run_append_request(
                &serde_json::to_vec(&append).unwrap(),
            )
            .unwrap();
            assert_eq!(a["native_graph_verified"], true);
            assert_eq!(a["source_stages_unchanged"], true);
            prior = append_dir.join("progressive-component-draft.json");
            prior_sha = digest_file(&prior, u64::MAX).unwrap();
        }
        assert!(total_count > 0);
        assert!(trimmed > 0);
        assert_eq!(
            digest_file(&joint.join("progressive-component-draft.json"), u64::MAX).unwrap(),
            prior_initial
        );
        save(&out.join("envelope-joint-proof.json"),&json!({"prior_joint_receipt_sha256":prior_initial,"final_receipt_path":prior,"final_receipt_sha256":prior_sha,"actual_envelope_component_count":total_count,"wall_components_trimmed_against_actual_plate":trimmed,"actual_envelope_plate_material_positive_overlap_count":0,"source_stages_unchanged":true})).unwrap();
    }
}
