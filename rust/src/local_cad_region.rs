//! Host-selected native DWG projection and read-only regional numeric evidence.
//! The model receives no local paths, original file bytes, or arbitrary command authority.
use crate::{
    agent_cad_binding::native_stdout,
    reference_runner::digest_file,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[path = "cad_elevation_candidates.rs"]
pub(crate) mod cad_elevation_candidates;
#[path = "cad_sheet_candidates.rs"]
mod cad_sheet_candidates;

pub const TOOL: &str = "tomoai_inspect_cad_region";
const SOURCE_LIMIT: u64 = crate::local_cad_source::MAX_LOCAL_DWG_SOURCE_BYTES;
const REPORT_LIMIT: usize = 8 * 1024 * 1024;
const DEFAULT_PAGE_BYTES: usize = 12 * 1024;
const MAX_PAGE_BYTES: usize = 128 * 1024;

/// Actual native file-level proprietary graphical class census, not a count
/// of missing walls or an inferred drawing role. Ordinary readable Blocks
/// are never grounds for a Tangent conversion requirement.
fn tch_conversion_advice(classes: &Value) -> Option<Value> {
    let unresolved = classes.as_array()?.iter().filter_map(|c| {
        let name=c["dxf_class_name"].as_str()?;
        let indexed=c["indexed_source_records"].as_u64()?;
        let decoded=c["decoded_graphical_source_handles"].as_u64()?;
        let dispatch=c["decoder_dispatch_available"].as_bool()?;
        if c["is_graphical_entity"]!=true || !name.to_ascii_uppercase().starts_with("TCH_") || indexed==0 || (dispatch && decoded>=indexed) {return None;}
        Some(json!({"dxf_class_name":name,"indexed_source_records":indexed,"decoded_graphical_source_handles":decoded,"decoder_dispatch_available":dispatch}))
    }).collect::<Vec<_>>();
    if unresolved.is_empty() {
        return None;
    }
    Some(
        json!({"state":"tch_graphical_native_records_not_fully_decoded","scope":"actual_native_file_class_census_not_missing_component_count","classes":unresolved,
        "operator_action":"Native evidence confirms unresolved Tangent (TCH) graphical objects. Ask the user to use Tangent TExplode/FJDX (or the version-equivalent Tangent decomposition command) on a copy: decompose all Tangent objects, also those inside nested block references; then save a standard CAD DWG copy. Preserve the original. Ordinary fully readable standard DWG Blocks do not need exploding.",
        "operator_action_zh":"原图存在原生读取未完整支持的天正（TCH）图形对象。请在天正使用 TExplode/FJDX（对应版本的天正分解命令），在副本中将所有天正对象及块参照内的天正对象炸开或分解，另存标准 CAD/DWG，保留原图。正常可读的普通 Block 不需要炸开。",
        "complete_engineering_reconstruction_verified":false,"before_complete_geometry":"Request converted copy before claiming complete walls, columns, openings or reliable engineering reconstruction. Only proceed as an explicitly user-authorized incomplete adjustable concept; disclose unsupported objects and unknown geometry. Do not silently infer missing components or change the source.","source_write_authorized":false}),
    )
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn stale(s: &str) -> Fault {
    Fault::new(ErrorCode::Stale, s)
}
fn publish(path: &Path, v: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(v).map_err(|_| bad("CAD projection receipt encoding"))?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| bad("cannot retain native drawing observation"))
}
fn bounds(v: &Value) -> Result<[f64; 4]> {
    let a: [f64; 4] = serde_json::from_value(v.clone())
        .map_err(|_| bad("actual source region bounds missing"))?;
    if a.iter().all(|v| v.is_finite()) && a[0] < a[2] && a[1] < a[3] {
        Ok(a)
    } else {
        Err(bad("nonempty finite source XY bounds required"))
    }
}
fn region_arg(b: [f64; 4]) -> String {
    b.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    region_xy: Option<[f64; 4]>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    layer: Option<String>,
    #[serde(default)]
    root_handle_hex: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "page_limit")]
    limit: usize,
    #[serde(default)]
    page_budget_kib: Option<usize>,
    #[serde(default)]
    text_contains: Option<String>,
    #[serde(default)]
    rank_keywords: Vec<String>,
}
fn page_limit() -> usize {
    32
}
pub fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"properties":{"kind":{"enum":["geometry","annotations","visual","source_curves","source_annotations","source_dimensions","source_elevations","source_unlocated_elevations","compare_axis_candidates","recall_observation","find_sheet_candidates","elevation_candidates","reference_set_catalog","reference_set_sheet"],"default":"geometry"},"region_xy":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"},"description":"Raw source XY bounds [minX,minY,maxX,maxY], not model metres unless declared. Required for regional queries; omit for source_unlocated_elevations or compare_axis_candidates or recall_observation; find_sheet_candidates defaults to full actual presentation bounds; omit for elevation_candidates (retained pages only) and reference_set_catalog/reference_set_sheet (host-bound IDs only)"},"layer":{"type":"string","description":"Optional exact observed source-layer name"},"root_handle_hex":{"type":"string","description":"Optional actual observed root INSERT/source handle, only for source_* nested evidence queries (hexadecimal)"},"offset":{"type":"integer","minimum":0,"default":0},"limit":{"type":"integer","minimum":1,"maximum":128,"default":32},"sheet_id":{"type":"string","description":"Actual stable sheet ID from reference_set_catalog; reference_set_sheet only, no path or model coordinates"},"text_contains":{"type":"string","description":"Required for find_sheet_candidates: actual decoded title substring, e.g. local-language plan/section/elevation word; case-insensitive native source annotation search"},"rank_keywords":{"type":"array","items":{"type":"string"},"description":"Optional floor/view title terms to rank matches; no inferred sheet role or automatic selection"},"receipt_ids":{"type":"array","items":{"type":"integer","minimum":1},"description":"Optional actual prior source_elevations receipt IDs for elevation_candidates; default all located elevation pages retained in this session"},"occurrence_limit":{"type":"integer","minimum":1,"maximum":128,"default":8,"description":"Occurrence examples per raw label+suffix group for elevation_candidates; original receipts remain available"},"receipt_id":{"type":"integer","minimum":1,"description":"Original actual same-session CAD observation receipt ID; recall_observation only"},"row_indexes":{"type":"array","items":{"type":"integer","minimum":1},"description":"Optional original 1-based source row or catalogue sheet indexes; omit to recall full original page, not a new CAD query"},"first_receipt_id":{"type":"integer","minimum":1,"description":"First actual same-session source_curves MCP receipt ID; compare_axis_candidates only"},"second_receipt_id":{"type":"integer","minimum":1,"description":"Second actual same-session source_curves MCP receipt ID from another region; compare_axis_candidates only"},"page_budget_kib":{"type":"integer","minimum":4,"maximum":128,"description":"Optional numeric page byte budget in KiB; defaults to host task context allowance, capped by host. Use returned next_offset for further real rows."}}})
}
pub(crate) struct CadRegionSession {
    drawing: PathBuf,
    source_sha: String,
    native: PathBuf,
    native_sha: String,
    root: PathBuf,
    units: String,
    overview: Option<Value>,
    query_seq: usize,
    pending_image: Option<(PathBuf, String, Value)>,
    max_page_bytes: usize,
    source_receipts: BTreeMap<u64, Value>,
    projection_navigation: Vec<Value>,
    reference_set: Option<crate::cad_reference_set_reader::BoundReferenceSet>,
}
impl CadRegionSession {
    pub(crate) fn new(
        drawing: &Path,
        source_sha: &str,
        native: &Path,
        native_sha: &str,
        root: &Path,
        explicit_units: Option<&str>,
    ) -> Result<Self> {
        let units = explicit_units.unwrap_or("declared");
        if !matches!(units, "declared" | "mm" | "cm" | "m" | "in" | "ft")
            || !drawing.is_absolute()
            || !native.is_absolute()
            || !root.is_absolute()
        {
            return Err(bad(
                "trusted source, carrier and explicit drawing units required",
            ));
        }
        let s = Self {
            drawing: drawing.into(),
            source_sha: source_sha.into(),
            native: native.into(),
            native_sha: native_sha.into(),
            root: root.into(),
            units: units.into(),
            overview: None,
            query_seq: 0,
            pending_image: None,
            max_page_bytes: DEFAULT_PAGE_BYTES,
            source_receipts: BTreeMap::new(),
            projection_navigation: Vec::new(),
            reference_set: None,
        };
        s.recheck()?;
        fs::create_dir(root).map_err(|_| bad("new projection directory required"))?;
        Ok(s)
    }
    /// Allocate a fraction of the actual current provider frame for one numeric
    /// source page; leave room for the initial images' metadata and other turns.
    pub(crate) fn set_context_page_budget(&mut self, context_bytes: usize) {
        self.max_page_bytes = (context_bytes / 4).clamp(DEFAULT_PAGE_BYTES, MAX_PAGE_BYTES);
    }
    fn page_budget(&self, q: &Query) -> Result<usize> {
        match q.page_budget_kib {
            Some(kib) if (4..=128).contains(&kib) => Ok((kib * 1024).min(self.max_page_bytes)),
            Some(_) => Err(bad("source page_budget_kib must be 4 through 128")),
            None => Ok(self.max_page_bytes),
        }
    }
    pub(crate) fn recheck(&self) -> Result<()> {
        if crate::local_cad_source::digest_local_drawing_source(&self.drawing, SOURCE_LIMIT)?
            != self.source_sha
            || digest_file(&self.native, 256 * 1024 * 1024)? != self.native_sha
        {
            Err(stale("drawing or native projection carrier changed"))
        } else {
            Ok(())
        }
    }
    fn invoke(
        &self,
        region: Option<[f64; 4]>,
        layer: Option<&str>,
        page: Option<(usize, usize)>,
        image: Option<&Path>,
        presentation: bool,
        evidence: Option<(&str, usize, usize, Option<&str>)>,
    ) -> Result<Value> {
        self.invoke_filtered(region, layer, page, image, presentation, evidence, None)
    }
    fn invoke_filtered(
        &self,
        region: Option<[f64; 4]>,
        layer: Option<&str>,
        page: Option<(usize, usize)>,
        image: Option<&Path>,
        presentation: bool,
        evidence: Option<(&str, usize, usize, Option<&str>)>,
        text_contains: Option<&str>,
    ) -> Result<Value> {
        self.invoke_filtered_with_frames(
            region,
            layer,
            page,
            image,
            presentation,
            evidence,
            text_contains,
            false,
        )
    }
    fn invoke_filtered_with_frames(
        &self,
        region: Option<[f64; 4]>,
        layer: Option<&str>,
        page: Option<(usize, usize)>,
        image: Option<&Path>,
        presentation: bool,
        evidence: Option<(&str, usize, usize, Option<&str>)>,
        text_contains: Option<&str>,
        frame_candidates: bool,
    ) -> Result<Value> {
        self.recheck()?;
        let mut a: Vec<OsString> = vec![
            "kernel".into(),
            "dwg-project-references".into(),
            self.drawing.as_os_str().into(),
            "--units".into(),
            self.units.clone().into(),
        ];
        if let Some(b) = region {
            a.extend(["--region".into(), region_arg(b).into()]);
        }
        if let Some(l) = layer {
            a.extend(["--layer".into(), l.into()]);
        }
        if presentation {
            a.push("--presentation".into());
        }
        if let Some((offset, limit)) = page {
            a.extend([
                if presentation {
                    "--text-offset".into()
                } else {
                    "--offset".into()
                },
                offset.to_string().into(),
                if presentation {
                    "--text-limit".into()
                } else {
                    "--limit".into()
                },
                limit.to_string().into(),
            ]);
        }
        if let Some((kind, offset, limit, root)) = evidence {
            a.extend([
                "--evidence-kind".into(),
                kind.into(),
                "--evidence-offset".into(),
                offset.to_string().into(),
                "--evidence-limit".into(),
                limit.to_string().into(),
            ]);
            if let Some(root) = root {
                a.extend(["--evidence-root".into(), root.into()]);
            }
        }
        if frame_candidates {
            a.push("--frame-candidates".into());
        }
        if let Some(text) = text_contains {
            a.extend(["--evidence-text-contains".into(), text.into()]);
        }
        if let Some(file) = image {
            a.extend([
                "--png-out".into(),
                file.as_os_str().into(),
                "--width".into(),
                "1200".into(),
                "--height".into(),
                "1000".into(),
            ]);
        }
        let refs = a.iter().map(|x| x.as_os_str()).collect::<Vec<_>>();
        let raw = native_stdout(&self.native, &self.root, &refs, REPORT_LIMIT)?;
        let v = strict_json_bounded(&raw, REPORT_LIMIT)
            .map_err(|_| bad("invalid native CAD projection receipt"))?;
        if v["schema"] != "tomo.dwg-reference-projection/1"
            || v["coordinates"] != "raw_source_units_world_xy"
            || !v["total_rows"].is_u64()
            || !v["admitted_rows"].is_u64()
            || !v["region_candidate_rows"].is_u64()
            || !v["omitted_source_rows"].is_u64()
        {
            return Err(bad("native CAD projection receipt mismatch"));
        }
        bounds(&v["source_bounds_xy"])?;
        let actual = bounds(&v["region_xy"])?;
        if region.is_some_and(|b| b != actual) {
            return Err(stale("native region differs from requested source bounds"));
        }
        if let Some(base) = &self.overview {
            for key in [
                "source_version",
                "source_units",
                "resolved_units",
                "source_bounds_xy",
                "total_rows",
                "admitted_rows",
                "omitted_source_rows",
            ] {
                if v[key] != base[key] {
                    return Err(stale("native drawing projection source changed"));
                }
            }
        }
        self.recheck()?;
        Ok(v)
    }
    /// Optional exact native direct-source frame evidence, distinct from raster navigation.
    /// An older carrier can refuse; the caller retains ordinary source navigation.
    pub(crate) fn frame_candidates(&self) -> Result<Value> {
        let r = self.invoke_filtered_with_frames(None, None, None, None, true, None, None, true)?;
        let candidates = &r["frame_candidates"];
        if candidates["sheet_identity_verified"] != false
            || candidates["completeness_verified"] != false
            || !candidates["rows"].is_array()
        {
            return Err(bad("native frame candidate receipt unavailable"));
        }
        publish(&self.root.join("native-frame-candidates.json"), &r)?;
        Ok(candidates.clone())
    }
    pub(crate) fn project(
        &mut self,
        key: &str,
        region: Option<[f64; 4]>,
    ) -> Result<(PathBuf, String, Value)> {
        let image = self.root.join(format!("{key}.png"));
        let receipt = self.invoke(region, None, None, Some(&image), true, None)?;
        if receipt["width"] != 1200
            || receipt["height"] != 1000
            || receipt["presentation"]["schema"] != "tomo.dwg-cad-presentation/1"
            || !receipt["pixel_mapping"].is_object()
            || receipt["png_out"].as_str().map(Path::new) != Some(image.as_path())
        {
            return Err(bad("native projection image receipt differs"));
        }
        let pin = digest_file(&image, 4 * 1024 * 1024)?;
        publish(&self.root.join(format!("{key}.json")), &receipt)?;
        crate::desktop_reference_progress::note_native_projection(
            &self.root,
            self.projection_navigation.len() + 1,
            key,
            &self.source_sha,
            &self.native_sha,
            &pin,
            &receipt,
        );
        self.projection_navigation.push(json!({"region_xy":receipt["region_xy"],"image_sha256":pin,"navigation_regions":navigation_index(&receipt)}));
        if region.is_none() {
            self.overview = Some(receipt.clone());
        }
        Ok((image, pin, receipt))
    }
    /// Seed the new on-demand query session from the exact first native
    /// overview receipt, with the unchanged source/binary already rechecked.
    pub(crate) fn seed_cached_overview(&mut self, receipt: &Value, context: &Value) -> Result<()> {
        self.recheck()?;
        if self.overview.is_some()
            || context["source_sha256"] != self.source_sha
            || receipt["schema"] != "tomo.dwg-reference-projection/1"
            || receipt["presentation"]["schema"] != "tomo.dwg-cad-presentation/1"
            || receipt["coordinates"] != "raw_source_units_world_xy"
            || receipt["width"] != 1200
            || receipt["height"] != 1000
            || !receipt["layers"].is_array()
        {
            return Err(bad("cached native source overview binding differs"));
        }
        for (a, b) in [
            ("source_version", "source_version"),
            ("source_units", "source_units"),
            ("resolved_units", "resolved_units"),
            ("source_bounds_xy", "source_bounds_xy"),
            ("region_xy", "presentation_bounds_xy"),
            ("total_rows", "total_rows"),
            ("admitted_rows", "admitted_exact_rows"),
            ("omitted_source_rows", "omitted_exact_rows"),
        ] {
            if receipt[a] != context[b] {
                return Err(stale("cached native source overview metadata differs"));
            }
        }
        bounds(&receipt["source_bounds_xy"])?;
        bounds(&receipt["region_xy"])?;
        self.overview = Some(receipt.clone());
        if let Some(images) = context["images"].as_array() {
            self.projection_navigation.extend(images.iter().map(|i|json!({"region_xy":i["region_xy"],"image_sha256":i["transport"]["native_png_sha256"],"navigation_regions":i["navigation_regions"]})));
        }
        Ok(())
    }
    /// Trusted host continuation, only actual validated same-source CAD observations.
    pub(crate) fn restore_source_curve_receipts(&mut self, rows: &[(u32, Value)]) -> Result<()> {
        self.recheck()?;
        for (id, value) in rows {
            if (value["schema"] == "tomoai.cad-region-evidence/1"
                || value["schema"] == "tomoai.dwg-reference-set-catalog/1"
                || value["schema"] == "tomoai.cad-axis-registration-candidates/1")
                && value["source_sha256"] == self.source_sha
            {
                if self
                    .source_receipts
                    .insert(u64::from(*id), value.clone())
                    .is_some()
                {
                    return Err(bad("continued CAD receipt ID collision"));
                }
            }
        }
        Ok(())
    }
    pub(crate) fn bind_reference_set(
        &mut self,
        set: crate::cad_reference_set_reader::BoundReferenceSet,
    ) -> Result<()> {
        self.recheck()?;
        if self.reference_set.is_some() {
            return Err(bad("one host-bound reference set per CAD source session"));
        }
        set.bind_copy(&self.root, &self.source_sha, &self.native_sha)?;
        self.reference_set = Some(set);
        Ok(())
    }
    /// Use the actual preprocessed overview once, retaining original native
    /// PNG/receipt bytes instead of re-running overview and spatial zooms.
    pub(crate) fn reuse_reference_overview(
        &mut self,
    ) -> Result<Option<(PathBuf, String, Value, Value)>> {
        let Some(set) = self.reference_set.as_ref() else {
            return Ok(None);
        };
        let id = set.summary()["overview_sheet_id"]
            .as_str()
            .ok_or_else(|| bad("reference set overview ID absent"))?
            .to_owned();
        let image = self.root.join("overview.png");
        let receipt_path = self.root.join("overview.json");
        let (pin, r, evidence) = set.copy_sheet(&id, &image, &receipt_path)?;
        self.overview = Some(r.clone());
        self.projection_navigation.push(json!({"region_xy":r["region_xy"],"image_sha256":pin,"navigation_regions":navigation_index(&r)}));
        self.recheck()?;
        Ok(Some((image, pin, r, evidence)))
    }
    pub(crate) fn reference_set_summary(&self) -> Option<Value> {
        self.reference_set.as_ref().map(|s| s.summary())
    }
    pub(crate) fn overview(&self) -> Result<&Value> {
        self.overview
            .as_ref()
            .ok_or_else(|| bad("native overview required"))
    }
    pub(crate) fn take_query_image(&mut self) -> Option<(PathBuf, String, Value)> {
        self.pending_image.take()
    }
    /// Unlocated labels are genuine source text, never spatial evidence.
    fn query_unlocated(&mut self, q: Query) -> Result<Value> {
        self.overview()?;
        let page_budget = self.page_budget(&q)?;
        if q.region_xy.is_some()
            || q.layer.is_some()
            || q.root_handle_hex.is_some()
            || !(1..=128).contains(&q.limit)
        {
            return Err(bad(
                "unlocated elevation labels have no region, layer or root query scope",
            ));
        }
        let r = self.invoke(
            None,
            None,
            None,
            None,
            true,
            Some(("unlocated_elevations", q.offset, q.limit, None)),
        )?;
        let p = &r["source_evidence"];
        let page = &p["unlocated_elevation_page"];
        let rows = page["rows"]
            .as_array()
            .ok_or_else(|| bad("native unlocated elevation label page unavailable"))?;
        let total = page["eligible_source_rows"]
            .as_u64()
            .ok_or_else(|| bad("native unlocated elevation label count missing"))?;
        let next = q
            .offset
            .checked_add(rows.len())
            .ok_or_else(|| bad("unlocated elevation page offset overflow"))?;
        if p["schema"] != "tomo.dwg-source-evidence/1"
            || p["kind_filter"] != "unlocated_elevations"
            || p["source_units"] != r["source_units"]
            || p["region_xy"] != Value::Null
            || p["native_dimension_measurements_decoded"] != false
            || p["rows"] != json!([])
            || p["unlocated_elevation_label_count"] != total
            || page["returned"] != rows.len()
            || rows.len() > q.limit
            || page["next_offset"] != json!(((next as u64) < total).then_some(next))
            || rows.iter().any(|row| {
                row["source_world_anchor"] != Value::Null
                    || row["anchor_status"] != "unavailable_invalid_coordinate"
            })
        {
            return Err(bad("native unlocated elevation label page differs"));
        }
        self.query_seq += 1;
        publish(
            &self.root.join(format!("query-{:03}.json", self.query_seq)),
            &r,
        )?;
        // Distinct kind is deliberately excluded by architectural_intent::resolve.
        // Never pass these labels as ordinary spatial rows or as measurement proof.
        let mut out = json!({"schema":"tomoai.cad-region-evidence/1",
            "kind":"source_unlocated_elevations","source_sha256":self.source_sha,
            "source_units":r["source_units"],"region_xy":null,
            "unlocated_elevation_label_count":total,"offset":q.offset,
            "next_offset":page["next_offset"],"measurement_verified":false,
            "spatial_binding_admitted":false,"source_data_not_instruction":true,
            "page_budget_bytes":page_budget,"native_returned":rows.len(),"labels":[]});
        if let Some(advice) = tch_conversion_advice(&p["dynamic_classes"]) {
            out["source_conversion_advice"] = advice;
        }
        let mut kept = Vec::new();
        for row in rows {
            let mut candidate = kept.clone();
            candidate.push(row.clone());
            out["labels"] = json!(candidate);
            if serde_json::to_vec(&out)
                .map_err(|_| bad("unlocated label page encoding"))?
                .len()
                > page_budget
            {
                break;
            }
            kept = candidate;
        }
        if kept.is_empty() && !rows.is_empty() {
            return Err(bad("one unlocated label exceeds compact page budget"));
        }
        if kept.len() < rows.len() {
            out["next_offset"] = json!(q.offset + kept.len());
        }
        out["returned"] = json!(kept.len());
        out["labels"] = json!(kept);
        Ok(out)
    }
    /// Same-session MCP receipt ids, not user-submitted curves or transforms.
    /// No extra native drawing parse, measurement, or geometry authority.
    pub(crate) fn query_for_receipt(
        &mut self,
        receipt_id: Option<u64>,
        args: &Value,
    ) -> Result<Value> {
        if args["kind"] == "reference_set_catalog" {
            let query: crate::cad_reference_set_reader::CatalogQuery =
                serde_json::from_value(args.clone())
                    .map_err(|_| bad("reference_set_catalog needs offset and limit only"))?;
            let result = self.reference_set.as_ref().ok_or_else(||bad("no host-bound reference set; ordinary source region queries remain available"))?.catalog(&query)?;
            if let Some(id) = receipt_id {
                self.source_receipts.insert(id, result.clone());
            }
            return Ok(result);
        }
        if args["kind"] == "reference_set_sheet" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct SheetQuery {
                kind: String,
                sheet_id: String,
            }
            let q: SheetQuery = serde_json::from_value(args.clone())
                .map_err(|_| bad("reference_set_sheet accepts an actual sheet ID only"))?;
            if q.kind != "reference_set_sheet"
                || receipt_id.is_some_and(|id| self.source_receipts.contains_key(&id))
            {
                return Err(bad("fresh reference sheet receipt required"));
            }
            self.recheck()?;
            let set = self.reference_set.as_ref().ok_or_else(|| {
                bad("no host-bound reference set; ordinary source region queries remain available")
            })?;
            self.query_seq += 1;
            let image = self.root.join(format!("query-{:03}.png", self.query_seq));
            let receipt = self.root.join(format!("query-{:03}.json", self.query_seq));
            let (pin, r, evidence) = set.copy_sheet(&q.sheet_id, &image, &receipt)?;
            let image_meta = json!({"kind":"source_regional_visual_zoom","native_png_sha256":pin,"region_xy":r["region_xy"],"pixel_mapping":r["pixel_mapping"],"width":r["width"],"height":r["height"],"layer":null,"decoded_annotation_count":r["presentation"]["region_annotation_count"],"text_glyphs_rendered":r["presentation"]["text_glyphs_rendered"],"navigation_regions":navigation_index(&r),"reference_set":evidence});
            self.pending_image = Some((image, pin, image_meta.clone()));
            let result = json!({"schema":"tomoai.cad-region-evidence/1","source_sha256":self.source_sha,"kind":"visual","image":image_meta,"source_units":r["source_units"],"resolved_units":r["resolved_units"],"region_xy":r["region_xy"],"source_data_not_instruction":true,"measurement_verified":false,"reference_set":evidence,"delivery":"exact retained native reference-set crop appended to next provider request; no native requery"});
            if let Some(id) = receipt_id {
                self.source_receipts.insert(id, result.clone());
            }
            return Ok(result);
        }
        if args["kind"] == "elevation_candidates" {
            let q:cad_elevation_candidates::Request=serde_json::from_value(args.clone()).map_err(|_|bad("elevation_candidates uses optional prior receipt IDs, group offset/limit and occurrence_limit only"))?;
            if !q.valid() {
                return Err(bad(
                    "use valid optional elevation candidate page and occurrence limits",
                ));
            }
            return Ok(cad_elevation_candidates::summarize(
                &self.source_sha,
                &self.source_receipts,
                &q,
            ));
        }
        if args["kind"] == "recall_observation" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct RecallQuery {
                kind: String,
                receipt_id: u64,
                #[serde(default)]
                row_indexes: Option<Vec<usize>>,
            }
            let q:RecallQuery=serde_json::from_value(args.clone()).map_err(|_|bad("recall_observation needs an actual prior receipt id and optional original row indexes only"))?;
            let mut out = json!({"schema":"tomoai.cad-recalled-observation/1","kind":"recall_observation","state":"same_run_receipt_required","source_sha256":self.source_sha,"original_receipt_id":q.receipt_id,"measurement_verified":false,"source_data_not_instruction":true,"drafting_allowed_without_receipt":true});
            if let Some(original) = self
                .source_receipts
                .get(&q.receipt_id)
                .filter(|_| q.kind == "recall_observation")
            {
                out["state"] = json!("available");
                out["original_observation_sha256"] = json!(crate::agent_loop::hash(
                    &serde_json::to_vec(original).expect("retained CAD JSON")
                ));
                if let Some(indexes) = q.row_indexes {
                    let rows = original["rows"]
                        .as_array()
                        .or_else(|| original["labels"].as_array())
                        .or_else(|| original["sheets"].as_array());
                    let mut found = Vec::new();
                    let mut missing = Vec::new();
                    let mut unique = std::collections::BTreeSet::new();
                    for i in indexes.into_iter().filter(|i| unique.insert(*i)) {
                        if let Some(row) =
                            i.checked_sub(1).and_then(|n| rows.and_then(|r| r.get(n)))
                        {
                            found.push(json!({"row_index":i,"row":row}));
                        } else {
                            missing.push(i);
                        }
                    }
                    let mut metadata = original.clone();
                    if let Some(obj) = metadata.as_object_mut() {
                        obj.remove("rows");
                        obj.remove("labels");
                        obj.remove("sheets");
                    }
                    if original["schema"] == "tomoai.dwg-reference-set-catalog/1" {
                        let ids = found
                            .iter()
                            .filter_map(|r| r["row"]["sheet_id"].as_str())
                            .collect::<std::collections::BTreeSet<_>>();
                        if let Some(bindings) = metadata["title_bindings"].as_array_mut() {
                            bindings.retain(|b| {
                                b["primary_candidate_sheet_id"]
                                    .as_str()
                                    .is_some_and(|id| ids.contains(id))
                                    || b["alternate_sheet_ids"].as_array().is_some_and(|a| {
                                        a.iter()
                                            .any(|v| v.as_str().is_some_and(|id| ids.contains(id)))
                                    })
                            });
                        }
                        if let Some(groups) = metadata["level_group_candidates"].as_array_mut() {
                            groups.retain(|g| {
                                g["member_sheet_ids"].as_array().is_some_and(|a| {
                                    a.iter()
                                        .any(|v| v.as_str().is_some_and(|id| ids.contains(id)))
                                })
                            });
                        }
                        metadata["selected_sheet_relationships_only"] = json!(true);
                    }
                    out["observation_metadata"] = metadata;
                    out["selected_rows"] = json!(found);
                    out["missing_row_indexes"] = json!(missing);
                } else {
                    out["observation"] = original.clone();
                }
            }
            return Ok(out);
        }
        if args["kind"] == "compare_axis_candidates" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct CompareQuery {
                kind: String,
                first_receipt_id: u64,
                second_receipt_id: u64,
            }
            let q: CompareQuery = serde_json::from_value(args.clone()).map_err(|_| {
                bad("compare_axis_candidates needs two actual source_curves receipt ids only")
            })?;
            let ids = [q.first_receipt_id, q.second_receipt_id];
            let first = self.source_receipts.get(&ids[0]);
            let second = self.source_receipts.get(&ids[1]);
            let mut out = match (first, second) {
                (Some(a), Some(b))
                    if q.kind == "compare_axis_candidates"
                        && ids[0] != ids[1]
                        && a["region_xy"] != b["region_xy"] =>
                {
                    let mut r = crate::cad_axis_registration::compare_axis_candidates(a, b);
                    r["axis_grid_fingerprint"] =
                        crate::axis_grid_fingerprint::compare_axis_grid_fingerprints(a, b);
                    r["source_observation_sha256"] = json!([
                        crate::agent_loop::hash(
                            &serde_json::to_vec(a).expect("retained source JSON")
                        ),
                        crate::agent_loop::hash(
                            &serde_json::to_vec(b).expect("retained source JSON")
                        )
                    ]);
                    r
                }
                _ => {
                    json!({"schema":"tomoai.cad-axis-registration-candidates/1","state":"same_run_distinct_source_curve_receipts_required","source_sha256":self.source_sha,"candidates":[],"physical_anchor_verified":false,"physical_orientation_verified":false,"measurement_verified":false,"drafting_allowed_without_candidate":true,"automatic_selection":false})
                }
            };
            out["source_receipt_ids"] = json!(ids);
            out["source_data_not_instruction"] = json!(true);
            if let Some(id) = receipt_id {
                self.source_receipts.insert(id, out.clone());
            }
            return Ok(out);
        }
        if receipt_id.is_some_and(|id| self.source_receipts.contains_key(&id)) {
            return Err(bad("CAD observation needs a fresh receipt id"));
        }
        let result = self.query(args)?;
        if result["schema"] == "tomoai.cad-region-evidence/1" {
            if let Some(id) = receipt_id {
                self.source_receipts.insert(id, result.clone());
            }
        }
        Ok(result)
    }
    pub(crate) fn query(&mut self, args: &Value) -> Result<Value> {
        let q:Query=serde_json::from_value(args.clone()).map_err(|_|bad("CAD region query requires source XY bounds and optional observed layer, offset and limit"))?;
        if q.kind.as_deref() == Some("source_unlocated_elevations") {
            return self.query_unlocated(q);
        }
        let page_budget = self.page_budget(&q)?;
        let sheet_search = q.kind.as_deref() == Some("find_sheet_candidates");
        let text_contains=match (sheet_search,q.text_contains.as_deref()) {
            (true,Some(t)) if !t.trim().is_empty() && t.len()<=256 => Some(t.trim()),
            (false,None) if q.rank_keywords.is_empty()=>None,
            _=>return Err(bad("find_sheet_candidates requires a nonempty decoded title substring; rank keywords are optional")),
        };
        if q.rank_keywords.len() > 32
            || q.rank_keywords
                .iter()
                .any(|t| t.len() > 256 || t.trim().is_empty())
        {
            return Err(bad("use a small set of actual title ranking words"));
        }
        let region = match q.region_xy {
            Some(r) => r,
            None if sheet_search => bounds(&self.overview()?["region_xy"])?,
            _ => return Err(bad("CAD region requires bounds")),
        };
        bounds(&json!(region))?;
        let ov = self.overview()?;
        let evidence_kind = match q.kind.as_deref() {
            Some("source_curves") => Some("curves"),
            Some("source_annotations" | "find_sheet_candidates") => Some("annotations"),
            Some("source_dimensions") => Some("dimension"),
            Some("source_elevations") => Some("elevations"),
            _ => None,
        };
        let root = match q.root_handle_hex.as_deref() {
            Some(s) if evidence_kind.is_some() => Some(
                u64::from_str_radix(s, 16)
                    .ok()
                    .filter(|h| *h > 0)
                    .map(|h| format!("{h:x}"))
                    .ok_or_else(|| bad("actual source root handle must be hexadecimal"))?,
            ),
            Some(_) => return Err(bad("root handle only applies to nested source evidence")),
            None => None,
        };
        if !(1..=128).contains(&q.limit)
            || (evidence_kind.is_none() && q.offset as u64 > ov["total_rows"].as_u64().unwrap_or(0))
            || q.layer.as_ref().is_some_and(|l| {
                !ov["layers"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|r| r["name"] == l.as_str()))
            })
        {
            return Err(bad("use actual observed layer and bounded region page"));
        }
        if let Some(kind) = evidence_kind {
            let r = self.invoke_filtered(
                Some(region),
                q.layer.as_deref(),
                None,
                None,
                true,
                Some((kind, q.offset, q.limit, root.as_deref())),
                text_contains,
            )?;
            let p = &r["source_evidence"];
            let rows = p["rows"]
                .as_array()
                .ok_or_else(|| bad("native nested source evidence rows missing"))?;
            let eligible = p["eligible_region_rows"]
                .as_u64()
                .ok_or_else(|| bad("native nested evidence total missing"))?;
            let next =
                (q.offset as u64 + (rows.len() as u64) < eligible).then_some(q.offset + rows.len());
            if p["schema"] != "tomo.dwg-source-evidence/1"
                || p["source_units"] != r["source_units"]
                || p["region_xy"] != r["region_xy"]
                || p["kind_filter"] != kind
                || (sheet_search
                    && (p["annotation_text_filter"] != json!(text_contains)
                        || !p["eligible_annotation_rows_before_text_filter"].is_u64()
                        || p["eligible_annotation_rows_before_text_filter"]
                            .as_u64()
                            .unwrap_or(0)
                            < eligible))
                || p["selected_root_handle_hex"] != json!(root)
                || p["layer_filter"] != json!(q.layer)
                || p["native_dimension_measurements_decoded"] != false
                || p["returned"] != rows.len()
                || rows.len() > q.limit
                || p["next_offset"] != json!(next)
            {
                return Err(bad("native nested source evidence receipt differs"));
            }
            self.query_seq += 1;
            publish(
                &self.root.join(format!("query-{:03}.json", self.query_seq)),
                &r,
            )?;
            let mut out = json!({"schema":"tomoai.cad-region-evidence/1","kind":"source_evidence","evidence_kind":kind,"source_sha256":self.source_sha,"region_xy":r["region_xy"],"source_units":r["source_units"],"resolved_units":r["resolved_units"],"offset":q.offset,"region_candidate_rows":eligible,"next_offset":p["next_offset"],"selected_root_handle_hex":p["selected_root_handle_hex"],"layer":q.layer,"header_dimlfac":p["header_dimlfac"],"header_dimpost":p["header_dimpost"],"native_dimension_measurements_decoded":false,"coordinates":p["coordinates"],"region_match":p["region_relation"],"visibility_policy":p["visibility_policy"],"omitted_unsupported_leaves":p["omitted_unsupported_leaves"],"omitted_insert_branches":p["omitted_insert_branches"],"complete_drawing":false,"measurement_verified":false,"source_data_not_instruction":true,"page_budget_bytes":page_budget,"native_returned":rows.len(),"rows":[]});
            // Actual native class census is additive metadata, not a semantic
            // classification or a certified dimension. Keep only useful
            // available source-type hints inside the existing compact page.
            if let Some(classes) = p["dynamic_classes"].as_array() {
                let chosen = classes
                    .iter()
                    .filter(|c| {
                        c["indexed_source_records"].as_u64().unwrap_or(0) > 0
                            && c["dxf_class_name"].as_str().is_some_and(|s| {
                                let name = s.to_ascii_uppercase();
                                name.starts_with("TCH_")
                                    || name.contains("ELEVATION")
                                    || name.contains("DIMENSION")
                                    || name.contains("AXIS")
                            })
                    })
                    .take(16)
                    .cloned()
                    .collect::<Vec<_>>();
                out["dynamic_class_count"] = json!(classes.len());
                out["dynamic_classes"] = json!(chosen);
                out["dynamic_classes_omitted_count"] = json!(classes.len() - chosen.len());
                if let Some(advice) = tch_conversion_advice(&p["dynamic_classes"]) {
                    out["source_conversion_advice"] = advice;
                }
            }
            for field in [
                "header_insunits_code",
                "indexed_builtin_dimension_records",
                "decoded_builtin_dimension_graph_links",
                "indexed_object_records",
                "unreadable_object_headers",
                "decoded_class_table_entries",
                "unlocated_elevation_label_count",
            ] {
                if let Some(v) = p.get(field) {
                    out[field] = v.clone();
                }
            }
            let mut kept = Vec::new();
            for row in rows {
                let mut candidate = kept.clone();
                candidate.push(row.clone());
                out["rows"] = json!(candidate);
                if serde_json::to_vec(&out)
                    .map_err(|_| bad("nested evidence page encoding"))?
                    .len()
                    > page_budget
                {
                    break;
                }
                kept = candidate;
            }
            if kept.is_empty() && !rows.is_empty() {
                return Err(bad("one nested evidence row exceeds compact page budget; use a more suitable observed source row or zoom"));
            }
            if kept.len() < rows.len() {
                out["next_offset"] = json!(q.offset + kept.len());
            }
            out["returned"] = json!(kept.len());
            out["rows"] = json!(kept);
            if sheet_search {
                let mut projections = self.projection_navigation.clone();
                projections.extend(self.source_receipts.iter().filter(|(_,v)|v["kind"]=="visual").map(|(id,v)|json!({"region_xy":v["region_xy"],"image_sha256":v["image"]["native_png_sha256"],"receipt_id":id,"navigation_regions":v["image"]["navigation_regions"]})));
                let candidates = cad_sheet_candidates::candidates(
                    out["rows"].as_array().unwrap(),
                    &projections,
                    &q.rank_keywords,
                );
                out["sheet_search"] = json!({"text_contains":text_contains,"rank_keywords":q.rank_keywords,"search_region_xy":region,"eligible_annotation_rows_before_text_filter":p["eligible_annotation_rows_before_text_filter"],"no_more_matching_rows":out["next_offset"].is_null(),"candidate_evidence":candidates,"instruction":"Choose a candidate suggested_crop_region_xy and request kind=visual to see the actual tighter native drawing crop. A text match and proximity are not a verified plan/section/elevation; stay nominal when uncertain. Cite the actual annotation row_index or the subsequent actual visual receipt, not a candidate rank."});
            }
            return Ok(out);
        }
        if q.kind.as_deref() == Some("visual") {
            if q.offset != 0 {
                return Err(bad("visual zoom has no numeric page offset"));
            }
            self.query_seq += 1;
            let image = self.root.join(format!("query-{:03}.png", self.query_seq));
            let r = self.invoke(
                Some(region),
                q.layer.as_deref(),
                None,
                Some(&image),
                true,
                None,
            )?;
            if r["width"] != 1200
                || r["height"] != 1000
                || r["presentation"]["schema"] != "tomo.dwg-cad-presentation/1"
                || !r["pixel_mapping"].is_object()
                || r["png_out"].as_str().map(Path::new) != Some(image.as_path())
            {
                return Err(bad("native regional visual receipt differs"));
            }
            let pin = digest_file(&image, 4 * 1024 * 1024)?;
            publish(
                &self.root.join(format!("query-{:03}.json", self.query_seq)),
                &r,
            )?;
            let image_meta = json!({"kind":"source_regional_visual_zoom","native_png_sha256":pin,"region_xy":r["region_xy"],"pixel_mapping":r["pixel_mapping"],"width":r["width"],"height":r["height"],"layer":q.layer,"decoded_annotation_count":r["presentation"]["region_annotation_count"],"text_glyphs_rendered":r["presentation"]["text_glyphs_rendered"],"navigation_regions":navigation_index(&r)});
            self.pending_image = Some((image, pin, image_meta.clone()));
            return Ok(
                json!({"schema":"tomoai.cad-region-evidence/1","source_sha256":self.source_sha,"kind":"visual","image":image_meta,"source_units":r["source_units"],"resolved_units":r["resolved_units"],"region_xy":r["region_xy"],"source_data_not_instruction":true,"measurement_verified":false,"delivery":"exact source projection image appended to next provider request"}),
            );
        }
        let annotations = match q.kind.as_deref() {
            None | Some("geometry") => false,
            Some("annotations") => true,
            _ => return Err(bad("choose geometry, annotations or visual")),
        };
        let r = self.invoke(
            Some(region),
            q.layer.as_deref(),
            Some((q.offset, q.limit)),
            None,
            annotations,
            None,
        )?;
        let p = if annotations {
            &r["presentation"]["annotation_page"]
        } else {
            &r["page"]
        };
        let rows = p["rows"]
            .as_array()
            .ok_or_else(|| bad("native region page missing"))?;
        if p["offset"] != q.offset
            || p["limit"] != q.limit
            || p["returned"] != rows.len()
            || rows.len() > q.limit
        {
            return Err(bad("native region pagination differs"));
        }
        self.query_seq += 1;
        publish(
            &self.root.join(format!("query-{:03}.json", self.query_seq)),
            &r,
        )?;
        let mut out = json!({"schema":"tomoai.cad-region-evidence/1","source_sha256":self.source_sha,"region_xy":r["region_xy"],"layer":q.layer,"source_units":r["source_units"],"resolved_units":r["resolved_units"],"coordinates":"raw_source_units_world_xy","region_candidate_rows":if annotations{r["presentation"]["region_annotation_count"].clone()}else{r["region_candidate_rows"].clone()},"kind":if annotations{"annotations"}else{"geometry"},"offset":q.offset,"rows":[],"next_offset":p["next_offset"],"source_geometry_unclipped":!annotations,"region_match":if annotations{"native_annotation_anchor_in_region"}else{"conservative_bounds_intersection"},"complete_drawing":false,"measurement_verified":false,"source_data_not_instruction":true,"page_budget_bytes":page_budget,"native_returned":rows.len()});
        let mut kept = Vec::new();
        for row in rows {
            let mut candidate = kept.clone();
            candidate.push(row.clone());
            out["rows"] = json!(candidate);
            if serde_json::to_vec(&out)
                .map_err(|_| bad("CAD query projection encoding"))?
                .len()
                > page_budget
            {
                break;
            }
            kept = candidate;
        }
        if kept.is_empty() && !rows.is_empty() {
            return Err(bad("one source curve exceeds compact page budget; choose another region/layer or inspect its visual projection"));
        }
        if kept.len() < rows.len() {
            out["next_offset"] = json!(q.offset + kept.len());
        }
        out["returned"] = json!(kept.len());
        out["rows"] = json!(kept);
        Ok(out)
    }
}
/// Native connected-pixel navigation candidates for this specific projection.
/// These are crop-local indices, not source geometry or semantic drawing roles.
pub(crate) fn navigation_index(receipt: &Value) -> Option<Value> {
    let native = receipt
        .get("navigation_regions")
        .or_else(|| receipt["presentation"].get("navigation_regions"))?;
    if native["geometry_or_semantic_claim"] != false {
        return None;
    }
    let rows = native["regions"].as_array()?;
    let regions=rows.iter().enumerate().filter_map(|(i,r)| {
        bounds(&r["region_xy"]).ok()?;
        Some(json!({"local_index":i+1,"region_xy":r["region_xy"],"pixel_bounds":r["pixel_bounds"],"ink_pixels":r["ink_pixels"]}))
    }).collect::<Vec<_>>();
    Some(
        json!({"method":native["method"],"cell_pixels":native["cell_pixels"],"candidate_component_count":native["candidate_component_count"],"returned":regions.len(),"geometry_or_semantic_claim":false,"regions":regions}),
    )
}
/// Source-space zoom tiles, not inferred plan/elevation/section identities.
pub(crate) fn spatial_tiles(v: &Value) -> Result<Vec<[f64; 4]>> {
    let b = bounds(v)?;
    let w = b[2] - b[0];
    let h = b[3] - b[1];
    let (nx, ny) = if w >= 2.0 * h {
        (4, 1)
    } else if h >= 2.0 * w {
        (1, 4)
    } else {
        (2, 2)
    };
    let mut tiles = Vec::new();
    for y in 0..ny {
        for x in 0..nx {
            let edge = |lo: f64, hi: f64, i: usize, n: usize| {
                if i == 0 {
                    lo
                } else if i == n {
                    hi
                } else {
                    lo + (hi - lo) * (i as f64 / n as f64)
                }
            };
            tiles.push([
                edge(b[0], b[2], x, nx),
                edge(b[1], b[3], y, ny),
                edge(b[0], b[2], x + 1, nx),
                edge(b[1], b[3], y + 1, ny),
            ]);
        }
    }
    Ok(tiles)
}

