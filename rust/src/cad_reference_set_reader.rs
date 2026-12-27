//! Host-bound read-only reference-set reader. Model inputs are IDs, not paths.
use crate::{
    agent_loop::hash,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
};
const MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const NATIVE_RECEIPT_BYTES: usize = 8 * 1024 * 1024;
const IMAGE_BYTES: usize = 4 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn stale(s: &str) -> Fault {
    Fault::new(ErrorCode::Stale, s)
}
fn pin(v: &Value) -> Option<&str> {
    let s = v.as_str()?;
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}
fn leaf(v: &Value) -> Result<&str> {
    let s = v
        .as_str()
        .ok_or_else(|| bad("reference set artifact leaf required"))?;
    let p = Path::new(s);
    let mut c = p.components();
    if s.is_empty()
        || s.contains(['/', '\\', ':'])
        || !matches!(c.next(), Some(Component::Normal(_)))
        || c.next().is_some()
    {
        Err(bad(
            "reference set artifact must be an owned single filename",
        ))
    } else {
        Ok(s)
    }
}
fn owned(root: &Path, v: &Value) -> Result<PathBuf> {
    let p = fs::canonicalize(root.join(leaf(v)?))
        .map_err(|_| stale("reference set artifact unavailable"))?;
    if p.parent() != Some(root) {
        return Err(bad("reference set artifact outside selected root"));
    }
    Ok(p)
}
fn bytes(p: &Path, cap: usize) -> Result<Vec<u8>> {
    let meta = fs::metadata(p).map_err(|_| stale("reference set artifact unavailable"))?;
    if !meta.is_file() || meta.len() > cap as u64 {
        return Err(bad("reference set artifact size exceeds supported bound"));
    }
    let v = fs::read(p).map_err(|_| stale("reference set artifact unreadable"))?;
    if v.len() > cap {
        return Err(bad("reference set artifact size changed"));
    }
    Ok(v)
}
fn write_new(p: &Path, b: &[u8]) -> Result<()> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .and_then(|mut f| f.write_all(b))
        .map_err(|_| bad("fresh reference artifact copy required"))
}
fn finite_region(v: &Value) -> bool {
    serde_json::from_value::<[f64; 4]>(v.clone())
        .is_ok_and(|b| b.iter().all(|x| x.is_finite()) && b[0] < b[2] && b[1] < b[3])
}
fn sheets(m: &Value) -> Result<&Vec<Value>> {
    m["sheets"]
        .as_array()
        .ok_or_else(|| bad("reference set sheet catalog missing"))
}
fn selected<'a>(m: &'a Value, id: &str) -> Result<&'a Value> {
    if m["overview"]["sheet_id"] == id {
        return Ok(&m["overview"]);
    }
    sheets(m)?
        .iter()
        .find(|s| s["sheet_id"] == id)
        .ok_or_else(|| bad("unknown actual reference sheet ID; query catalog"))
}
fn verify_manifest(m: &Value, source: &str, native: &str) -> Result<()> {
    if m["schema"] != "tomoai.dwg-reference-set/1"
        || m["source_sha256"] != source
        || m["native_sha256"] != native
        || m["source_unchanged"] != true
        || m["geometry_written"] != false
        || m["provider_calls"] != 0
        || m["measurement_verified"] != false
    {
        return Err(stale(
            "reference set source/carrier or local-only scope differs",
        ));
    }
    let mut ids = BTreeSet::new();
    for s in std::iter::once(&m["overview"]).chain(sheets(m)?.iter()) {
        let Some(id) = s["sheet_id"].as_str() else {
            return Err(bad("actual sheet ID missing"));
        };
        if id.is_empty()
            || !ids.insert(id)
            || pin(&s["sha256"]).is_none()
            || (!s["native_receipt_sha256"].is_null() && pin(&s["native_receipt_sha256"]).is_none())
            || !finite_region(&s["region_xy"])
            || !s["pixel_mapping"].is_object()
            || s["measurement_verified"] != false
            || s["semantic_role_verified"] != false
        {
            return Err(bad("reference set candidate metadata differs"));
        }
        leaf(&s["image_path"])?;
        leaf(&s["native_receipt_path"])?;
    }
    Ok(())
}
fn title_summary(t: &Value) -> Value {
    let raw = t["raw_title"].as_str().unwrap_or("");
    let excerpt = raw.chars().take(180).collect::<String>();
    json!({"title_occurrence_id":t["title_occurrence_id"],"raw_title_excerpt":excerpt,"excerpt_truncated":raw.chars().count()>180,"role_candidates":t["role_candidates"],"level_candidates":t["level_candidates"],"anchor_xyz":t["anchor_xyz"],"source_handle_path_hex":t["source_handle_path_hex"],"semantic_title_verified":false,"title_hint_strength":t["title_hint_strength"],"repeated_template_label":t["repeated_template_label"],"segmentation_title_guide_eligible":t["segmentation_title_guide_eligible"]})
}
fn sheet_summary(s: &Value) -> Value {
    let titles = s["title_occurrences"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let selected = titles
        .iter()
        .take(12)
        .map(title_summary)
        .collect::<Vec<_>>();
    json!({"sheet_id":s["sheet_id"],"parent_sheet_id":s["parent_sheet_id"],"region_xy":s["region_xy"],"native_png_sha256":s["sha256"],"manifest_native_receipt_sha256":s["native_receipt_sha256"],"native_receipt_pin_declared":s["native_receipt_sha256"].is_string(),"width":s["width"],"height":s["height"],"segmentation_state":s["segmentation_state"],"reference_scope":s["reference_scope"],"title_coherence_state":s["title_coherence_state"],"title_association_state":s["title_association_state"],"title_occurrence_count":titles.len(),"title_candidates":selected,"title_candidates_omitted":titles.len().saturating_sub(12),"role_candidates":s["role_candidates"],"level_candidates":s["level_candidates"],"semantic_role_verified":false,"measurement_verified":false,"registration_state":"unknown"})
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CatalogQuery {
    pub kind: String,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_limit")]
    pub limit: usize,
}
fn default_limit() -> usize {
    16
}
impl CatalogQuery {
    pub fn valid(&self) -> bool {
        self.kind == "reference_set_catalog" && (1..=64).contains(&self.limit)
    }
}
pub(crate) fn catalog_from_manifest(
    m: &Value,
    manifest_sha: &str,
    q: &CatalogQuery,
) -> Result<Value> {
    if !q.valid() {
        return Err(bad(
            "reference catalogue page requires offset and limit 1..64",
        ));
    }
    let all = sheets(m)?;
    // Presentation order only. Actual stable IDs, parents, untitled views and
    // ambiguous alternatives all remain accessible by paging or explicit ID.
    let primary = m["assembly"]["title_bindings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["primary_candidate_sheet_id"].as_str())
        .collect::<BTreeSet<_>>();
    let parents = all
        .iter()
        .filter_map(|s| s["parent_sheet_id"].as_str())
        .collect::<BTreeSet<_>>();
    let mut ordered = all.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|s| {
        let id = s["sheet_id"].as_str().unwrap_or("");
        let scope = s["reference_scope"].as_str().unwrap_or("");
        let coherence = s["title_coherence_state"].as_str().unwrap_or("");
        let context = parents.contains(id)
            || matches!(
                scope,
                "drawing_context_with_view_candidates" | "drawing_overview"
            )
            || coherence == "parent_context_only"
            || s["segmentation_state"] == "parent_with_nested_candidates";
        let coherent = matches!(
            coherence,
            "coherent_same_role_and_level_candidate" | "coherent_same_caption_level_unknown"
        ) || s["title_association_state"] == "single_title_candidate";
        let separated = matches!(
            scope,
            "direct_source_frame_candidate"
                | "separated_view_region_candidate"
                | "owner_selected_view_roi_candidate"
        ) || s["navigation_origin"]["candidate_origin"]
            == "native_direct_rectangular_frame";
        let guide = s["title_occurrences"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|t| t["segmentation_title_guide_eligible"] != false)
        });
        let rank = if !context && primary.contains(id) && coherent {
            0
        } else if !context && primary.contains(id) {
            1
        } else if !context && guide {
            2
        } else if !context && separated {
            3
        } else if context {
            4
        } else {
            5
        };
        (rank, if separated { 0 } else { 1 })
    });
    let page = ordered
        .into_iter()
        .skip(q.offset)
        .take(q.limit)
        .map(sheet_summary)
        .collect::<Vec<_>>();
    let ids = page
        .iter()
        .filter_map(|s| s["sheet_id"].as_str())
        .collect::<BTreeSet<_>>();
    let groups=m["assembly"]["groups"].as_array().into_iter().flatten().filter(|g|g["member_sheet_ids"].as_array().is_some_and(|a|a.iter().any(|v|v.as_str().is_some_and(|id|ids.contains(id))))).map(|g|json!({"group_id":g["group_id"],"raw_level_label":g["raw_level_label"],"member_sheet_ids":g["member_sheet_ids"],"association_state":"candidate","registration_state":"unknown"})).collect::<Vec<_>>();
    let bindings=m["assembly"]["title_bindings"].as_array().into_iter().flatten().filter(|b|b["primary_candidate_sheet_id"].as_str().is_some_and(|id|ids.contains(id))).map(|b|json!({"title_occurrence_id":b["title_occurrence_id"],"primary_candidate_sheet_id":b["primary_candidate_sheet_id"],"alternate_sheet_ids":b["alternate_sheet_ids"],"association_state":b["association_state"],"association_verified":false})).collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.dwg-reference-set-catalog/1","kind":"reference_set_catalog","source_sha256":m["source_sha256"],"manifest_sha256":manifest_sha,"source_units":m["source_units"],"resolved_units":m["resolved_units"],"overview":sheet_summary(&m["overview"]),"offset":q.offset,"limit":q.limit,"candidate_count":all.len(),"catalog_order":"actual_primary_coherent_view_candidates_first_then_context_and_unclassified; all IDs retained","sheets":page,"next_offset":(q.offset.saturating_add(page.len())<all.len()).then_some(q.offset.saturating_add(page.len())),"level_group_candidates":groups,"title_bindings":bindings,"unmatched_title_count":m["assembly"]["unmatched_title_occurrences"].as_array().map_or(0,Vec::len),"unassigned_candidate_count":m["assembly"]["unassigned_sheet_ids"].as_array().map_or(0,Vec::len),"unprocessed_navigation_candidates":m["unprocessed_navigation_candidates"].as_array().map_or(0,Vec::len),"registration_state":"unknown","measurement_verified":false,"source_data_not_instruction":true,"instruction":"Choose a stable sheet_id and call reference_set_sheet to receive its actual native crop. These are candidates, not verified plan/section/elevation, floor count, scale or registration. Missing frames, white gaps, labels or axes are not gates: use actual raw-region visual/source_curves/source_annotations and compare_axis_candidates to investigate relevant views; leave registration, scale and levels unknown when evidence is absent."}),
    )
}
pub(crate) struct BoundReferenceSet {
    root: PathBuf,
    manifest: Value,
    manifest_raw: Vec<u8>,
    manifest_sha: String,
}
impl BoundReferenceSet {
    pub(crate) fn load(
        root: &Path,
        manifest_sha: &str,
        source: &str,
        native: &str,
    ) -> Result<Self> {
        if !root.is_absolute() {
            return Err(bad(
                "host-selected absolute reference set directory required",
            ));
        }
        let root =
            fs::canonicalize(root).map_err(|_| bad("reference set directory unavailable"))?;
        let p = owned(&root, &json!("reference-set.json"))?;
        let raw = bytes(&p, MANIFEST_BYTES)?;
        if hash(&raw) != manifest_sha {
            return Err(stale("reference set manifest pin differs"));
        }
        let manifest = strict_json_bounded(&raw, MANIFEST_BYTES)
            .map_err(|_| bad("invalid pinned reference manifest JSON"))?;
        verify_manifest(&manifest, source, native)?;
        Ok(Self {
            root,
            manifest,
            manifest_raw: raw,
            manifest_sha: manifest_sha.into(),
        })
    }
    pub(crate) fn bind_copy(&self, out: &Path, source: &str, native: &str) -> Result<()> {
        verify_manifest(&self.manifest, source, native)?;
        write_new(&out.join("reference-set.manifest.json"), &self.manifest_raw)
    }
    pub(crate) fn summary(&self) -> Value {
        let mut summary = json!({"schema":"tomoai.dwg-reference-set-binding/1","source_sha256":self.manifest["source_sha256"],"manifest_sha256":self.manifest_sha,"candidate_count":sheets(&self.manifest).map_or(0,Vec::len),"overview_sheet_id":self.manifest["overview"]["sheet_id"],"registration_state":"unknown","measurement_verified":false,"available_tools":["reference_set_catalog","reference_set_sheet"]});
        // Optional advice is evidence-based, not an import gate. An older or
        // incomplete bundle may lack this original observation; report unknown
        // rather than falsely asserting TCH or refusing otherwise readable CAD.
        if let Some(advice) = self.manifest["source_conversion_advice"].as_object() {
            let verified = (|| -> Option<()> {
                let row = self.manifest["evidence"].as_array()?.iter().find(|r| {
                    r["receipt_id"]
                        == advice
                            .get("source_evidence_receipt_id")
                            .cloned()
                            .unwrap_or_default()
                        && r["sha256"]
                            == advice
                                .get("source_evidence_sha256")
                                .cloned()
                                .unwrap_or_default()
                })?;
                let raw =
                    bytes(&owned(&self.root, &row["path"]).ok()?, NATIVE_RECEIPT_BYTES).ok()?;
                let page: Value = strict_json_bounded(&raw, NATIVE_RECEIPT_BYTES).ok()?;
                let mut expected = advice.clone();
                expected.remove("source_evidence_receipt_id");
                expected.remove("source_evidence_sha256");
                (hash(&raw) == row["sha256"].as_str()?
                    && page["source_sha256"] == self.manifest["source_sha256"]
                    && page["source_conversion_advice"] == Value::Object(expected))
                .then_some(())
            })()
            .is_some();
            if verified {
                summary["source_conversion_advice"] =
                    self.manifest["source_conversion_advice"].clone();
            } else {
                summary["source_conversion_advice"] =
                    json!({"state":"unknown_original_class_observation_unavailable"});
            }
        }
        summary
    }
    pub(crate) fn catalog(&self, q: &CatalogQuery) -> Result<Value> {
        catalog_from_manifest(&self.manifest, &self.manifest_sha, q)
    }
    /// Host-selected actual candidate from a pinned catalog page. Return the
    /// unchanged native image only after verifying both original artifacts.
    /// Reading this file is not itself provider delivery or role verification.
    pub(crate) fn verified_sheet_image(&self, id: &str) -> Result<(PathBuf, String, Value)> {
        let s = selected(&self.manifest, id)?;
        let image_path = owned(&self.root, &s["image_path"])?;
        let image = bytes(&image_path, IMAGE_BYTES)?;
        let image_pin = hash(&image);
        if Some(image_pin.as_str()) != pin(&s["sha256"]) {
            return Err(stale("reference sheet image pin differs"));
        }
        let raw = bytes(
            &owned(&self.root, &s["native_receipt_path"])?,
            NATIVE_RECEIPT_BYTES,
        )?;
        let raw_pin = hash(&raw);
        if pin(&s["native_receipt_sha256"]).is_some_and(|p| p != raw_pin) {
            return Err(stale("reference sheet receipt pin differs"));
        }
        let receipt = strict_json_bounded(&raw, NATIVE_RECEIPT_BYTES)
            .map_err(|_| bad("invalid native reference receipt JSON"))?;
        if !native_receipt_matches(&self.manifest, s, &receipt) {
            return Err(stale(
                "reference sheet native rectangle/pixel receipt differs",
            ));
        }
        Ok((
            image_path,
            image_pin,
            json!({"source_sha256":self.manifest["source_sha256"],"manifest_sha256":self.manifest_sha,"sheet_id":id,"native_receipt_sha256":raw_pin,"region_xy":receipt["region_xy"],"pixel_mapping":receipt["pixel_mapping"],"width":receipt["width"],"height":receipt["height"],"role_candidates":s["role_candidates"],"level_candidates":s["level_candidates"],"native_png_sha256":s["sha256"],"source_view_role_verified":false,"measurement_verified":false}),
        ))
    }
    pub(crate) fn copy_sheet(
        &self,
        id: &str,
        dest_png: &Path,
        dest_receipt: &Path,
    ) -> Result<(String, Value, Value)> {
        let s = selected(&self.manifest, id)?;
        let image = bytes(&owned(&self.root, &s["image_path"])?, IMAGE_BYTES)?;
        let image_sha = hash(&image);
        if Some(image_sha.as_str()) != pin(&s["sha256"]) {
            return Err(stale("reference sheet image pin differs"));
        }
        let raw = bytes(
            &owned(&self.root, &s["native_receipt_path"])?,
            NATIVE_RECEIPT_BYTES,
        )?;
        let receipt = strict_json_bounded(&raw, NATIVE_RECEIPT_BYTES)
            .map_err(|_| bad("invalid native reference receipt JSON"))?;
        let raw_pin = hash(&raw);
        if let Some(expected) = pin(&s["native_receipt_sha256"]) {
            if expected != raw_pin {
                return Err(stale("reference sheet original native receipt pin differs"));
            }
        }

        if !native_receipt_matches(&self.manifest, s, &receipt) {
            return Err(stale(
                "reference sheet native rectangle/pixel receipt differs",
            ));
        }
        write_new(dest_png, &image)?;
        write_new(dest_receipt, &raw)?;
        let evidence = json!({"manifest_sha256":self.manifest_sha,"source_sha256":self.manifest["source_sha256"],"native_sha256":self.manifest["native_sha256"],"sheet_id":id,"native_receipt_sha256":raw_pin,"manifest_native_receipt_sha256":s["native_receipt_sha256"],"native_receipt_pin_declared":s["native_receipt_sha256"].is_string(),"local_image_leaf":dest_png.file_name().unwrap().to_string_lossy(),"native_projection_reused":true,"native_requery":false,"candidate":sheet_summary(s)});
        Ok((image_sha, receipt, evidence))
    }
}
fn native_receipt_matches(m: &Value, s: &Value, r: &Value) -> bool {
    r["schema"] == "tomo.dwg-reference-projection/1"
        && r["coordinates"] == "raw_source_units_world_xy"
        && r["source_units"] == m["source_units"]
        && r["resolved_units"] == m["resolved_units"]
        && r["source_bounds_xy"] == m["source_bounds_xy"]
        && r["region_xy"] == s["region_xy"]
        && r["pixel_mapping"] == s["pixel_mapping"]
        && r["width"] == s["width"]
        && r["height"] == s["height"]
        && r["presentation"]["schema"] == "tomo.dwg-cad-presentation/1"
        && r["png_out"]
            .as_str()
            .and_then(|p| Path::new(p).file_name())
            .and_then(|n| n.to_str())
            == s["image_path"].as_str()
}
/// Cold continuation validates the actual copied manifest and original native
/// receipt bytes; the original reference set directory need not be rewritten.
pub(crate) fn cold_manifest(raw: &[u8], pin: &str, source: &str, native: &str) -> Result<Value> {
    if hash(raw) != pin {
        return Err(stale("copied reference manifest pin differs"));
    }
    let m = strict_json_bounded(raw, MANIFEST_BYTES)
        .map_err(|_| bad("invalid copied reference manifest JSON"))?;
    verify_manifest(&m, source, native)?;
    Ok(m)
}
pub(crate) fn cold_sheet_matches(
    m: &Value,
    reference: &Value,
    raw_receipt: &[u8],
    receipt: &Value,
    image: &[u8],
) -> Result<bool> {
    let s = selected(
        m,
        reference["sheet_id"]
            .as_str()
            .ok_or_else(|| bad("prior reference sheet ID absent"))?,
    )?;
    Ok(reference["native_projection_reused"] == true
        && reference["native_requery"] == false
        && reference["native_receipt_sha256"] == hash(raw_receipt)
        && reference["manifest_native_receipt_sha256"] == s["native_receipt_sha256"]
        && reference["native_receipt_pin_declared"] == s["native_receipt_sha256"].is_string()
        && (!s["native_receipt_sha256"].is_string()
            || s["native_receipt_sha256"] == hash(raw_receipt))
        && reference["candidate"] == sheet_summary(s)
        && native_receipt_matches(m, s, receipt)
        && s["sha256"] == hash(image))
}
