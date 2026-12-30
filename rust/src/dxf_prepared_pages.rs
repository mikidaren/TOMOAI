//! Native one-pass DXF local page inventory. No independent DXF parser.
use crate::{
    local_cad_source::{digest_local_drawing_source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};
const CAP: usize = 8 * 1024 * 1024;
// Local executable digest only (64 KiB streaming); source page and provider budgets are unchanged.
const MAX_SOURCE_CARRIER_BYTES: u64 = 1024 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedDxfPagePin {
    pub root: PathBuf,
    pub index_sha256: String,
    pub native_sha256: String,
}
pub(crate) struct PreparedDxfPages {
    pub(crate) pin: PreparedDxfPagePin,
    pub(crate) index: Value,
}
// Case-local snapshots use exact source/native/index pins, with cheap file
// metadata changes forcing a fresh verification. Individual page reads retain
// the original content-hash check; no pages are cached here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FileStamp(u64, SystemTime);
impl FileStamp {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let m = fs::metadata(path).ok()?;
        Some(Self(m.len(), m.modified().ok()?))
    }
}
#[derive(Clone, Eq, PartialEq)]
struct PreparedKey {
    pin: PreparedDxfPagePin,
    source: PathBuf,
    source_sha: String,
    native: PathBuf,
    native_sha: String,
    units: Option<String>,
}
impl PreparedKey {
    fn stamps(&self) -> Option<[FileStamp; 3]> {
        Some([
            FileStamp::read(&self.source)?,
            FileStamp::read(&self.native)?,
            FileStamp::read(&self.pin.root.join("index.json"))?,
        ])
    }
}
type CachedPrepared = (PreparedKey, [FileStamp; 3], Arc<PreparedDxfPages>);
thread_local! {
    static CASE_PREPARED: RefCell<Option<Vec<CachedPrepared>>> = const { RefCell::new(None) };
}
pub(crate) struct CasePreparedScope(Option<Vec<CachedPrepared>>);
impl Drop for CasePreparedScope {
    fn drop(&mut self) {
        CASE_PREPARED.with(|cache| {
            cache.replace(self.0.take());
        });
    }
}
pub(crate) fn begin_case_prepared_scope() -> CasePreparedScope {
    CasePreparedScope(CASE_PREPARED.with(|cache| cache.replace(Some(Vec::new()))))
}
fn check_inputs(source: &Path, sha: &str, native: &Path, native_sha: &str) -> Result<()> {
    if digest_local_drawing_source(source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)? != sha
        || crate::reference_runner::digest_file(native, MAX_SOURCE_CARRIER_BYTES)? != native_sha
    {
        return Err(Fault::new(
            ErrorCode::Stale,
            "DXF source or carrier changed",
        ));
    }
    Ok(())
}
fn pinned_file(root: &Path, relative: &str, expected: &str, bytes: Option<u64>) -> Result<Vec<u8>> {
    let path = fs::canonicalize(root.join(relative)).map_err(|_| bad("prepared page missing"))?;
    if !path.starts_with(root) {
        return Err(bad("prepared page outside owner root"));
    }
    let size = fs::metadata(&path)
        .map_err(|_| bad("prepared page metadata"))?
        .len();
    if size > CAP as u64 || bytes.is_some_and(|b| b != size) {
        return Err(bad("prepared page size differs"));
    }
    let raw = fs::read(path).map_err(|_| bad("prepared page read"))?;
    if crate::agent_loop::hash(&raw) != expected {
        return Err(Fault::new(ErrorCode::Stale, "prepared page hash differs"));
    }
    Ok(raw)
}
impl PreparedDxfPages {
    pub(crate) fn load(
        pin: PreparedDxfPagePin,
        source: &Path,
        sha: &str,
        native: &Path,
        native_sha: &str,
        units: Option<&str>,
    ) -> Result<Arc<Self>> {
        let key = PreparedKey {
            pin: pin.clone(),
            source: source.to_owned(),
            source_sha: sha.to_owned(),
            native: native.to_owned(),
            native_sha: native_sha.to_owned(),
            units: units.map(str::to_owned),
        };
        let stamps = key.stamps();
        if let Some(hit) = CASE_PREPARED.with(|cache| {
            cache
                .borrow()
                .as_ref()?
                .iter()
                .find(|(k, m, _)| k == &key && Some(m) == stamps.as_ref())
                .map(|(_, _, v)| Arc::clone(v))
        }) {
            return Ok(hit);
        }
        check_inputs(source, sha, native, native_sha)?;
        if pin.native_sha256 != native_sha {
            return Err(bad("prepared native carrier pin differs"));
        }
        let root =
            fs::canonicalize(&pin.root).map_err(|_| bad("prepared page owner root missing"))?;
        let index_path = fs::canonicalize(root.join("index.json"))
            .map_err(|_| bad("prepared page index missing"))?;
        if !index_path.starts_with(&root) {
            return Err(bad("prepared page index outside owner root"));
        }
        let index =
            crate::reference_runner::read_source_index_json(&index_path, &pin.index_sha256)?;
        if index["schema"] != "tomo.dxf-source-pages/1"
            || index["source_sha256"] != sha
            || index["source_bytes"]
                != fs::metadata(source)
                    .map_err(|_| bad("source metadata"))?
                    .len()
        {
            return Err(bad("prepared page index source differs"));
        }
        let expected_units = match units.unwrap_or("declared") {
            "mm" => Some("Millimeters"),
            "cm" => Some("Centimeters"),
            "m" => Some("Meters"),
            "in" => Some("Inches"),
            "ft" => Some("Feet"),
            "declared" => None,
            _ => return Err(bad("prepared source unit")),
        };
        if expected_units.is_some_and(|u| index["resolved_units"] != u) {
            return Err(bad("prepared source units differ"));
        }
        let prepared = Arc::new(Self {
            pin: PreparedDxfPagePin {
                root,
                index_sha256: pin.index_sha256,
                native_sha256: pin.native_sha256,
            },
            index,
        });
        if let Some(stamps) = stamps.filter(|m| Some(m) == key.stamps().as_ref()) {
            CASE_PREPARED.with(|cache| {
                let mut cache = cache.borrow_mut();
                if let Some(entries) = cache.as_mut() {
                    entries.retain(|(k, _, _)| k != &key);
                    if entries.len() >= 2 {
                        entries.remove(0);
                    }
                    entries.push((key, stamps, Arc::clone(&prepared)));
                }
            });
        }
        Ok(prepared)
    }
    fn page(&self, row: &Value) -> Result<Value> {
        let raw = pinned_file(
            &self.pin.root,
            row["relative_path"]
                .as_str()
                .ok_or_else(|| bad("prepared page leaf"))?,
            row["sha256"]
                .as_str()
                .ok_or_else(|| bad("prepared page pin"))?,
            row["bytes"].as_u64(),
        )?;
        crate::request::strict_json_bounded(&raw, CAP).map_err(|_| bad("prepared page JSON"))
    }
    pub(crate) fn geometry_pages(
        &self,
    ) -> Result<impl Iterator<Item = Result<(Value, Value)>> + '_> {
        let rows = self.index["geometry_pages"]
            .as_array()
            .ok_or_else(|| bad("prepared geometry page index"))?;
        Ok(rows
            .iter()
            .map(move |row| self.page(row).map(|p| (row.clone(), p))))
    }
    pub(crate) fn label_pages(&self) -> Result<impl Iterator<Item = Result<(Value, Value)>> + '_> {
        let rows = self.index["label_pages"]
            .as_array()
            .ok_or_else(|| bad("prepared label page index"))?;
        Ok(rows
            .iter()
            .map(move |row| self.page(row).map(|p| (row.clone(), p))))
    }
}
/// Explicit local native preparation, one parse + stable disk page index.
pub fn prepare_local_dxf_source_pages(
    source: &Path,
    sha: &str,
    native: &Path,
    native_sha: &str,
    units: Option<&str>,
    out: &Path,
) -> Result<Value> {
    check_inputs(source, sha, native, native_sha)?;
    if !out.is_absolute() || out.exists() || !native.is_absolute() {
        return Err(bad(
            "fresh prepared page directory and pinned carrier required",
        ));
    }
    let cwd = out.parent().ok_or_else(|| bad("prepared page parent"))?;
    let args: Vec<OsString> = vec![
        "kernel".into(),
        "dxf-prepare-source-pages".into(),
        source.as_os_str().into(),
        "--out".into(),
        out.as_os_str().into(),
        "--units".into(),
        units.unwrap_or("declared").into(),
        "--limit".into(),
        "256".into(),
        "--expect-source-sha256".into(),
        sha.into(),
    ];
    let refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let raw = crate::agent_cad_binding::native_stdout_with_timeout(
        native,
        cwd,
        &refs,
        CAP,
        std::time::Duration::from_secs(600),
    )?;
    let v = crate::request::strict_json_bounded(&raw, CAP)
        .map_err(|_| bad("native prepared pages result JSON"))?;
    if v["schema"] != "tomo.dxf-source-pages-result/1"
        || v["source_sha256"] != sha
        || v["index"] != "index.json"
    {
        return Err(bad("native prepared page receipt differs"));
    }
    let pin = PreparedDxfPagePin {
        root: out.to_owned(),
        index_sha256: v["index_sha256"]
            .as_str()
            .ok_or_else(|| bad("prepared index pin"))?
            .into(),
        native_sha256: native_sha.into(),
    };
    let prepared = PreparedDxfPages::load(pin, source, sha, native, native_sha, units)?;
    Ok(
        json!({"schema":"tomoai.dxf-prepared-source-pages/1","native_sha256":native_sha,"source_sha256":sha,"prepared":prepared.pin,"native_result_sha256":crate::agent_loop::hash(&raw),"index":prepared.index,"source_unchanged":true,"provider_calls":0,"geometry_written":false}),
    )
}