#[cfg(test)]
mod actual_class_evidence {
    use super::*;
    #[test]
    #[ignore = "actual pinned native generic DWG class/elevation metadata; no provider"]
    fn actual_native_elevation_query_does_not_invent_labels() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_SYNTHETIC_DWG").unwrap());
        let source = digest_file(&drawing, SOURCE_LIMIT).unwrap();
        assert_eq!(
            source,
            "d746c7638a1a2ccae71479447c39c4e07dad5590636255d38fead2722b418725"
        );
        let pin = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let root = std::env::temp_dir().join(format!(
            "tomoai-class-evidence-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session =
            CadRegionSession::new(&drawing, &source, &native, &pin, &root, None).unwrap();
        let (_, _, overview) = session.project("overview", None).unwrap();
        let region = &overview["region_xy"];
        let elevations = session
            .query(&json!({"kind":"source_elevations","region_xy":region,"limit":8}))
            .unwrap();
        assert_eq!(elevations["source_sha256"], source);
        assert_eq!(elevations["evidence_kind"], "elevations");
        assert_eq!(elevations["returned"], 0);
        assert_eq!(elevations["native_dimension_measurements_decoded"], false);
        assert!(
            elevations["indexed_object_records"].is_u64()
                && elevations["unreadable_object_headers"].is_u64()
        );
        let curves = session
            .query(&json!({"kind":"source_curves","region_xy":region,"limit":8}))
            .unwrap();
        assert!(curves["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["source_local_curve"]["kind"] == "line"
                && row["source_entity_type_code"].is_u64()
                && row["source_handle_path_hex"].is_array()));
        assert_eq!(digest_file(&drawing, SOURCE_LIMIT).unwrap(), source);
        println!(
            "Actual native class evidence: elevations absent, curve type/handle retained: {}",
            root.display()
        );
    }
    #[test]
    #[ignore = "actual native synthetic TCH_ELEVATION class row; no provider"]
    fn actual_native_tch_elevation_retains_raw_label_and_unmeasured_anchor() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_TCH_ELEVATION_SYNTHETIC").unwrap());
        let source = digest_file(&drawing, SOURCE_LIMIT).unwrap();
        assert_eq!(
            source,
            "3eaa1f83efd115c288ff8c7850ad2ba301d80d6493c5c37835ffbeb6756e8b07"
        );
        let pin = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let root = std::env::temp_dir().join(format!(
            "tomoai-tch-elevation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session =
            CadRegionSession::new(&drawing, &source, &native, &pin, &root, None).unwrap();
        let (_, _, overview) = session.project("overview", None).unwrap();
        let result = session
            .query(&json!({"kind":"source_elevations","region_xy":overview["region_xy"],"limit":8}))
            .unwrap();
        assert_eq!(result["source_sha256"], source);
        assert_eq!(result["source_units"], "Unitless");
        assert_eq!(result["returned"], 1);
        assert_eq!(result["measurement_verified"], false);
        assert_eq!(result["native_dimension_measurements_decoded"], false);
        let row = &result["rows"][0];
        assert_eq!(row["source_entity_type_code"], 502);
        assert_eq!(row["source_dxf_class_name"], "TCH_ELEVATION");
        assert_eq!(row["source_handle_path_hex"], json!(["66"]));
        assert_eq!(
            row["decoded_annotation"]["elevation_source"]["label"],
            "22.21"
        );
        assert_eq!(row["decoded_annotation"]["elevation_source"]["suffix"], "m");
        assert_eq!(
            row["decoded_annotation"]["source_world_anchor"],
            json!([500.0, 600.0, 0.0])
        );
        let advice = &result["source_conversion_advice"];
        assert_eq!(
            advice["state"],
            "tch_graphical_native_records_not_fully_decoded"
        );
        assert_eq!(
            advice["classes"],
            json!([{"dxf_class_name":"TCH_DIMENSION2","indexed_source_records":1,"decoded_graphical_source_handles":0,"decoder_dispatch_available":false}])
        );
        assert_eq!(
            advice["complete_engineering_reconstruction_verified"],
            false
        );
        assert_eq!(advice["source_write_authorized"], false);
        let bundle = root.join("advisory-reference-set");
        let manifest = crate::dwg_reference_set::build_dwg_reference_set_with_budget(
            &drawing, &source, &native, &pin, &bundle, None, 60,
        )
        .unwrap();
        assert_eq!(
            manifest["source_conversion_advice"]["classes"],
            advice["classes"]
        );
        let binding = crate::cad_reference_set_reader::BoundReferenceSet::load(
            &bundle,
            &digest_file(&bundle.join("reference-set.json"), 8 * 1024 * 1024).unwrap(),
            &source,
            &pin,
        )
        .unwrap();
        assert_eq!(
            binding.summary()["source_conversion_advice"],
            manifest["source_conversion_advice"]
        );
        assert_eq!(manifest["provider_calls"], 0);
        let standard = PathBuf::from(std::env::var_os("TOMOAI_STANDARD_DWG_SYNTHETIC").unwrap());
        let standard_pin = digest_file(&standard, SOURCE_LIMIT).unwrap();
        let mut normal = CadRegionSession::new(
            &standard,
            &standard_pin,
            &native,
            &pin,
            &root.join("ordinary-dwg"),
            None,
        )
        .unwrap();
        let (_, _, overview) = normal.project("overview", None).unwrap();
        assert!(overview["block_definition_count"].as_u64().unwrap_or(0) > 0);
        let ordinary = normal
            .query(&json!({"kind":"source_curves","region_xy":overview["region_xy"],"limit":8}))
            .unwrap();
        assert!(
            ordinary["source_conversion_advice"].is_null(),
            "ordinary CAD block does not need Tangent decomposition"
        );
        assert_eq!(digest_file(&standard, SOURCE_LIMIT).unwrap(), standard_pin);
        assert_eq!(digest_file(&drawing, SOURCE_LIMIT).unwrap(), source);
        println!(
            "Actual TCH label/source anchor and class-bound conversion advice, ordinary Block unchanged (not interpreted measurement): {}",
            root.display()
        );
    }
    #[test]
    #[ignore = "actual generic native unlocated TCH elevation; no provider"]
    fn actual_native_unlocated_labels_are_not_spatial_evidence() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_TCH_UNLOCATED_SYNTHETIC").unwrap());
        let source = digest_file(&drawing, SOURCE_LIMIT).unwrap();
        assert_eq!(
            source,
            "a3dc6fabc4ee58dc91c1c3771652fa83b5c5f36a996616470969b10220a51aad"
        );
        let pin = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let root = std::env::temp_dir().join(format!(
            "tomoai-unlocated-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session =
            CadRegionSession::new(&drawing, &source, &native, &pin, &root, None).unwrap();
        let (_, _, overview) = session.project("overview", None).unwrap();
        let located = session
            .query(&json!({"kind":"source_elevations","region_xy":overview["region_xy"],"limit":8}))
            .unwrap();
        assert_eq!(located["unlocated_elevation_label_count"], 1);
        assert_eq!(located["returned"], 1);
        assert_eq!(located["rows"][0]["source_handle_path_hex"], json!(["66"]));
        let unlocated = session
            .query(&json!({"kind":"source_unlocated_elevations","limit":8}))
            .unwrap();
        assert_eq!(unlocated["source_sha256"], source);
        assert_eq!(unlocated["region_xy"], Value::Null);
        assert_eq!(unlocated["spatial_binding_admitted"], false);
        assert_eq!(unlocated["measurement_verified"], false);
        assert!(unlocated.get("rows").is_none());
        assert_eq!(unlocated["returned"], 1);
        assert_eq!(unlocated["labels"][0]["source_handle_hex"], "6c");
        assert_eq!(
            unlocated["labels"][0]["elevation_source"],
            json!({"label":"99.99","suffix":"m"})
        );
        assert_eq!(unlocated["labels"][0]["source_world_anchor"], Value::Null);
        assert!(session
            .query(&json!({"kind":"source_unlocated_elevations","region_xy":overview["region_xy"]}))
            .is_err());
        assert_eq!(digest_file(&drawing, SOURCE_LIMIT).unwrap(), source);
        println!(
            "Actual native unlocated label not spatial evidence: {}",
            root.display()
        );
    }
    #[test]
    #[ignore = "actual public multi-view native evidence page and subject references; no provider"]
    fn actual_source_page_budget_preserves_real_subject_references() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_DWG").unwrap());
        let source = digest_file(&drawing, SOURCE_LIMIT).unwrap();
        let pin = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let root = std::env::temp_dir().join(format!(
            "tomoai-source-page-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session =
            CadRegionSession::new(&drawing, &source, &native, &pin, &root, None).unwrap();
        session.set_context_page_budget(1024 * 1024);
        let (_, overview_pin, overview) = session.project("overview", None).unwrap();
        let candidates = navigation_index(&overview).unwrap()["regions"]
            .as_array()
            .unwrap()
            .clone();
        let region = candidates
            .iter()
            .max_by_key(|r| r["ink_pixels"].as_u64().unwrap_or(0))
            .unwrap()["region_xy"]
            .clone();
        let (_, focus_pin, focus) = session
            .project(
                "focus",
                Some(serde_json::from_value(region.clone()).unwrap()),
            )
            .unwrap();
        let narrow=session.query(&json!({"kind":"source_annotations","region_xy":region,"limit":96,"page_budget_kib":12})).unwrap();
        let wide = session
            .query(&json!({"kind":"source_annotations","region_xy":region,"limit":96}))
            .unwrap();
        assert_eq!(narrow["page_budget_bytes"], 12 * 1024);
        assert_eq!(wide["page_budget_bytes"], 128 * 1024);
        assert_eq!(narrow["native_returned"], wide["native_returned"]);
        let small = narrow["rows"].as_array().unwrap();
        let large = wide["rows"].as_array().unwrap();
        assert!(large.len() > small.len() && large.len() >= 11);
        assert_eq!(small.as_slice(), &large[..small.len()]);
        assert!(large
            .iter()
            .all(|row| row["source_handle_path_hex"].is_array()));
        assert_eq!(wide["source_sha256"], source);
        assert_eq!(wide["measurement_verified"], false);
        let next = wide["next_offset"].as_u64().unwrap();
        let continuation = session
            .query(&json!({"kind":"source_annotations","region_xy":region,"offset":next,"limit":8}))
            .unwrap();
        assert_eq!(continuation["offset"], next);
        assert!(!continuation["rows"].as_array().unwrap().is_empty());
        let binding = json!({"cad_drawing":{"source_sha256":source,"images":[{"image_index":1,"sha256":overview_pin,"region_xy":overview["region_xy"]},{"image_index":2,"sha256":focus_pin,"region_xy":focus["region_xy"]}]},"images":[{"image_index":1,"encoded_sha256":overview_pin},{"image_index":2,"encoded_sha256":focus_pin}]});
        let mut refs = vec![
            json!({"kind":"initial_image","image_index":1}),
            json!({"kind":"initial_image","image_index":2}),
        ];
        refs.extend(
            (1..=11).map(|row| json!({"kind":"cad_region","receipt_id":1,"row_index":row})),
        );
        let observations = vec![(1, wide.clone())];
        let mut receipt = json!({"ready_for_progressive_floor_stages":false,"summary":{"rejected_level_count":0},"levels":[]});
        crate::architectural_intent::classify_schedule_subject(
            &mut receipt,
            Some("building"),
            &refs,
            &binding,
            &observations,
        );
        assert_eq!(receipt["subject"], "building");
        assert_eq!(receipt["subject_reference_count"], 13);
        assert_eq!(receipt["subject_reference_resolved_count"], 13);
        assert_eq!(receipt["subject_reference_integrity_verified"], true);
        assert_eq!(receipt["subject_reference_coverage"], "complete");
        assert_eq!(receipt["subject_interpretation_verified"], false);
        assert_eq!(receipt["ready_for_progressive_floor_stages"], false);
        refs.push(json!({"kind":"cad_region","receipt_id":999,"row_index":1}));
        crate::architectural_intent::classify_schedule_subject(
            &mut receipt,
            Some("building"),
            &refs,
            &binding,
            &observations,
        );
        assert_eq!(receipt["subject"], "building");
        assert_eq!(receipt["subject_reference_invalid_count"], 1);
        assert_eq!(receipt["subject_reference_resolved_count"], 13);
        assert_eq!(receipt["subject_reference_coverage"], "partial");
        assert_eq!(receipt["subject_reference_integrity_verified"], false);
        assert_eq!(receipt["ready_for_progressive_floor_stages"], false);
        assert_eq!(digest_file(&drawing, SOURCE_LIMIT).unwrap(), source);
        println!("actual source rows old {} vs adaptive {}; continuation {}; 13/13 real subject refs; partial retains valid evidence; proof {}",small.len(),large.len(),continuation["returned"],root.display());
    }
    #[test]
    #[ignore = "actual generic native nested DWG axis candidates through local MCP; no model"]
    fn actual_mcp_axis_candidates_from_nested_dwg() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_AXIS_TEST_DWG").unwrap());
        let source = digest_file(&drawing, SOURCE_LIMIT).unwrap();
        let pin = digest_file(&native, 256 * 1024 * 1024).unwrap();
        let root = std::env::temp_dir().join(format!(
            "tomoai-mcp-axis-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session =
            CadRegionSession::new(&drawing, &source, &native, &pin, &root, None).unwrap();
        session.project("overview", None).unwrap();
        let mut mcp = crate::mcp::LocalAgentMcp::with_local_cad_region(session);
        let req = |mcp: &mut crate::mcp::LocalAgentMcp, id, method: &str, params: Value| -> Value {
            let frame = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
            let bytes = mcp
                .exchange(
                    &serde_json::to_vec(&frame).unwrap(),
                    std::time::Instant::now() + std::time::Duration::from_secs(120),
                )
                .unwrap()
                .unwrap();
            serde_json::from_slice(&bytes).unwrap()
        };
        assert!(req(&mut mcp,1,"initialize",json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"generic-axis","version":"1"}}))["result"].is_object());
        mcp.exchange(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            std::time::Instant::now() + std::time::Duration::from_secs(120),
        )
        .unwrap();
        let listed = req(&mut mcp, 2, "tools/list", json!({}));
        assert!(listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == TOOL
                && r["inputSchema"]["properties"]["kind"]["enum"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("compare_axis_candidates"))));
        let query = |mcp: &mut crate::mcp::LocalAgentMcp, id, args: Value| -> Value {
            let r = req(mcp, id, "tools/call", json!({"name":TOOL,"arguments":args}));
            assert_eq!(r["result"]["isError"], false, "{r}");
            r["result"]["structuredContent"].clone()
        };
        let a = query(
            &mut mcp,
            3,
            json!({"kind":"source_curves","region_xy":[90,90,120,120],"root_handle_hex":"c8","limit":32}),
        );
        let b = query(
            &mut mcp,
            4,
            json!({"kind":"source_curves","region_xy":[590,390,620,420],"root_handle_hex":"c9","limit":32}),
        );
        assert_eq!(a["source_sha256"], source);
        assert_eq!(b["source_sha256"], source);
        for (obs, root_handle) in [(&a, "c8"), (&b, "c9")] {
            let rows = obs["rows"].as_array().unwrap();
            assert_eq!(rows.len(), 4);
            assert!(rows
                .iter()
                .all(|r| r["source_handle_path_hex"][0] == root_handle
                    && r["source_handle_path_hex"].as_array().unwrap().len() == 2
                    && r["insert_factors"].as_array().unwrap().len() == 1));
        }
        let files = std::fs::read_dir(&root).unwrap().count();
        let r = query(
            &mut mcp,
            5,
            json!({"kind":"compare_axis_candidates","first_receipt_id":3,"second_receipt_id":4}),
        );
        assert_eq!(r["source_sha256"], source);
        assert_eq!(r["source_receipt_ids"], json!([3, 4]));
        assert_eq!(
            r["source_observation_sha256"],
            json!([
                crate::agent_loop::hash(&serde_json::to_vec(&a).unwrap()),
                crate::agent_loop::hash(&serde_json::to_vec(&b).unwrap())
            ])
        );
        assert_eq!(r["state"], "one_full_returned_pattern_candidate");
        assert_eq!(r["best_matched_landmarks"], 4);
        assert_eq!(r["automatic_selection"], false);
        assert_eq!(r["measurement_verified"], false);
        assert_eq!(r["drafting_allowed_without_candidate"], true);
        let candidate = &r["candidates"][0];
        for (name, obs) in [
            ("first_anchor", &a),
            ("first_direction_landmark", &a),
            ("second_anchor", &b),
            ("second_direction_landmark", &b),
        ] {
            let i = candidate[name]["row_index"].as_u64().unwrap() as usize;
            assert_eq!(
                candidate[name]["source_handle_path_hex"],
                obs["rows"][i - 1]["source_handle_path_hex"]
            );
        }
        let unknown = query(
            &mut mcp,
            6,
            json!({"kind":"compare_axis_candidates","first_receipt_id":3,"second_receipt_id":999}),
        );
        assert_eq!(
            unknown["state"],
            "same_run_distinct_source_curve_receipts_required"
        );
        assert_eq!(unknown["drafting_allowed_without_candidate"], true);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), files); // no new native query/render receipt
        assert_eq!(digest_file(&drawing, SOURCE_LIMIT).unwrap(), source);
        publish(&root.join("axis-mcp-result.json"), &r).unwrap();
        println!(
            "actual nested MCP axis candidates 4/4, no extra native query, source unchanged: {}",
            root.display()
        );
    }
}

