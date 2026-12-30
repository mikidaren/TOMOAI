//! Read-only bridge to TOMO3D's source-traced building evidence API.
//! Candidate indices belong to the native report, not guessed sheet IDs.
use crate::{
    dxf_prepared_pages::PreparedDxfPages,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    fs,
    io::Read,
    path::Path,
    sync::Arc,
    time::Duration,
};

const REPORT_CAP: u64 = 512 * 1024 * 1024;
const PAGE_SIZE: u64 = 256;

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn array<'a>(v: &'a Value, k: &str) -> Result<&'a Vec<Value>> {
    v[k].as_array()
        .ok_or_else(|| bad("native building evidence array"))
}
fn num(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64()
        .ok_or_else(|| bad("native building evidence index"))
}
fn locator_page(v: &Value, count: u64) -> Result<()> {
    let i = num(v, "locator_index")?;
    if i >= count || num(v, "locator_page")? != i / PAGE_SIZE {
        return Err(bad("native locator page index differs"));
    }
    Ok(())
}
fn geometry_page(v: &Value, records: u64, curves: u64) -> Result<()> {
    let r = num(v, "record_index")?;
    let c = num(v, "curve_index")?;
    if r >= records
        || c >= curves
        || num(v, "record_page")? != r / PAGE_SIZE
        || num(v, "curve_page")? != c / PAGE_SIZE
    {
        return Err(bad("native geometry page index differs"));
    }
    Ok(())
}
fn validate(
    v: &Value,
    source_sha: &str,
    records: u64,
    curves: u64,
    locators: u64,
    scale: f64,
    attributed: bool,
) -> Result<()> {
    let r = &v["report"];
    if v["inspection_only"] != true
        || v["source"]["source_sha256"] != source_sha
        || v["source_occurrence_geometry"] != attributed
        || r["schema"] != "tomo.dxf-building-evidence/1"
        || r["measurement_verified"] != false
        || r["construction_approved"] != false
        || r["source_record_count"] != records
        || r["source_curve_count"] != curves
        || r["source_locator_count"] != locators
        || r["page_size"] != PAGE_SIZE
        || r["metres_per_source_unit"].as_f64() != Some(scale)
    {
        return Err(bad(
            "native building evidence source/units/coverage differs",
        ));
    }
    let lines = array(r, "lines")?;
    let line_pages = array(r, "line_pages")?;
    let labels = array(r, "labels")?;
    let label_pages = array(r, "label_pages")?;
    array(r, "windows")?;
    array(r, "stairs")?;
    array(&r["axis_grid"], "families")?;
    array(&r["axis_grid"], "registrations")?;
    if lines.len() != line_pages.len() || labels.len() != label_pages.len() {
        return Err(bad("native evidence page alignment differs"));
    }
    for (l, p) in lines.iter().zip(line_pages) {
        geometry_page(p, records, curves)?;
        if num(l, "ordinal")? != num(p, "record_index")? + 1 {
            return Err(bad("native line source ordinal differs"));
        }
    }
    for p in label_pages {
        locator_page(p, locators)?;
    }
    for c in array(r, "circles")? {
        geometry_page(&c["page"], records, curves)?;
    }
    for d in array(r, "dimensions")? {
        locator_page(&d["page"], locators)?;
    }
    Ok(())
}
// Read and hash the same bounded bytes. Parsing File directly used serde_json's
// byte-at-a-time IoRead path and also required a second uncorrelated file read.
fn read_report(path: &Path, expected_sha: Option<&str>) -> Result<(String, Value, usize)> {
    if !path.is_absolute() {
        return Err(bad("native evidence path must be absolute"));
    }
    let file = fs::File::open(path).map_err(|_| bad("native building evidence open"))?;
    let meta = file
        .metadata()
        .map_err(|_| bad("native building evidence metadata"))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > REPORT_CAP {
        return Err(bad("native building evidence size/type"));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(REPORT_CAP + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad("native building evidence read"))?;
    if bytes.len() as u64 != meta.len() {
        return Err(bad("native building evidence size changed"));
    }
    let sha: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if expected_sha.is_some_and(|expected| expected != sha) {
        return Err(Fault::new(
            ErrorCode::Stale,
            "native building evidence digest differs",
        ));
    }
    let envelope =
        serde_json::from_slice(&bytes).map_err(|_| bad("native building evidence JSON"))?;
    Ok((sha, envelope, bytes.len()))
}

// A reconstruction owns its immutable, digest-verified snapshots. No reuse
// across requests, and at most 128 MiB of original sidecar bytes (two entries).
// The parsed values are shared, not deep-cloned for each floor.
const CACHE_BYTES: usize = 128 * 1024 * 1024;
type CachedReport = (Value, Arc<Value>, usize);
thread_local! {
    static CASE_REPORTS: RefCell<Option<Vec<CachedReport>>> = const { RefCell::new(None) };
}
pub(crate) struct CaseReportScope(Option<Vec<CachedReport>>);
impl Drop for CaseReportScope {
    fn drop(&mut self) {
        CASE_REPORTS.with(|cache| {
            cache.replace(self.0.take());
        });
    }
}
pub(crate) fn begin_case_report_scope() -> CaseReportScope {
    CaseReportScope(CASE_REPORTS.with(|cache| cache.replace(Some(Vec::new()))))
}
fn cached_report(pin: &Value) -> Option<Arc<Value>> {
    CASE_REPORTS.with(|cache| {
        cache
            .borrow()
            .as_ref()?
            .iter()
            .find(|(p, _, _)| p == pin)
            .map(|(_, report, _)| Arc::clone(report))
    })
}
fn remember_report(pin: &Value, report: Arc<Value>, bytes: usize) {
    if bytes > CACHE_BYTES {
        return;
    }
    CASE_REPORTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let Some(entries) = cache.as_mut() else {
            return;
        };
        entries.retain(|(p, _, _)| p != pin);
        while entries.len() >= 2
            || entries.iter().map(|(_, _, n)| *n).sum::<usize>() + bytes > CACHE_BYTES
        {
            entries.remove(0);
        }
        entries.push((pin.clone(), report, bytes));
    });
}
/// Caller already verified and fully traversed same prepared source pages.
pub(crate) fn collect(
    source: &Path,
    source_sha: &str,
    native: &Path,
    native_sha: &str,
    units: Option<&str>,
    prepared: &PreparedDxfPages,
    out: &Path,
    timeout: Duration,
) -> Result<(Value, Arc<Value>)> {
    let path = out.join("native-building-evidence.json");
    if path.exists()
        || prepared.pin.native_sha256 != native_sha
        || crate::reference_runner::digest_file(native, 1024 * 1024 * 1024)? != native_sha
    {
        return Err(bad(
            "fresh evidence output and original native carrier required",
        ));
    }
    let attributed = prepared.index["source_occurrence_geometry"]
        .as_bool()
        .ok_or_else(|| bad("prepared occurrence geometry setting"))?;
    if prepared.index["page_limit"] != PAGE_SIZE {
        return Err(bad("prepared page limit differs"));
    }
    let mut args: Vec<OsString> = vec![
        "kernel".into(),
        "dxf-building-evidence".into(),
        source.as_os_str().into(),
        "--out".into(),
        path.as_os_str().into(),
        "--units".into(),
        units.unwrap_or("declared").into(),
        "--tolerance-mm".into(),
        "5".into(),
        "--page-size".into(),
        "256".into(),
        "--expect-source-sha256".into(),
        source_sha.into(),
    ];
    if attributed {
        args.push("--include-ordinary-attributed".into());
    }
    let refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let raw = crate::agent_cad_binding::native_stdout_with_timeout(
        native,
        out,
        &refs,
        1024 * 1024,
        timeout,
    )?;
    let header = crate::request::strict_json_bounded(&raw, 1024 * 1024)
        .map_err(|_| bad("native building evidence command receipt"))?;
    if header["inspection_only"] != true || header["source"]["source_sha256"] != source_sha {
        return Err(bad("native building evidence command identity"));
    }
    let (sha, mut envelope, report_bytes) = read_report(&path, None)?;
    let idx = &prepared.index;
    let records = num(idx, "source_record_count")?;
    let curves = num(idx, "curve_count")?;
    let locators = num(idx, "label_count")?;
    let scale = idx["metres_per_source_unit"]
        .as_f64()
        .ok_or_else(|| bad("source scale"))?;
    validate(
        &envelope, source_sha, records, curves, locators, scale, attributed,
    )?;
    let report = envelope["report"].take();
    let counts = json!({"windows":array(&report,"windows")?.len(),"stairs":array(&report,"stairs")?.len(),
        "axis_families":array(&report["axis_grid"],"families")?.len()});
    if header["window_count"] != counts["windows"]
        || header["stair_count"] != counts["stairs"]
        || header["axis_family_count"] != counts["axis_families"]
    {
        return Err(bad("native building evidence command counts differ"));
    }
    let pin = json!({"state":"verified_native_source_candidates","source_sha256":source_sha,
        "native_sha256":native_sha,"prepared_page_index_sha256":prepared.pin.index_sha256,
        "report_path":path,"report_sha256":sha,"counts":counts,
        "geometry_complete":report["geometry_complete"],"measurement_verified":false,
        "construction_approved":false,"source_record_count":records,"source_curve_count":curves,
        "source_locator_count":locators,"metres_per_source_unit":scale,"source_occurrence_geometry":attributed});
    let report = Arc::new(report);
    remember_report(&pin, Arc::clone(&report), report_bytes);
    Ok((pin, report))
}
/// Consumers receive actual native candidate witnesses only after the pinned
/// inventory and its sidecar agree. A legacy/unavailable report is not evidence
/// that the drawing had no windows, stairs or axes.
pub(crate) fn load_from_inventory(inventory: &Value) -> Result<Option<Arc<Value>>> {
    let p = &inventory["native_building_evidence"];
    if p["state"] != "verified_native_source_candidates" {
        return Ok(None);
    }
    if p["source_sha256"] != inventory["source_sha256"]
        || p["native_sha256"] != inventory["native_sha256"]
        || p["prepared_page_index_sha256"] != inventory["prepared_pages"]["index_sha256"]
        || p["source_record_count"] != inventory["source_record_count"]
        || p["source_curve_count"] != inventory["native_curve_count"]
        || p["source_locator_count"] != array(&inventory["native_label_evidence"], "labels")?.len()
        || p["metres_per_source_unit"] != inventory["units"]["metres_per_source_unit"]
    {
        return Err(bad("native evidence inventory binding differs"));
    }
    let path = Path::new(
        p["report_path"]
            .as_str()
            .ok_or_else(|| bad("native evidence path"))?,
    );
    let sha = p["report_sha256"]
        .as_str()
        .ok_or_else(|| bad("native evidence digest"))?;
    if let Some(report) = cached_report(p) {
        return Ok(Some(report));
    }
    let (_, mut envelope, report_bytes) = read_report(path, Some(sha))?;
    validate(
        &envelope,
        p["source_sha256"]
            .as_str()
            .ok_or_else(|| bad("native evidence source"))?,
        num(p, "source_record_count")?,
        num(p, "source_curve_count")?,
        num(p, "source_locator_count")?,
        p["metres_per_source_unit"]
            .as_f64()
            .ok_or_else(|| bad("native evidence scale"))?,
        p["source_occurrence_geometry"]
            .as_bool()
            .ok_or_else(|| bad("native evidence occurrence geometry setting"))?,
    )?;
    let report = Arc::new(envelope["report"].take());
    remember_report(p, Arc::clone(&report), report_bytes);
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    #[test]
    fn immutable_reports_are_shared_only_with_exact_pin_and_case_scope() {
        let pin = json!({"report_sha256":"first","report_path":"one"});
        let other = json!({"report_sha256":"second","report_path":"one"});
        let value = Arc::new(json!({"windows":[]}));
        assert!(cached_report(&pin).is_none());
        {
            let _scope = begin_case_report_scope();
            remember_report(&pin, Arc::clone(&value), 100);
            assert!(Arc::ptr_eq(&value, &cached_report(&pin).unwrap()));
            assert!(cached_report(&other).is_none());
            {
                let _nested = begin_case_report_scope();
                assert!(cached_report(&pin).is_none());
            }
            assert!(Arc::ptr_eq(&value, &cached_report(&pin).unwrap()));
        }
        assert!(cached_report(&pin).is_none());
    }
    #[test]
    #[ignore = "actual independently authored native DXF and pinned CLI"]
    fn actual_native_building_evidence_consumers() {
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_NATIVE_BUILDING_DXF").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let native_sha = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_NATIVE_BUILDING_OUT").unwrap());
        fs::create_dir(&out).unwrap();
        let source_sha = crate::local_cad_source::digest_local_drawing_source(
            &drawing,
            crate::local_cad_source::MAX_LOCAL_DXF_PAGED_SOURCE_BYTES,
        )
        .unwrap();
        let prepared = crate::dxf_prepared_pages::prepare_local_dxf_source_pages(
            &drawing,
            &source_sha,
            &native,
            &native_sha,
            Some("mm"),
            &out.join("pages"),
        )
        .unwrap();
        let request = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"architectural",
            "drawing":drawing,"source_sha256":source_sha,"native":native,"native_sha256":native_sha,
            "out":out.join("inventory"),"unit_assumption":"mm","prepared_pages":prepared["prepared"],
            "time_budget_seconds":120,"build_topology":false,"retain_all_actual_segments":false});
        let inventory = crate::dxf_semantic_inventory::run_inventory_request(
            &serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        let report = load_from_inventory(&inventory)
            .unwrap()
            .expect("actual native candidate report");
        eprintln!(
            "actual native windows {}, stairs {}, axis families {}",
            report["windows"].as_array().unwrap().len(),
            report["stairs"].as_array().unwrap().len(),
            report["axis_grid"]["families"].as_array().unwrap().len()
        );
        assert!(!report["windows"].as_array().unwrap().is_empty());
        assert!(!report["stairs"].as_array().unwrap().is_empty());
        assert!(!report["axis_grid"]["families"]
            .as_array()
            .unwrap()
            .is_empty());
        let openings = crate::dxf_semantic_inventory::source_opening_candidates(
            &inventory,
            [-3., -2., 5., 3.],
            0.005,
        );
        assert!(openings["accepted_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["actual_filling_footprint_evidence"]
                ["actual_native_parallel_window_evidence"]
                .is_object()));
        fs::write(
            out.join("actual-openings.json"),
            serde_json::to_vec(&openings).unwrap(),
        )
        .unwrap();
    }
}