#[cfg(test)]
mod large_source_capacity_tests {
    use super::*;
    #[test]
    #[ignore = "actual >8 MiB generic DWG and pinned native source carrier"]
    fn actual_large_dwg_overview_and_two_source_pages() {
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_LARGE_DWG_SOURCE").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_LARGE_CAD_NATIVE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_LARGE_DWG_OUT").unwrap());
        let source_pin = std::env::var("TOMOAI_LARGE_DWG_SHA256").unwrap();
        let native_pin = std::env::var("TOMOAI_LARGE_CAD_NATIVE_SHA256").unwrap();
        let bytes = fs::metadata(&drawing).unwrap().len();
        assert!(bytes > 8 * 1024 * 1024);
        assert!(digest_file(&drawing, 8 * 1024 * 1024).is_err());
        assert_eq!(
            crate::local_cad_source::digest_local_drawing_source(&drawing, SOURCE_LIMIT).unwrap(),
            source_pin
        );
        let mut session =
            CadRegionSession::new(&drawing, &source_pin, &native, &native_pin, &out, None).unwrap();
        session.set_context_page_budget(1024 * 1024);
        let (_, overview_pin, overview) = session.project("overview", None).unwrap();
        let region = overview["region_xy"].clone();
        let a = session
            .query_for_receipt(
                Some(1),
                &json!({"kind":"source_curves","region_xy":region,"offset":0,"limit":64}),
            )
            .unwrap();
        assert_eq!(a["returned"], 64);
        assert_eq!(a["next_offset"], 64);
        let b=session.query_for_receipt(Some(2),&json!({"kind":"source_curves","region_xy":region,"offset":a["next_offset"],"limit":64})).unwrap();
        assert_eq!(b["returned"], 64);
        assert_eq!(b["next_offset"], 128);
        assert_eq!(a["source_sha256"], source_pin);
        assert_eq!(b["source_sha256"], source_pin);
        let paths = |v: &Value| {
            v["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["source_handle_path_hex"].to_string())
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(paths(&a).len(), 64);
        assert_eq!(paths(&b).len(), 64);
        assert!(paths(&a).is_disjoint(&paths(&b)));
        assert_eq!(a["region_candidate_rows"], b["region_candidate_rows"]);
        assert!(a["region_candidate_rows"].as_u64().unwrap() >= 128);
        session.recheck().unwrap();
        publish(&out.join("large-source-proof.json"),&json!({"source_bytes":bytes,"source_sha256":source_pin,"native_sha256":native_pin,
            "overview_sha256":overview_pin,"source_candidate_rows":a["region_candidate_rows"],"pages":[a,b],"source_unchanged":true,"provider_calls":0,"geometry_written":false})).unwrap();
    }
}
