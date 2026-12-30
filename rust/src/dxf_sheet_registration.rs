//! Per-sheet cross-file nominal axis registration from immutable native-derived
//! inventories. Missing axis labels stay missing; no whole-sheet mirroring guess.
use crate::{
    dxf_prepared_pages::{FileStamp, PreparedDxfPagePin, PreparedDxfPages},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryPin {
    pub source_id: String,
    pub drawing: PathBuf,
    pub source_sha256: String,
    pub inventory: PathBuf,
    pub inventory_sha256: String,
    pub unit_assumption: Option<String>,
    /// Allow independently pinned cached drawings from different native carrier versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_native: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_native_sha256: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    reference_source_id: String,
    reference_scope_id: Option<String>,
    #[serde(default)]
    allow_local_nominal_reference: bool,
    #[serde(default)]
    reference_hypotheses: Vec<String>,
    #[serde(default)]
    owner_compatible_hypotheses: Vec<String>,
    sources: Vec<InventoryPin>,
    axis_match_tolerance_mm: f64,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
const INVENTORY_FILE_CAP: u64 = 512 * 1024 * 1024;
// Parsed JSON is much larger than the source bytes. Estimate retained heap
// conservatively, rather than treating the 214 MiB file as a 214 MiB cache.
// An oversized inventory still works, just without retention.
const CASE_INVENTORY_HEAP_BUDGET: usize = 1536 * 1024 * 1024;
fn estimated_json_heap(v: &Value) -> usize {
    match v {
        Value::String(s) => s.capacity(),
        Value::Array(a) => a
            .capacity()
            .saturating_mul(std::mem::size_of::<Value>())
            .saturating_add(
                a.iter()
                    .map(estimated_json_heap)
                    .fold(0usize, usize::saturating_add),
            ),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| {
                // Conservatively charge two complete key/value slots and tree
                // overhead per occupied entry, plus separately allocated strings.
                (2 * std::mem::size_of::<(String, Value)>() + 2 * std::mem::size_of::<usize>())
                    .saturating_add(k.capacity())
                    .saturating_add(estimated_json_heap(v))
            })
            .fold(0usize, usize::saturating_add),
        _ => 0,
    }
}
#[derive(Clone, Eq, PartialEq)]
struct InventoryCacheKey {
    pin: InventoryPin,
    native: PathBuf,
    native_sha: String,
}
impl InventoryCacheKey {
    fn new(p: &InventoryPin, native: &Path, native_sha: &str) -> Result<Self> {
        let (native, native_sha) = match (&p.source_native, &p.source_native_sha256) {
            (Some(path), Some(pin)) => (path.as_path(), pin.as_str()),
            (None, None) => (native, native_sha),
            _ => return Err(bad("source native carrier path and pin must be paired")),
        };
        Ok(Self {
            pin: p.clone(),
            native: native.to_owned(),
            native_sha: native_sha.to_owned(),
        })
    }
    fn stamps(&self, index: &Path) -> Option<[FileStamp; 4]> {
        Some([
            FileStamp::read(&self.pin.inventory)?,
            FileStamp::read(&self.pin.drawing)?,
            FileStamp::read(&self.native)?,
            FileStamp::read(index)?,
        ])
    }
}
// Only the unplaced 2D source extraction is reusable. Candidate selection
// and all per-level IDs, datums, joins, support trimming and native geometry
// still run afresh in the caller.
const CASE_SCOPE_CANDIDATE_HEAP_BUDGET: usize = 32 * 1024 * 1024;
#[derive(Clone, PartialEq)]
struct ScopeGeometryKey {
    scope_id: String,
    bounds: [u64; 4],
    tolerance: u64,
}
type ScopeGeometry = (ScopeGeometryKey, Arc<Value>, usize);
// A weak owner binds cached openings to the exact verified parsed inventory
// without extending that inventory's bounded retention lifetime.
type ScopeOpenings = (Weak<Value>, ScopeGeometryKey, Arc<Value>, usize);
struct CachedInventory {
    key: InventoryCacheKey,
    index: PathBuf,
    stamps: [FileStamp; 4],
    value: Arc<Value>,
    estimated_heap: usize,
    scoped_geometry: Vec<ScopeGeometry>,
}
// A provenance-only source may be needed in a draft's receipt even when
// no geometry scope from it was selected. Retain the tiny verified identity
// in the same case scope independently of eviction of its parsed inventory.
struct VerifiedInventoryIdentity {
    key: InventoryCacheKey,
    index: PathBuf,
    stamps: [FileStamp; 4],
}
#[derive(Default)]
struct CaseInventories {
    parsed: Vec<CachedInventory>,
    verified: Vec<VerifiedInventoryIdentity>,
    metadata: Vec<(PathBuf, String, FileStamp, Arc<Value>, usize)>,
    openings: Vec<ScopeOpenings>,
}
thread_local! {
    static CASE_INVENTORIES: RefCell<Option<CaseInventories>> = const { RefCell::new(None) };
}
pub(crate) struct CaseInventoryScope(Option<CaseInventories>);
impl Drop for CaseInventoryScope {
    fn drop(&mut self) {
        CASE_INVENTORIES.with(|cache| {
            cache.replace(self.0.take());
        });
    }
}
pub(crate) fn begin_case_inventory_scope() -> CaseInventoryScope {
    CaseInventoryScope(
        CASE_INVENTORIES.with(|cache| cache.replace(Some(CaseInventories::default()))),
    )
}
// Registration and level receipts are immutable within one case. Read and
// hash the same bytes once, and share the parsed DTO across independent floor
// drafts. Outside the case or after a file stamp changes, verify normally.
pub(crate) fn read_case_metadata(path: &Path, expected: &str) -> Result<Arc<Value>> {
    const FILE_CAP: u64 = 128 * 1024 * 1024;
    const HEAP_CAP: usize = 32 * 1024 * 1024;
    let before = FileStamp::read(path).ok_or_else(|| bad("case source metadata unavailable"))?;
    if let Some(value) = CASE_INVENTORIES.with(|cache| {
        let cache = cache.borrow();
        cache
            .as_ref()?
            .metadata
            .iter()
            .find(|(p, sha, stamp, _, _)| p == path && sha == expected && stamp == &before)
            .map(|(_, _, _, v, _)| Arc::clone(v))
    }) {
        return Ok(value);
    }
    let file = fs::File::open(path).map_err(|_| bad("case source metadata read"))?;
    if !file
        .metadata()
        .map_err(|_| bad("case source metadata stat"))?
        .is_file()
    {
        return Err(bad("case source metadata must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(FILE_CAP + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad("case source metadata read"))?;
    if bytes.is_empty()
        || bytes.len() as u64 > FILE_CAP
        || crate::agent_loop::hash(&bytes) != expected
        || FileStamp::read(path).as_ref() != Some(&before)
    {
        return Err(bad("case source metadata pin differs"));
    }
    let value: Arc<Value> =
        Arc::new(serde_json::from_slice(&bytes).map_err(|_| bad("case source metadata JSON"))?);
    let heap = std::mem::size_of::<Value>().saturating_add(estimated_json_heap(&value));
    if heap <= HEAP_CAP {
        CASE_INVENTORIES.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some(case) = cache.as_mut() {
                case.metadata.retain(|(p, _, _, _, _)| p != path);
                while case.metadata.len() >= 4
                    || case
                        .metadata
                        .iter()
                        .map(|(_, _, _, _, n)| *n)
                        .sum::<usize>()
                        + heap
                        > HEAP_CAP
                {
                    case.metadata.remove(0);
                }
                case.metadata.push((
                    path.to_owned(),
                    expected.to_owned(),
                    before,
                    Arc::clone(&value),
                    heap,
                ));
            }
        });
    }
    Ok(value)
}
fn cached_inventory(key: &InventoryCacheKey) -> Option<Arc<Value>> {
    CASE_INVENTORIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let entries = &mut cache.as_mut()?.parsed;
        let i = entries.iter().position(|e| &e.key == key)?;
        let e = entries.remove(i);
        if key.stamps(&e.index).as_ref() != Some(&e.stamps) {
            return None;
        }
        let value = Arc::clone(&e.value);
        entries.push(e);
        Some(value)
    })
}
fn retain_inventory(entry: CachedInventory) {
    if entry.estimated_heap > CASE_INVENTORY_HEAP_BUDGET {
        return;
    }
    CASE_INVENTORIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let Some(state) = cache.as_mut() else {
            return;
        };
        let entries = &mut state.parsed;
        entries.retain(|e| e.key != entry.key);
        while entries.len() >= 2
            || entries.iter().map(|e| e.estimated_heap).sum::<usize>() + entry.estimated_heap
                > CASE_INVENTORY_HEAP_BUDGET
        {
            entries.remove(0);
        }
        entries.push(entry);
    });
}
pub(crate) fn scoped_component_candidates_cached(
    inventory: &Arc<Value>,
    scope_id: &str,
    bounds: [f64; 4],
    tolerance: f64,
    _transform: &Value,
    _allowed_classes: &[String],
) -> Result<Value> {
    let key = ScopeGeometryKey {
        scope_id: scope_id.to_owned(),
        bounds: bounds.map(f64::to_bits),
        tolerance: tolerance.to_bits(),
    };
    let cached = CASE_INVENTORIES.with(|cache| {
        let cache = cache.borrow();
        let entry = cache
            .as_ref()?
            .parsed
            .iter()
            .find(|e| Arc::ptr_eq(inventory, &e.value))?;
        entry
            .scoped_geometry
            .iter()
            .find(|(k, _, _)| k == &key)
            .map(|(_, v, _)| Arc::clone(v))
    });
    if let Some(v) = cached {
        // The bounded candidate DTO is mutable per floor; never clone the
        // much larger underlying immutable source inventory.
        return Ok(v.as_ref().clone());
    }
    let v =
        crate::dxf_semantic_inventory::scoped_component_candidates(inventory, bounds, tolerance)?;
    let estimated = std::mem::size_of::<Value>().saturating_add(estimated_json_heap(&v));
    if estimated <= CASE_SCOPE_CANDIDATE_HEAP_BUDGET {
        CASE_INVENTORIES.with(|cache| {
            let mut cache = cache.borrow_mut();
            let Some(state) = cache.as_mut() else {
                return;
            };
            let Some(entry) = state
                .parsed
                .iter_mut()
                .find(|e| Arc::ptr_eq(inventory, &e.value))
            else {
                return;
            };
            while entry.scoped_geometry.len() >= 4
                || entry
                    .scoped_geometry
                    .iter()
                    .map(|(_, _, n)| *n)
                    .sum::<usize>()
                    + estimated
                    > CASE_SCOPE_CANDIDATE_HEAP_BUDGET
            {
                entry.scoped_geometry.remove(0);
            }
            entry
                .scoped_geometry
                .push((key, Arc::new(v.clone()), estimated));
        });
    }
    Ok(v)
}
/// Reuse only raw, unplaced source openings. The exact verified inventory Arc
/// owns source bytes, units, native evidence version and sidecar pin; the
/// source scope and tolerance identify this extraction. Role selection, level
/// datums, sill assumptions, mapping, support trims and native writes happen
/// after this call, separately for every draft.
pub(crate) fn scoped_source_openings_cached(
    inventory: &Arc<Value>,
    scope_id: &str,
    bounds: [f64; 4],
    tolerance: f64,
) -> Arc<Value> {
    const HEAP_CAP: usize = 32 * 1024 * 1024;
    let key = ScopeGeometryKey {
        scope_id: scope_id.to_owned(),
        bounds: bounds.map(f64::to_bits),
        tolerance: tolerance.max(1e-8).to_bits(),
    };
    let owner = Arc::downgrade(inventory);
    if let Some(value) = CASE_INVENTORIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let case = cache.as_mut()?;
        case.openings
            .retain(|(owner, _, _, _)| owner.strong_count() > 0);
        let i = case
            .openings
            .iter()
            .position(|(source, k, _, _)| source.ptr_eq(&owner) && k == &key)?;
        let entry = case.openings.remove(i);
        let value = Arc::clone(&entry.2);
        case.openings.push(entry);
        Some(value)
    }) {
        return value;
    }
    let value = Arc::new(crate::dxf_semantic_inventory::source_opening_candidates(
        inventory, bounds, tolerance,
    ));
    // A transient native evidence read fault is not an immutable source result.
    if value.get("native_building_evidence_fault").is_none() {
        let heap = std::mem::size_of::<Value>().saturating_add(estimated_json_heap(&value));
        if heap <= HEAP_CAP {
            CASE_INVENTORIES.with(|cache| {
                let mut cache = cache.borrow_mut();
                let Some(case) = cache.as_mut() else {
                    return;
                };
                if !case.parsed.iter().any(|e| Arc::ptr_eq(inventory, &e.value)) {
                    return;
                }
                while case.openings.len() >= 4
                    || case.openings.iter().map(|(_, _, _, n)| *n).sum::<usize>() + heap > HEAP_CAP
                {
                    case.openings.remove(0);
                }
                case.openings.push((owner, key, Arc::clone(&value), heap));
            });
        }
    }
    value
}
fn remember_verified_identity(key: &InventoryCacheKey, index: &Path, stamps: &[FileStamp; 4]) {
    CASE_INVENTORIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let Some(state) = cache.as_mut() else {
            return;
        };
        let rows = &mut state.verified;
        rows.retain(|v| &v.key != key);
        // A case has two primary drawings and may have validated successors.
        // Bound even the small identity memo; eviction just falls back to full validation.
        if rows.len() >= 4 {
            rows.remove(0);
        }
        rows.push(VerifiedInventoryIdentity {
            key: key.clone(),
            index: index.to_owned(),
            stamps: stamps.clone(),
        });
    });
}
fn verified_inventory_identity(key: &InventoryCacheKey) -> bool {
    CASE_INVENTORIES.with(|cache| {
        let cache = cache.borrow();
        cache.as_ref().is_some_and(|state| {
            state
                .verified
                .iter()
                .any(|v| &v.key == key && key.stamps(&v.index).as_ref() == Some(&v.stamps))
        })
    })
}
pub(crate) fn verified_inventory_receipt(
    p: &InventoryPin,
    native: &Path,
    native_sha: &str,
) -> Result<Value> {
    let key = InventoryCacheKey::new(p, native, native_sha)?;
    if !verified_inventory_identity(&key) {
        // Standalone, changed or unseen source: run the original full pin,
        // identity/coverage and prepared index checks. This provenance-only
        // load must not evict actual selected source geometry.
        load_inventory_impl(p, native, native_sha, false)?;
    }
    Ok(
        json!({"source_id":p.source_id,"source_sha256":p.source_sha256,"inventory_sha256":p.inventory_sha256,"all_native_pages_read":true}),
    )
}
pub(crate) fn load_inventory(
    p: &InventoryPin,
    native: &Path,
    native_sha: &str,
) -> Result<Arc<Value>> {
    load_inventory_impl(p, native, native_sha, true)
}
fn load_inventory_impl(
    p: &InventoryPin,
    native: &Path,
    native_sha: &str,
    retain_parsed: bool,
) -> Result<Arc<Value>> {
    let key = InventoryCacheKey::new(p, native, native_sha)?;
    let native = key.native.as_path();
    let native_sha = key.native_sha.as_str();
    if let Some(v) = cached_inventory(&key) {
        return Ok(v);
    }
    // One bounded file read; the hash is over the bytes actually parsed.
    let file = fs::File::open(&p.inventory).map_err(|_| bad("source semantic inventory read"))?;
    let m = file
        .metadata()
        .map_err(|_| bad("source semantic inventory metadata"))?;
    if !m.is_file() || m.len() == 0 || m.len() > INVENTORY_FILE_CAP {
        return Err(bad("source semantic inventory size/type"));
    }
    let initial_inventory_stamp = FileStamp::read(&p.inventory);
    let mut raw = Vec::with_capacity(m.len() as usize);
    file.take(INVENTORY_FILE_CAP + 1)
        .read_to_end(&mut raw)
        .map_err(|_| bad("source semantic inventory read"))?;
    if raw.len() as u64 != m.len() {
        return Err(bad("source semantic inventory size changed"));
    }
    let actual: String = Sha256::digest(&raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != p.inventory_sha256 {
        return Err(Fault::new(
            ErrorCode::Stale,
            "source semantic inventory pin differs",
        ));
    }
    let v: Value =
        serde_json::from_slice(&raw).map_err(|_| bad("source semantic inventory JSON"))?;
    drop(raw);
    if v["schema"] != "tomoai.dxf-semantic-inventory/1"
        || v["source_id"] != p.source_id
        || v["source_sha256"] != p.source_sha256
        || v["native_sha256"] != native_sha
        || v["all_native_pages_read"] != true
    {
        return Err(bad("source inventory identity or coverage differs"));
    }
    let prepared: PreparedDxfPagePin = serde_json::from_value(v["prepared_pages"].clone())
        .map_err(|_| bad("complete prepared native source evidence required"))?;
    let index_path = prepared.root.join("index.json");
    let stamps = key.stamps(&index_path);
    let index = PreparedDxfPages::load(
        prepared,
        &p.drawing,
        &p.source_sha256,
        native,
        native_sha,
        p.unit_assumption.as_deref(),
    )?;
    if v["source_record_count"] != index.index["source_record_count"]
        || v["native_curve_count"] != index.index["curve_count"]
    {
        return Err(bad(
            "source inventory counts differ from pinned native cache",
        ));
    }
    let v = Arc::new(v);
    if initial_inventory_stamp.is_some()
        && initial_inventory_stamp.as_ref() == stamps.as_ref().map(|m| &m[0])
    {
        if let Some(stamps) = stamps.filter(|m| Some(m) == key.stamps(&index_path).as_ref()) {
            remember_verified_identity(&key, &index_path, &stamps);
            if retain_parsed && CASE_INVENTORIES.with(|cache| cache.borrow().is_some()) {
                let estimated_heap =
                    std::mem::size_of::<Value>().saturating_add(estimated_json_heap(&v));
                retain_inventory(CachedInventory {
                    key,
                    index: index_path,
                    stamps,
                    value: Arc::clone(&v),
                    estimated_heap,
                    scoped_geometry: Vec::new(),
                });
            }
        }
    }
    Ok(v)
}
#[derive(Clone, Debug)]
pub(crate) struct Offset {
    value: f64,
    reference: Value,
}
fn xyz(v: &Value) -> Option<[f64; 3]> {
    Some([v["x"].as_f64()?, v["y"].as_f64()?, v["z"].as_f64()?])
}
// The frame is an actual orthonormal native-direction basis, never an
// affine scale/shear or an invented reference origin. Absent means legacy XY.
fn scope_frame(scope: &Value) -> Result<[[f64; 2]; 2]> {
    if scope["source_axis_frame"].is_null() {
        return Ok([[1., 0.], [0., 1.]]);
    }
    let m = serde_json::from_value::<[[f64; 2]; 2]>(
        scope["source_axis_frame"]["source_to_chart_linear"].clone(),
    )
    .map_err(|_| bad("actual source chart frame"))?;
    if !m.iter().flatten().all(|v| v.is_finite())
        || (m[0][0].hypot(m[0][1]) - 1.).abs() > 1e-8
        || (m[1][0].hypot(m[1][1]) - 1.).abs() > 1e-8
        || (m[0][0] * m[1][0] + m[0][1] * m[1][1]).abs() > 1e-8
        || (m[0][0] * m[1][1] - m[0][1] * m[1][0] - 1.).abs() > 1e-8
    {
        return Err(bad("source chart frame is not a rigid orthonormal pair"));
    }
    Ok(m)
}
fn chart_point(m: [[f64; 2]; 2], p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1],
        m[1][0] * p[0] + m[1][1] * p[1],
        p[2],
    ]
}
fn compose_frame(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    std::array::from_fn(|i| std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j]))
}
fn reference_chart_matrix(
    source_to_reference: [[f64; 2]; 2],
    source_to_chart: [[f64; 2]; 2],
) -> Result<[[f64; 2]; 2]> {
    let t = [
        [source_to_chart[0][0], source_to_chart[1][0]],
        [source_to_chart[0][1], source_to_chart[1][1]],
    ];
    let m = compose_frame(source_to_reference, t);
    let rounded = m.map(|row| row.map(|v| v.round()));
    if m.iter()
        .flatten()
        .zip(rounded.iter().flatten())
        .any(|(a, b)| (a - b).abs() > 1e-8)
        || !rounded
            .iter()
            .all(|r| r.iter().map(|v| v.abs()).sum::<f64>() == 1.)
        || !(0..2).all(|i| rounded[0][i].abs() + rounded[1][i].abs() == 1.)
    {
        return Err(bad("reference mapping does not match actual chart axes"));
    }
    Ok(rounded)
}
fn scope_offsets(scope: &Value, records: &BTreeMap<u64, &Value>) -> Result<[Vec<Offset>; 2]> {
    let frame = scope_frame(scope)?;
    let mut offsets = [Vec::<Offset>::new(), Vec::new()];
    for r in scope["actual_axis_references"]
        .as_array()
        .ok_or_else(|| bad("axis refs missing"))?
    {
        let row = records
            .get(
                &r["record"]
                    .as_u64()
                    .ok_or_else(|| bad("axis source record"))?,
            )
            .ok_or_else(|| bad("axis record missing"))?;
        let segment = row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["segment"] == r["segment"])
            .ok_or_else(|| bad("axis actual segment absent"))?;
        if segment["native_curve_receipt_sha256"] != r["native_curve_receipt_sha256"]
            || row["source_record_reference"]["native_record_receipt_sha256"]
                != r["native_record_receipt_sha256"]
        {
            return Err(bad("actual axis receipt differs"));
        }
        let c = &segment["curve"];
        if c["kind"] != "line" {
            return Err(bad("grid axis is not exact source line"));
        }
        let (Some(a), Some(b)) = (xyz(&c["start"]), xyz(&c["end"])) else {
            return Err(bad("axis line points"));
        };
        let a = chart_point(frame, a);
        let b = chart_point(frame, b);
        let k = if (a[0] - b[0]).abs() < (a[1] - b[1]).abs() {
            0
        } else {
            1
        };
        let value = (a[k] + b[k]) * 0.5;
        offsets[k].push(Offset {
            value,
            reference: r.clone(),
        });
    }
    if let Some(stations) = scope["relative_axis_chain_evidence"]["chart_stations"].as_array() {
        let mut grouped = [Vec::new(), Vec::new()];
        for axis in 0..2 {
            for station in stations
                .get(axis)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(refs) = station["actual_axis_references"].as_array() else {
                    continue;
                };
                let members = refs
                    .iter()
                    .filter_map(|r| offsets[axis].iter().find(|o| o.reference == *r))
                    .collect::<Vec<_>>();
                if members.len() != refs.len() || members.is_empty() {
                    continue;
                }
                let value = members.iter().map(|o| o.value).sum::<f64>() / members.len() as f64;
                grouped[axis].push(Offset{value,reference:json!({"actual_axis_references":refs,"inferred_station_offset_m":value})});
            }
        }
        offsets = grouped;
    }
    for rows in &mut offsets {
        rows.sort_by(|a, b| a.value.total_cmp(&b.value));
        rows.dedup_by(|a, b| (a.value - b.value).abs() < 1e-7)
    }
    Ok(offsets)
}
/// Dimension endpoints are actual native label locators, not synthetic axis
/// curves. Re-bind to original retained DIMENSION world extension points.
fn dimension_offsets(scope: &Value, labels: &Value, scale: f64) -> Result<[Vec<Offset>; 2]> {
    let frame = scope_frame(scope)?;
    let evidence = &scope["dimension_station_evidence"];
    if !(scale > 0. && scale.is_finite())
        || evidence["metres_per_source_unit"].as_f64() != Some(scale)
    {
        return Err(bad("actual dimension scale differs"));
    }
    let key = |r: &Value| json!([r["source"], r["occurrence_path"], r["kind"]]).to_string();
    let actual = labels["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| (key(&l["native_row"]), l))
        .collect::<BTreeMap<_, _>>();
    let tol = evidence["source_tolerance_m"]
        .as_f64()
        .filter(|x| x.is_finite() && *x > 0.)
        .ok_or_else(|| bad("dimension tolerance"))?;
    let mut out = [Vec::new(), Vec::new()];
    for axis in 0..2 {
        for station in evidence["chart_stations"][axis]
            .as_array()
            .into_iter()
            .flatten()
        {
            let refs = station["actual_dimension_endpoint_witnesses"]
                .as_array()
                .ok_or_else(|| bad("dimension station source refs"))?;
            let mut values = Vec::new();
            for w in refs {
                let d = &w["dimension"];
                let l = actual
                    .get(&key(d))
                    .ok_or_else(|| bad("dimension source locator missing"))?;
                if d["kind"] != "DIMENSION"
                    || d["native_label_receipt_sha256"] != l["native_label_receipt_sha256"]
                {
                    return Err(bad("dimension receipt differs"));
                }
                let raw = &l["native_row"]["dimension_evidence"];
                let e = w["extension_endpoint"]
                    .as_u64()
                    .filter(|i| *i < 2)
                    .ok_or_else(|| bad("actual dimension endpoint index"))?
                    as usize;
                let p = serde_json::from_value::<[f64; 3]>(
                    raw[if e == 0 {
                        "world_extension_point_13"
                    } else {
                        "world_extension_point_14"
                    }]
                    .clone(),
                )
                .map_err(|_| bad("actual dimension endpoint"))?
                .map(|x| x * scale);
                let supplied = serde_json::from_value::<[f64; 3]>(w["actual_endpoint_m"].clone())
                    .map_err(|_| bad("dimension endpoint witness"))?;
                if p.iter().zip(supplied).any(|(a, b)| (a - b).abs() > 1e-6) {
                    return Err(bad("dimension endpoint changed"));
                }
                let direction = serde_json::from_value::<[f64; 3]>(
                    raw["world_dimension_line_direction"].clone(),
                )
                .map_err(|_| bad("dimension direction"))?;
                let chart = chart_point(frame, direction);
                if chart[axis].abs() < 1. - 1e-8 || chart[1 - axis].abs() > 1e-8 {
                    return Err(bad("dimension station direction differs"));
                }
                values.push(chart_point(frame, p)[axis]);
            }
            let v = station["chart_offset_m"]
                .as_f64()
                .ok_or_else(|| bad("dimension station value"))?;
            if values.is_empty() || values.iter().any(|a| (a - v).abs() > tol) {
                return Err(bad("dimension station differs from actual endpoints"));
            }
            out[axis].push(Offset{value:v,reference:json!({"actual_dimension_endpoint_witnesses":refs,"inferred_station_offset_m":v})});
        }
        out[axis].sort_by(|a, b| a.value.total_cmp(&b.value));
        out[axis].dedup_by(|a, b| (a.value - b.value).abs() < 1e-7);
    }
    Ok(out)
}
fn scope_inventory_offsets(
    scope: &Value,
    records: &BTreeMap<u64, &Value>,
    inventory: &Value,
) -> Result<[Vec<Offset>; 2]> {
    if scope["dimension_station_evidence"].is_object() {
        dimension_offsets(
            scope,
            &inventory["native_label_evidence"],
            inventory["units"]["metres_per_source_unit"]
                .as_f64()
                .unwrap_or(0.),
        )
    } else {
        scope_offsets(scope, records)
    }
}
fn records(v: &Value) -> Result<BTreeMap<u64, &Value>> {
    v["semantic_records"]
        .as_array()
        .ok_or_else(|| bad("inventory source records absent"))?
        .iter()
        .map(|r| {
            Ok((
                r["source_record_reference"]["record"]
                    .as_u64()
                    .ok_or_else(|| bad("inventory ordinal"))?,
                r,
            ))
        })
        .collect()
}
fn world_offsets(
    raw: &[Vec<Offset>; 2],
    matrix: [[f64; 2]; 2],
    translation: [f64; 2],
) -> Result<[Vec<Offset>; 2]> {
    let mut result = [vec![], vec![]];
    for w in 0..2 {
        let source_axis = if matrix[w][0].abs() == 1. && matrix[w][1] == 0. {
            0
        } else if matrix[w][1].abs() == 1. && matrix[w][0] == 0. {
            1
        } else {
            return Err(bad("ordinary cardinal scope mapping required"));
        };
        for r in &raw[source_axis] {
            result[w].push(Offset {
                value: matrix[w][source_axis] * r.value + translation[w],
                reference: r.reference.clone(),
            })
        }
        result[w].sort_by(|a, b| a.value.total_cmp(&b.value));
    }
    Ok(result)
}
#[derive(Clone)]
struct OffsetMatch {
    translation: f64,
    matched: Vec<(usize, usize, f64)>,
    max_error: f64,
}
fn matches_at(reference: &[Offset], target: &[Offset], sign: f64, t: f64, tol: f64) -> OffsetMatch {
    let mut target_rows = target
        .iter()
        .enumerate()
        .map(|(i, x)| (i, x.value * sign + t))
        .collect::<Vec<_>>();
    target_rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut i = 0;
    let mut j = 0;
    let mut rows = Vec::new();
    let mut max_error: f64 = 0.;
    while i < reference.len() && j < target_rows.len() {
        let e = target_rows[j].1 - reference[i].value;
        if e.abs() <= tol {
            rows.push((i, target_rows[j].0, e));
            max_error = max_error.max(e.abs());
            i += 1;
            j += 1
        } else if e < 0. {
            j += 1
        } else {
            i += 1
        }
    }
    OffsetMatch {
        translation: t,
        matched: rows,
        max_error,
    }
}
fn best_axis(reference: &[Offset], target: &[Offset], sign: f64, tol: f64) -> Vec<OffsetMatch> {
    best_axis_min(reference, target, sign, tol, 3)
}
fn best_axis_min(
    reference: &[Offset],
    target: &[Offset],
    sign: f64,
    tol: f64,
    minimum: usize,
) -> Vec<OffsetMatch> {
    let mut candidates = Vec::new();
    let mut best = 0usize;
    for r in reference {
        for t in target {
            let m = matches_at(reference, target, sign, r.value - sign * t.value, tol);
            let n = m.matched.len();
            if n < best || n < minimum {
                continue;
            }
            if n > best {
                best = n;
                candidates.clear()
            }
            if let Some(old) = candidates
                .iter_mut()
                .find(|x: &&mut OffsetMatch| (x.translation - m.translation).abs() <= tol)
            {
                if m.max_error < old.max_error {
                    *old = m
                }
            } else {
                candidates.push(m);
            }
        }
    }
    candidates
}
#[derive(Clone)]
struct NamedAxis {
    family: usize,
    value: f64,
    span: [f64; 2],
    elevation: f64,
    source: Value,
}
fn label_locator_key(pin: &Value, source: &Value, path: &Value, label: &str) -> String {
    json!([pin, source, path, label]).to_string()
}
fn actual_label_locators(inventory: &Value) -> BTreeSet<String> {
    inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let r = &l["native_row"];
            Some(label_locator_key(
                &l["native_label_receipt_sha256"],
                &r["source"],
                &r["occurrence_path"],
                r["display_text"].as_str()?.trim(),
            ))
        })
        .collect()
}
fn named_axes(
    scope: &Value,
    label_locators: &BTreeSet<String>,
    records: &BTreeMap<u64, &Value>,
    tol: f64,
) -> BTreeMap<String, NamedAxis> {
    let mut result = BTreeMap::new();
    let Ok(frame) = scope_frame(scope) else {
        return result;
    };
    for name in scope["located_axis_labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(label) = name["label"].as_str() else {
            continue;
        };
        let mut refs = Vec::new();
        for occ in name["occurrences"].as_array().into_iter().flatten() {
            let loc = &occ["source"];
            let reference = &loc["axis_source_reference"];
            if !scope["actual_axis_references"]
                .as_array()
                .is_some_and(|v| v.contains(reference))
            {
                continue;
            }
            let Some(row) = reference["record"].as_u64().and_then(|n| records.get(&n)) else {
                continue;
            };
            let Some(seg) = row["actual_native_segments"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|s| s["segment"] == reference["segment"])
            else {
                continue;
            };
            if seg["native_curve_receipt_sha256"] != reference["native_curve_receipt_sha256"]
                || row["source_record_reference"]["native_record_receipt_sha256"]
                    != reference["native_record_receipt_sha256"]
            {
                continue;
            }
            // A scoped label must still identify the actual native text row and page.
            if !label_locators.contains(&label_locator_key(
                &loc["native_label_receipt_sha256"],
                &loc["source"],
                &loc["occurrence_path"],
                label,
            )) {
                continue;
            }
            let c = &seg["curve"];
            if c["kind"] != "line" {
                continue;
            };
            let (Some(a), Some(b)) = (xyz(&c["start"]), xyz(&c["end"])) else {
                continue;
            };
            let a = chart_point(frame, a);
            let b = chart_point(frame, b);
            let family = usize::from((a[0] - b[0]).abs() >= (a[1] - b[1]).abs());
            let value = (a[family] + b[family]) / 2.;
            refs.push(NamedAxis {
                family,
                value,
                span: [
                    a[1 - family].min(b[1 - family]),
                    a[1 - family].max(b[1 - family]),
                ],
                elevation: a[2],
                source: loc.clone(),
            });
        }
        if let Some(first) = refs.first() {
            if refs
                .iter()
                .all(|n| n.family == first.family && (n.value - first.value).abs() <= tol)
            {
                result.insert(label.into(), first.clone());
            }
        }
    }
    result
}
fn named_world(
    raw: &BTreeMap<String, NamedAxis>,
    m: [[f64; 2]; 2],
    t: [f64; 2],
) -> BTreeMap<String, NamedAxis> {
    raw.iter()
        .filter_map(|(key, a)| {
            let world = (0..2).find(|i| m[*i][a.family].abs() == 1.)?;
            Some((
                key.clone(),
                NamedAxis {
                    family: world,
                    value: m[world][a.family] * a.value + t[world],
                    span: {
                        let lo = m[1 - world][1 - a.family] * a.span[0] + t[1 - world];
                        let hi = m[1 - world][1 - a.family] * a.span[1] + t[1 - world];
                        [lo.min(hi), lo.max(hi)]
                    },
                    elevation: a.elevation,
                    source: a.source.clone(),
                },
            ))
        })
        .collect()
}
fn named_orientation(
    reference: &BTreeMap<String, NamedAxis>,
    target: &BTreeMap<String, NamedAxis>,
    m: [[f64; 2]; 2],
    t: [f64; 2],
    tol: f64,
) -> Option<Value> {
    let target = named_world(target, m, t);
    let mut counts = [0usize; 2];
    let mut evidence = Vec::new();
    for (name, a) in reference {
        let Some(b) = target.get(name) else {
            continue;
        };
        if a.family != b.family || (a.value - b.value).abs() > tol {
            return None;
        };
        counts[a.family] += 1;
        evidence.push(json!({"axis_label":name,"world_family":a.family,"normal_residual_m":b.value-a.value,"reference_actual_label":a.source,"target_actual_label":b.source}));
    }
    (counts[0] >= 2 && counts[1] >= 2)
        .then_some(json!({"named_distinct_axes":counts,"actual_named_axis_matches":evidence}))
}
// A two-axis local detail cannot use the ordinary three-offset signature.
// Only admit a real four-crossing rectangle of identically named axes; neither
// a title nor nearest offset is sufficient to choose its rigid placement.
fn named_four_crossings(
    reference: &BTreeMap<String, NamedAxis>,
    target: &BTreeMap<String, NamedAxis>,
    tol: f64,
) -> Option<Value> {
    let common = reference
        .iter()
        .filter_map(|(key, a)| {
            let b = target.get(key)?;
            (a.family == b.family && (a.value - b.value).abs() <= tol).then_some((key, a, b))
        })
        .collect::<Vec<_>>();
    let xs = common
        .iter()
        .filter(|(_, a, _)| a.family == 0)
        .collect::<Vec<_>>();
    let ys = common
        .iter()
        .filter(|(_, a, _)| a.family == 1)
        .collect::<Vec<_>>();
    let crosses = |x: &NamedAxis, y: &NamedAxis| {
        (x.elevation - y.elevation).abs() <= tol
            && y.value >= x.span[0] - tol
            && y.value <= x.span[1] + tol
            && x.value >= y.span[0] - tol
            && x.value <= y.span[1] + tol
    };
    for (i, x0) in xs.iter().enumerate() {
        for x1 in xs.iter().skip(i + 1) {
            if (x0.1.value - x1.1.value).abs() <= tol {
                continue;
            }
            for (j, y0) in ys.iter().enumerate() {
                for y1 in ys.iter().skip(j + 1) {
                    if (y0.1.value - y1.1.value).abs() <= tol {
                        continue;
                    }
                    if [*x0, *x1].iter().all(|x| {
                        [*y0, *y1]
                            .iter()
                            .all(|y| crosses(x.1, y.1) && crosses(x.2, y.2))
                    }) {
                        return Some(
                            json!({"x_axis_labels":[x0.0,x1.0],"y_axis_labels":[y0.0,y1.0],
                            "actual_intersection_count":4,"reference_and_target_drawn_intersections_verified":true}),
                        );
                    }
                }
            }
        }
    }
    None
}
fn named_partial_alignment(
    reference: &[Vec<Offset>; 2],
    target: &[Vec<Offset>; 2],
    tol: f64,
    reference_named: &BTreeMap<String, NamedAxis>,
    target_named: &BTreeMap<String, NamedAxis>,
) -> Option<Value> {
    if !target.iter().any(|rows| rows.len() == 2) || target.iter().any(|rows| rows.len() < 2) {
        return None;
    }
    let mut candidates = Vec::new();
    for swap in 0..2 {
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                let mut m = [[0.; 2]; 2];
                m[0][swap] = sx;
                m[1][1 - swap] = sy;
                if m[0][0] * m[1][1] - m[0][1] * m[1][0] <= 0. {
                    continue;
                }
                let mut translations = [None; 2];
                for (key, a) in reference_named {
                    let Some(b) = target_named.get(key) else {
                        continue;
                    };
                    let sign: f64 = m[a.family][b.family];
                    if sign.abs() == 1. {
                        translations[a.family].get_or_insert(a.value - sign * b.value);
                    }
                }
                let [Some(tx), Some(ty)] = translations else {
                    continue;
                };
                let t = [tx, ty];
                let Some(names) = named_orientation(reference_named, target_named, m, t, tol)
                else {
                    continue;
                };
                let world_names = named_world(target_named, m, t);
                let Some(crossings) = named_four_crossings(reference_named, &world_names, tol)
                else {
                    continue;
                };
                let rows = [
                    matches_at(&reference[0], &target[swap], sx, tx, tol),
                    matches_at(&reference[1], &target[1 - swap], sy, ty, tol),
                ];
                if rows.iter().enumerate().any(|(i, r)| {
                    r.matched.len() < 2
                        || r.matched.len() * 2
                            < reference[i].len().min(target[[swap, 1 - swap][i]].len())
                }) {
                    continue;
                }
                let axes = [swap, 1 - swap];
                let refs=(0..2).map(|a| rows[a].matched.iter().map(|(r,t,e)|
                    json!({"reference_axis":reference[a][*r].reference,"target_axis":target[axes[a]][*t].reference,"normal_residual_m":e}))
                    .collect::<Vec<_>>()).collect::<Vec<_>>();
                candidates.push(json!({"state":"unique_nominal_named_local_grid_intersection_alignment",
                    "linear_matrix":m,"translation_m":t,"matched_distinct_axes":[rows[0].matched.len(),rows[1].matched.len()],
                    "max_normal_residual_m":rows[0].max_error.max(rows[1].max_error),"actual_axis_matches":refs,
                    "named_axis_orientation_evidence":names,"actual_named_local_grid_intersections":crossings,
                    "orientation_basis":"unique_rigid_non_reflected_actual_named_four_crossings",
                    "measurement_verified":false,"physical_registration_verified":false,"local_scope_only":true}));
            }
        }
    }
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}
// A partial source chart need not repeat the owner's zero axes. A shared
// named *drawn* crossing anchors the translation, while at least two distinct
// actual matched stations in each family determine the relative spans.
// Only the native chain-bound path may use this fallback; competing non-mirror
// rigid transforms remain unresolved.
fn native_shared_crossing_alignment(
    reference: &[Vec<Offset>; 2],
    target: &[Vec<Offset>; 2],
    tol: f64,
    reference_named: &BTreeMap<String, NamedAxis>,
    target_named: &BTreeMap<String, NamedAxis>,
) -> Option<Value> {
    let native = |a: &NamedAxis| a.source["native_axis_chain_bubble_witness"].is_object();
    let common = reference_named
        .iter()
        .filter_map(|(key, a)| target_named.get(key).map(|b| (key, a, b)))
        .collect::<Vec<_>>();
    if !common
        .iter()
        .any(|(_, a, b)| a.family == 0 && native(a) && native(b))
        || !common
            .iter()
            .any(|(_, a, b)| a.family == 1 && native(a) && native(b))
    {
        return None;
    }
    let crosses = |x: &NamedAxis, y: &NamedAxis| {
        (x.elevation - y.elevation).abs() <= tol
            && y.value >= x.span[0] - tol
            && y.value <= x.span[1] + tol
            && x.value >= y.span[0] - tol
            && x.value <= y.span[1] + tol
    };
    let mut candidates = Vec::new();
    for swap in 0..2 {
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                let mut m = [[0.; 2]; 2];
                m[0][swap] = sx;
                m[1][1 - swap] = sy;
                if m[0][0] * m[1][1] - m[0][1] * m[1][0] <= 0. {
                    continue;
                }
                let mut translation = [None; 2];
                let mut consistent = true;
                for (_, a, b) in &common {
                    let sign: f64 = m[a.family][b.family];
                    if sign.abs() != 1. {
                        consistent = false;
                        break;
                    }
                    let t = a.value - sign * b.value;
                    if translation[a.family].is_some_and(|old: f64| (old - t).abs() > tol) {
                        consistent = false;
                        break;
                    }
                    translation[a.family] = Some(t);
                }
                let [Some(tx), Some(ty)] = translation else {
                    continue;
                };
                if !consistent {
                    continue;
                }
                let t = [tx, ty];
                let transformed = named_world(target_named, m, t);
                let mut crossing = None;
                for (x, a, b) in common
                    .iter()
                    .filter(|(_, a, b)| a.family == 0 && native(a) && native(b))
                {
                    for (y, c, d) in common
                        .iter()
                        .filter(|(_, a, b)| a.family == 1 && native(a) && native(b))
                    {
                        if crosses(a, c)
                            && transformed
                                .get(*x)
                                .zip(transformed.get(*y))
                                .is_some_and(|(a, b)| crosses(a, b))
                        {
                            crossing = Some(
                                json!({"axis_labels":[x,y],"reference_intersection_m":[a.value,c.value],"target_actual_axis_refs":[b.source,d.source],"reference_actual_axis_refs":[a.source,c.source],"actual_drawn_crossing_in_both_sources":true}),
                            );
                            break;
                        }
                    }
                    if crossing.is_some() {
                        break;
                    }
                }
                let Some(crossing) = crossing else {
                    continue;
                };
                let rows = [
                    matches_at(&reference[0], &target[swap], sx, tx, tol),
                    matches_at(&reference[1], &target[1 - swap], sy, ty, tol),
                ];
                if rows.iter().enumerate().any(|(i, r)| {
                    r.matched.len() < 2
                        || r.matched.len() * 2
                            < reference[i].len().min(target[[swap, 1 - swap][i]].len())
                }) {
                    continue;
                }
                let axes = [swap, 1 - swap];
                let refs=(0..2).map(|i|rows[i].matched.iter().map(|(r,t,e)|json!({"reference_axis":reference[i][*r].reference,"target_axis":target[axes[i]][*t].reference,"normal_residual_m":e})).collect::<Vec<_>>()).collect::<Vec<_>>();
                let spans=(0..2).map(|i| rows[i].matched.windows(2).map(|w| {
            let (r0,t0,_)=w[0];let (r1,t1,_)=w[1];
            json!({"reference_actual_span_m":(reference[i][r1].value-reference[i][r0].value).abs(),"target_actual_span_m":(target[axes[i]][t1].value-target[axes[i]][t0].value).abs(),"reference_axis_refs":[reference[i][r0].reference,reference[i][r1].reference],"target_axis_refs":[target[axes[i]][t0].reference,target[axes[i]][t1].reference]})
        }).collect::<Vec<_>>()).collect::<Vec<_>>();
                candidates.push(json!({"state":"unique_nominal_native_shared_crossing_axis_chain_alignment","linear_matrix":m,"translation_m":t,"matched_distinct_axes":[rows[0].matched.len(),rows[1].matched.len()],"max_normal_residual_m":rows[0].max_error.max(rows[1].max_error),"actual_axis_matches":refs,"actual_shared_drawn_axis_crossing":crossing,"actual_matched_axis_chain_spans":spans,"orientation_basis":"unique_non_reflected_shared_native_crossing_and_axis_spans","measurement_verified":false,"physical_registration_verified":false,"local_scope_only":true}));
            }
        }
    }
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}
fn compare(
    reference: &[Vec<Offset>; 2],
    target: &[Vec<Offset>; 2],
    tol: f64,
    reference_named: &BTreeMap<String, NamedAxis>,
    target_named: &BTreeMap<String, NamedAxis>,
) -> Value {
    let mut possible = Vec::<(i32, Vec<OffsetMatch>, [[f64; 2]; 2], [usize; 2])>::new();
    let mut best = 0usize;
    for swap in 0..2 {
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                let ax = swap;
                let ay = 1 - swap;
                let xs = best_axis(&reference[0], &target[ax], sx, tol);
                let ys = best_axis(&reference[1], &target[ay], sy, tol);
                for x in &xs {
                    for y in &ys {
                        // At least three distinct axes on each side, and majority of the
                        // smaller available family. Partial source sheets remain possible.
                        if x.matched.len() * 2 < reference[0].len().min(target[ax].len())
                            || y.matched.len() * 2 < reference[1].len().min(target[ay].len())
                        {
                            continue;
                        }
                        let score = x.matched.len() + y.matched.len();
                        if score < best {
                            continue;
                        }
                        if score > best {
                            best = score;
                            possible.clear()
                        }
                        let mut m = [[0.; 2]; 2];
                        m[0][ax] = sx;
                        m[1][ay] = sy;
                        let det = if (m[0][0] * m[1][1] - m[0][1] * m[1][0]) > 0. {
                            1
                        } else {
                            -1
                        };
                        possible.push((det, vec![x.clone(), y.clone()], m, [ax, ay]));
                    }
                }
            }
        }
    }
    let named = possible
        .iter()
        .enumerate()
        .filter_map(|(i, (_, rows, m, _))| {
            named_orientation(
                reference_named,
                target_named,
                *m,
                [rows[0].translation, rows[1].translation],
                tol,
            )
            .map(|e| (i, e))
        })
        .collect::<Vec<_>>();
    let mut shared_counts = [0usize; 2];
    for (name, a) in reference_named {
        if target_named.contains_key(name) {
            shared_counts[a.family] += 1;
        }
    }
    let supported_names = shared_counts.iter().all(|n| *n >= 2);
    let chosen =
        if possible.len() == 1 && possible[0].0 == 1 && (!supported_names || !named.is_empty()) {
            Some(0)
        } else if named.len() == 1 && possible[named[0].0].0 == 1 {
            Some(named[0].0)
        } else {
            None
        };
    let selected = if let Some(i) = chosen {
        let (_, rows, m, axes) = &possible[i];
        let refs=(0..2).map(|a|rows[a].matched.iter().map(|(r,t,e)|json!({"reference_axis":reference[a][*r].reference,"target_axis":target[axes[a]][*t].reference,"normal_residual_m":e})).collect::<Vec<_>>()).collect::<Vec<_>>();
        let label_evidence = named.iter().find(|(ix, _)| *ix == i).map(|(_, e)| e);
        json!({"state":"unique_nominal_sheet_axis_signature_alignment","linear_matrix":m,"translation_m":[rows[0].translation,rows[1].translation],"matched_distinct_axes":[rows[0].matched.len(),rows[1].matched.len()],"max_normal_residual_m":rows[0].max_error.max(rows[1].max_error),"actual_axis_matches":refs,"named_axis_orientation_evidence":label_evidence,"orientation_basis":if possible.len()>1{"actual_same_named_axes_resolve_geometric_symmetry"}else{"unique_geometric_axis_signature"},"measurement_verified":false,"physical_registration_verified":false})
    } else {
        Value::Null
    };
    if possible.is_empty() {
        if let Some(local) =
            named_partial_alignment(reference, target, tol, reference_named, target_named)
        {
            let matched = local["matched_distinct_axes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
                .sum::<u64>();
            return json!({"nominal_mapping":local,"best_distinct_axis_match_count":matched,"best_alignment_count":1,
                "ambiguous_or_reflected":false,"named_alignment_count":1,"reference_distinct_axes":[reference[0].len(),reference[1].len()],"target_distinct_axes":[target[0].len(),target[1].len()]});
        }
    }
    if chosen.is_none() {
        if let Some(local) =
            native_shared_crossing_alignment(reference, target, tol, reference_named, target_named)
        {
            let matched = local["matched_distinct_axes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
                .sum::<u64>();
            return json!({"nominal_mapping":local,"best_distinct_axis_match_count":matched,"best_alignment_count":1,"ambiguous_or_reflected":false,"named_alignment_count":1,"reference_distinct_axes":[reference[0].len(),reference[1].len()],"target_distinct_axes":[target[0].len(),target[1].len()]});
        }
    }
    json!({"nominal_mapping":selected,"best_distinct_axis_match_count":best,"best_alignment_count":possible.len(),
        "ambiguous_or_reflected":chosen.is_none(),"named_alignment_count":named.len(),"reference_distinct_axes":[reference[0].len(),reference[1].len()],"target_distinct_axes":[target[0].len(),target[1].len()]})
}
/// Relative comparison is a recognition hypothesis, never an owner/world
/// mapping. Retain tied and reflected alternatives for independent ranking.
fn compare_relative_chains(
    reference: &[Vec<Offset>; 2],
    target: &[Vec<Offset>; 2],
    tol: f64,
) -> Value {
    let mut best = 0usize;
    let mut candidates = Vec::new();
    for swap in 0..2 {
        for sx in [-1., 1.] {
            for sy in [-1., 1.] {
                let xs = best_axis_min(&reference[0], &target[swap], sx, tol, 2);
                let ys = best_axis_min(&reference[1], &target[1 - swap], sy, tol, 2);
                for x in &xs {
                    for y in &ys {
                        let score = x.matched.len() + y.matched.len();
                        if score < best {
                            continue;
                        }
                        if score > best {
                            best = score;
                            candidates.clear();
                        }
                        let mut m = [[0.; 2]; 2];
                        m[0][swap] = sx;
                        m[1][1 - swap] = sy;
                        let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
                        let refs=[x,y].iter().enumerate().map(|(a,row)|row.matched.iter().map(|(r,t,e)|json!({"reference_axis":reference[a][*r].reference,"target_axis":target[if a==0{swap}else{1-swap}][*t].reference,"normal_residual_m":e})).collect::<Vec<_>>()).collect::<Vec<_>>();
                        candidates.push(json!({"chart_to_reference_chart_linear":m,"translation_m":[x.translation,y.translation],"reflected":det<0.,"matched_distinct_axes":[x.matched.len(),y.matched.len()],"actual_axis_matches":refs,"max_normal_residual_m":x.max_error.max(y.max_error),"axis_intersections_inferred":true,"measurement_verified":false,"physical_registration_verified":false}));
                    }
                }
            }
        }
    }
    let nominal = if candidates.len() == 1 && candidates[0]["reflected"] == false {
        candidates[0].clone()
    } else {
        Value::Null
    };
    json!({"nominal_relative_mapping":nominal,"relative_alignment_candidates":candidates,"best_distinct_axis_match_count":best,"absolute_origin_verified":false,"nominal_mapping":null})
}
/// Local frame is a coordinate convention from actual drawn stations, not an
/// inferred owner origin. The owner direction spans constrain axis order if
/// available; never invent labelled axes or a measured absolute coordinate.
fn local_reference_mapping(
    scope: &Value,
    offsets: &[Vec<Offset>; 2],
    hints: &Value,
    tol: f64,
) -> Option<Value> {
    if !hints["source_origin_xy_m"].is_null() || offsets.iter().any(|r| r.len() < 2) {
        return None;
    }
    let frame = scope_frame(scope).ok()?;
    let has_span = |rows: &[Offset], span: f64| {
        rows.iter().enumerate().any(|(i, a)| {
            rows[i + 1..]
                .iter()
                .any(|b| ((b.value - a.value).abs() - span).abs() <= tol)
        })
    };
    let order = match (
        hints["x_axis_span_m"].as_f64(),
        hints["y_axis_span_m"].as_f64(),
    ) {
        (Some(x), Some(y)) => {
            let direct = has_span(&offsets[0], x) && has_span(&offsets[1], y);
            let swap = has_span(&offsets[1], x) && has_span(&offsets[0], y);
            match (direct, swap) {
                (true, false) => [[1., 0.], [0., 1.]],
                (false, true) => [[0., 1.], [-1., 0.]],
                _ => return None,
            }
        }
        _ => [[1., 0.], [0., 1.]],
    };
    // This origin is a real station pair in the local chart; negative
    // direction uses the opposite station. No statement about (1,A).
    let mut anchor = [0.; 2];
    for i in 0..2 {
        let j = if order[i][0] != 0. { 0 } else { 1 };
        anchor[j] = if order[i][j] > 0. {
            offsets[j].first()?.value
        } else {
            offsets[j].last()?.value
        };
    }
    let tr = [
        -(order[0][0] * anchor[0] + order[0][1] * anchor[1]),
        -(order[1][0] * anchor[0] + order[1][1] * anchor[1]),
    ];
    Some(
        json!({"state":"autonomous_actual_station_local_nominal_reference","linear_matrix":compose_frame(order,frame),"chart_to_reference_linear":order,"translation_m":tr,"actual_chart_station_anchor_m":anchor,"matches_explicit_origin":false,"absolute_origin_verified":false,"owner_named_axis_direction_verified":false,"source_origin_basis":"nominal_local_station_intersection","measurement_verified":false,"physical_registration_verified":false}),
    )
}
fn admit_relative_mapping(
    c: &mut Value,
    frame: [[f64; 2]; 2],
    reference_order: [[f64; 2]; 2],
    reference_t: [f64; 2],
) {
    let val = &c["nominal_relative_mapping"];
    let (Ok(m), Ok(t)) = (
        serde_json::from_value::<[[f64; 2]; 2]>(val["chart_to_reference_chart_linear"].clone()),
        serde_json::from_value::<[f64; 2]>(val["translation_m"].clone()),
    ) else {
        return;
    };
    let translation = [
        reference_order[0][0] * t[0] + reference_order[0][1] * t[1] + reference_t[0],
        reference_order[1][0] * t[0] + reference_order[1][1] * t[1] + reference_t[1],
    ];
    let mut map = val.clone();
    map["state"] = json!("unique_nominal_relative_station_chain_alignment");
    map["linear_matrix"] = json!(compose_frame(compose_frame(reference_order, m), frame));
    map["translation_m"] = json!(translation);
    map["absolute_origin_verified"] = json!(false);
    map["measurement_verified"] = json!(false);
    c["nominal_mapping"] = map;
}
fn relative_registration(
    req: &Request,
    reference_pin: &InventoryPin,
    reference_inventory: &Value,
    reference_scope: &Value,
    rankings: Option<Value>,
) -> Result<Value> {
    let reference = scope_inventory_offsets(
        reference_scope,
        &records(reference_inventory)?,
        reference_inventory,
    )?;
    let tol = req.axis_match_tolerance_mm * 0.001;
    let local = if req.allow_local_nominal_reference {
        local_reference_mapping(
            reference_scope,
            &reference,
            &reference_inventory["sheet_grid_scopes"]["source_anchor_hints"],
            tol,
        )
    } else {
        None
    };
    let mut results = Vec::new();
    for source in &req.sources {
        let inventory = if source.source_id == reference_pin.source_id {
            reference_inventory
        } else {
            &load_inventory(source, &req.native, &req.native_sha256)?
        };
        let rows = records(inventory)?;
        for scope in inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let offsets = scope_inventory_offsets(scope, &rows, inventory)?;
            let mut c = compare_relative_chains(&reference, &offsets, tol);
            if let Some(local) = &local {
                if source.source_id == reference_pin.source_id
                    && scope["sheet_grid_candidate_id"]
                        == reference_scope["sheet_grid_candidate_id"]
                {
                    c["nominal_mapping"] = local.clone();
                } else {
                    let order = serde_json::from_value(local["chart_to_reference_linear"].clone())
                        .map_err(|_| bad("local chart order"))?;
                    let t = serde_json::from_value(local["translation_m"].clone())
                        .map_err(|_| bad("local chart origin"))?;
                    admit_relative_mapping(&mut c, scope_frame(scope)?, order, t);
                }
            }
            results.push(json!({"source_id":source.source_id,"source_sha256":source.source_sha256,"inventory_sha256":source.inventory_sha256,"source_native_sha256":inventory["native_sha256"],"source_grid_extent_basis":scope["source_grid_basis"].as_str().unwrap_or("connected_drawn_axes"),"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"title_candidates":scope["title_candidates"],"grid_bounds_xy_m":scope["grid_bounds_xy_m"],"source_axis_frame":scope["source_axis_frame"],"comparison":c,"role_verified":false,"level_verified":false}));
        }
    }
    let result = json!({"schema":"tomoai.dxf-sheet-registration/1","reference_candidate_rankings":rankings,"reference_source_id":reference_pin.source_id,"reference_source_sha256":reference_pin.source_sha256,"reference_inventory_sha256":reference_pin.inventory_sha256,"axis_match_tolerance_mm":req.axis_match_tolerance_mm,"reference_scope_id":reference_scope["sheet_grid_candidate_id"],"reference_nominal_mapping":local,"reference_source_axis_frame":reference_scope["source_axis_frame"],"source_sheet_comparisons":results,"unique_nominal_mapping_count":results.iter().filter(|r|r["comparison"]["nominal_mapping"].is_object()).count(),"scope":if local.is_some(){"nominal source-local coordinate frame and uniquely supported relative sheets; absolute owner origin unverified"}else{"relative hypotheses only; no owner origin or model admission"},"measurement_verified":false,"physical_registration_verified":false,"provider_calls":0,"geometry_written":false});
    fs::write(
        req.out.join("sheet-registration.json"),
        serde_json::to_vec(&result).map_err(|_| bad("registration encoding"))?,
    )
    .map_err(|_| bad("registration receipt publication"))?;
    Ok(result)
}
/// Compare actual local reference proposals against independent source charts.
/// Candidate rank is station match cardinality; preserve tied hypotheses and
/// never infer an owner title or coordinate when ranking is inconclusive.
fn relative_reference_rank(
    s: &Value,
    offsets: &[Vec<Offset>; 2],
    targets: &[(String, Value, [Vec<Offset>; 2])],
    hints: &Value,
    tol: f64,
    owner_title: bool,
) -> (u64, bool, Value) {
    let mut best = 0;
    let mut matches = Vec::new();
    for (source, target, rows) in targets {
        let comparison = compare_relative_chains(&offsets, rows, tol);
        let score = comparison["best_distinct_axis_match_count"]
            .as_u64()
            .unwrap_or(0);
        if score == 0 || score < best {
            continue;
        }
        if score > best {
            best = score;
            matches.clear();
        }
        matches.push(
            json!({"source_id":source,"sheet_grid_candidate_id":target,"comparison":comparison}),
        );
    }
    let local = local_reference_mapping(s, &offsets, hints, tol);
    let proper = matches
        .iter()
        .any(|m| m["comparison"]["nominal_relative_mapping"].is_object());
    // A broad source neighborhood with multiple author titles is an
    // admissible relative hypothesis, not an automatically named plan.
    let ambiguous_title = s["relative_axis_chain_evidence"]["adaptive_title_region"]
        ["title_candidates"]
        .as_array()
        .is_some_and(|t| {
            t.iter()
                .filter_map(|x| x["anchor_xy_m"].as_array())
                .map(|a| json!(a).to_string())
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        });
    let near_title = s["relative_axis_chain_evidence"]["adaptive_title_region"]
        .as_object()
        .map_or(true, |_| {
            let b = &s["grid_bounds_xy_m"];
            let diag = (b[2].as_f64().unwrap_or(0.) - b[0].as_f64().unwrap_or(0.))
                .hypot(b[3].as_f64().unwrap_or(0.) - b[1].as_f64().unwrap_or(0.));
            s["title_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|t| {
                    t["distance_to_grid_bounds_m"]
                        .as_f64()
                        .is_some_and(|gap| gap <= diag)
                })
        });
    let dimension_local = s["dimension_station_evidence"].is_object()
        && s["dimension_station_evidence"]["same_source_region_title_equivalence"] == true
        && s["dimension_station_evidence"]["geometry_support"]["wall"]
            .as_u64()
            .unwrap_or(0)
            > 0
        && s["dimension_station_evidence"]["geometry_support"]["column"]
            .as_u64()
            .unwrap_or(0)
            > 0
        && best > 0;
    let admissible = owner_title
        && local.is_some()
        && (proper || dimension_local)
        && !ambiguous_title
        && near_title;
    (
        best,
        admissible,
        json!({"sheet_grid_candidate_id":s["sheet_grid_candidate_id"],"best_distinct_axis_match_count":best,"owner_title_candidate":owner_title,"local_source_frame_supported":local.is_some(),"competing_title_anchors":ambiguous_title,"actual_title_near_region":near_title,"unique_proper_relative_alignment":proper,"dimension_source_local_only":dimension_local&&!proper,"nominal_candidate_admissible":admissible,"best_independent_source_matches":matches}),
    )
}
fn rank_relative_references(
    req: &Request,
    reference_pin: &InventoryPin,
    inventory: &Value,
    scopes: &[Value],
) -> Result<Value> {
    let tol = req.axis_match_tolerance_mm * 0.001;
    let reference_records = records(inventory)?;
    let hints = &inventory["sheet_grid_scopes"]["source_anchor_hints"];
    let mut targets = Vec::new();
    for pin in &req.sources {
        if pin.source_id == reference_pin.source_id {
            continue;
        }
        let inv = load_inventory(pin, &req.native, &req.native_sha256)?;
        let records = records(&inv)?;
        for s in inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let offsets = scope_inventory_offsets(s, &records, &inv)?;
            if offsets.iter().all(|r| r.len() >= 2) {
                targets.push((
                    pin.source_id.clone(),
                    s["sheet_grid_candidate_id"].clone(),
                    offsets,
                ));
            }
        }
    }
    let mut rankings = Vec::new();
    let mut eligible = Vec::new();
    for s in scopes {
        let Some(id) = s["sheet_grid_candidate_id"].as_str() else {
            continue;
        };
        if !req.reference_hypotheses.iter().any(|x| x == id) {
            continue;
        }
        let offsets = scope_inventory_offsets(s, &reference_records, inventory)?;
        if offsets.iter().any(|r| r.len() < 2) {
            continue;
        }
        let owner_title = req.owner_compatible_hypotheses.iter().any(|x| x == id);
        let (best, admissible, rank) =
            relative_reference_rank(s, &offsets, &targets, hints, tol, owner_title);
        if admissible {
            eligible.push((best, s));
        }
        rankings.push(rank);
    }
    let max = eligible.iter().map(|(n, _)| *n).max().unwrap_or(0);
    let selected = eligible
        .iter()
        .filter(|(n, _)| *n == max)
        .collect::<Vec<_>>();
    if req.allow_local_nominal_reference && selected.len() == 1 {
        return relative_registration(
            req,
            reference_pin,
            inventory,
            selected[0].1,
            Some(json!(rankings)),
        );
    }
    let result = json!({"schema":"tomoai.dxf-sheet-registration/1","reference_source_id":reference_pin.source_id,"reference_source_sha256":reference_pin.source_sha256,"reference_inventory_sha256":reference_pin.inventory_sha256,"reference_scope_id":null,"reference_nominal_mapping":null,"source_sheet_comparisons":[],"reference_candidate_rankings":rankings,"unique_nominal_mapping_count":0,"scope":"retained actual relative station/title hypotheses; no unique owner reference","measurement_verified":false,"physical_registration_verified":false,"provider_calls":0,"geometry_written":false});
    fs::write(
        req.out.join("sheet-registration.json"),
        serde_json::to_vec(&result).map_err(|_| bad("relative ranking encoding"))?,
    )
    .map_err(|_| bad("relative ranking publication"))?;
    Ok(result)
}
#[cfg(test)]
pub(crate) fn retained_scope_station_sets(
    scopes: &[Value],
    rows: &[Value],
    labels: &Value,
    scale: f64,
) -> Vec<(Value, [Vec<Offset>; 2])> {
    let records = rows
        .iter()
        .filter_map(|r| Some((r["source_record_reference"]["record"].as_u64()?, r)))
        .collect::<BTreeMap<_, _>>();
    scopes
        .iter()
        .filter_map(|s| {
            let offsets = if s["dimension_station_evidence"].is_object() {
                dimension_offsets(s, labels, scale)
            } else {
                scope_offsets(s, &records)
            }
            .expect("actual retained scope source refs");
            offsets
                .iter()
                .all(|v| v.len() >= 2)
                .then(|| (s.clone(), offsets))
        })
        .collect()
}
#[cfg(test)]
pub(crate) fn actual_retained_owner_rank(
    reference: &[(Value, [Vec<Offset>; 2])],
    target: &[(Value, [Vec<Offset>; 2])],
    owner: &Value,
    tol: f64,
) -> Value {
    let scopes = reference.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>();
    let (_, selection) = crate::dxf_case_pipeline::choose_reference_scope_mode(
        &scopes,
        owner,
        crate::source_resolution_policy::SourceResolutionMode::AutonomousComplete,
    );
    let compatible = &selection["owner_compatible_scope_ids"];
    let targets = target
        .iter()
        .map(|(s, v)| {
            (
                "structural".into(),
                s["sheet_grid_candidate_id"].clone(),
                v.clone(),
            )
        })
        .collect::<Vec<_>>();
    let ranks = reference
        .iter()
        .map(|(s, offsets)| {
            let owner_title = compatible
                .as_array()
                .into_iter()
                .flatten()
                .any(|id| id == &s["sheet_grid_candidate_id"]);
            relative_reference_rank(
                s,
                offsets,
                &targets,
                &owner["sheet_anchor_hints"],
                tol,
                owner_title,
            )
            .2
        })
        .collect::<Vec<_>>();
    let best = ranks
        .iter()
        .filter(|r| r["nominal_candidate_admissible"] == true)
        .filter_map(|r| r["best_distinct_axis_match_count"].as_u64())
        .max();
    let wins = ranks
        .iter()
        .filter(|r| {
            r["nominal_candidate_admissible"] == true
                && r["best_distinct_axis_match_count"].as_u64() == best
        })
        .count();
    json!({"reference_candidate_count":ranks.len(),"independent_target_count":targets.len(),"owner_compatible_candidate_count":compatible.as_array().map(Vec::len).unwrap_or(0),"unique_nominal_local_reference_supported":wins==1 && owner["sheet_anchor_hints"]["source_origin_xy_m"].is_null(),"named_owner_origin_required":owner["named_axis_origin_candidates"].as_array().is_some_and(|v|!v.is_empty()),"unique_nominal_owner_supported":wins==1 && owner["sheet_anchor_hints"]["source_origin_xy_m"].is_null() && owner["named_axis_origin_candidates"].as_array().map_or(true,Vec::is_empty),"admissible_tied_best_count":wins,"candidate_rank_summary":ranks.iter().map(|r|json!({"best_distinct_axis_match_count":r["best_distinct_axis_match_count"],"owner_title_candidate":r["owner_title_candidate"],"local_source_frame_supported":r["local_source_frame_supported"],"competing_title_anchors":r["competing_title_anchors"],"actual_title_near_region":r["actual_title_near_region"],"unique_proper_relative_alignment":r["unique_proper_relative_alignment"],"dimension_source_local_only":r["dimension_source_local_only"],"nominal_candidate_admissible":r["nominal_candidate_admissible"]})).collect::<Vec<_>>()})
}
pub fn run_registration_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("sheet registration JSON"))?,
    )
    .map_err(|_| bad("sheet registration fields"))?;
    if req.schema != "tomoai.dxf-sheet-registration-request/1"
        || !req.out.is_absolute()
        || !req.axis_match_tolerance_mm.is_finite()
        || req.axis_match_tolerance_mm <= 0.
        || req.sources.is_empty()
    {
        return Err(bad("pinned source sheet registration request required"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh source registration output"))?;
    let reference_pin = req
        .sources
        .iter()
        .find(|p| p.source_id == req.reference_source_id)
        .ok_or_else(|| bad("reference source inventory absent"))?;
    let reference_inventory = load_inventory(reference_pin, &req.native, &req.native_sha256)?;
    let reference_scopes = reference_inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .ok_or_else(|| bad("reference sheets missing"))?;
    let eligible = reference_scopes
        .iter()
        .filter(|s| {
            s["nominal_mapping"]["linear_matrix"].is_array()
                && req.reference_scope_id.as_ref().map_or(
                    s["nominal_mapping"]["matches_explicit_origin"] == true,
                    |id| s["sheet_grid_candidate_id"] == *id,
                )
        })
        .collect::<Vec<_>>();
    if eligible.is_empty() {
        if let Some(id) = req.reference_scope_id.as_ref() {
            if let Some(scope) = reference_scopes
                .iter()
                .find(|s| s["sheet_grid_candidate_id"] == *id)
            {
                return relative_registration(
                    &req,
                    reference_pin,
                    &reference_inventory,
                    scope,
                    None,
                );
            }
        }
    }
    if req.reference_scope_id.is_none() && !req.reference_hypotheses.is_empty() {
        return rank_relative_references(
            &req,
            reference_pin,
            &reference_inventory,
            reference_scopes,
        );
    }
    if eligible.len() != 1 {
        return Err(bad(
            "exactly one actual owner-bound reference sheet required",
        ));
    }
    let reference_scope = eligible[0];
    let m: [[f64; 2]; 2] =
        serde_json::from_value(reference_scope["nominal_mapping"]["linear_matrix"].clone())
            .map_err(|_| bad("reference mapping matrix"))?;
    let t: [f64; 2] =
        serde_json::from_value(reference_scope["nominal_mapping"]["translation_m"].clone())
            .map_err(|_| bad("reference mapping offset"))?;
    let chart_m = reference_chart_matrix(m, scope_frame(reference_scope)?)?;
    let world = world_offsets(
        &scope_inventory_offsets(
            reference_scope,
            &records(&reference_inventory)?,
            &reference_inventory,
        )?,
        chart_m,
        t,
    )?;
    let mut results = Vec::new();
    let tol = req.axis_match_tolerance_mm * 0.001;
    let reference_named = named_world(
        &named_axes(
            reference_scope,
            &actual_label_locators(&reference_inventory),
            &records(&reference_inventory)?,
            tol,
        ),
        chart_m,
        t,
    );
    for source in &req.sources {
        let inventory = if source.source_id == reference_pin.source_id {
            &reference_inventory
        } else {
            &load_inventory(source, &req.native, &req.native_sha256)?
        };
        let rows = records(inventory)?;
        let label_locators = actual_label_locators(inventory);
        for scope in inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let raw = scope_inventory_offsets(scope, &rows, inventory)?;
            let target_named = named_axes(scope, &label_locators, &rows, tol);
            let mut c = if scope["relative_axis_chain_evidence"].is_object() {
                {
                    let mut relative = compare_relative_chains(&world, &raw, tol);
                    relative["reference_coordinate_basis"] =
                        json!("actual_owner_nominal_world_frame");
                    relative["target_source_axis_frame"] = scope["source_axis_frame"].clone();
                    if req.allow_local_nominal_reference {
                        admit_relative_mapping(
                            &mut relative,
                            scope_frame(scope)?,
                            [[1., 0.], [0., 1.]],
                            [0., 0.],
                        );
                    }
                    relative
                }
            } else {
                compare(&world, &raw, tol, &reference_named, &target_named)
            };
            if !scope["source_axis_frame"].is_null()
                && !scope["relative_axis_chain_evidence"].is_object()
            {
                let frame = scope_frame(scope)?;
                let mapping = &mut c["nominal_mapping"];
                if let Ok(chart_to_reference) =
                    serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone())
                {
                    mapping["chart_to_reference_linear"] = json!(chart_to_reference);
                    mapping["linear_matrix"] = json!(compose_frame(chart_to_reference, frame));
                    mapping["source_axis_frame"] = scope["source_axis_frame"].clone();
                    mapping["source_frame_rotated"] = json!(true);
                }
            }
            results.push(json!({"source_id":source.source_id,"source_sha256":source.source_sha256,"inventory_sha256":source.inventory_sha256,"source_native_sha256":inventory["native_sha256"],"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],
                "grid_bounds_xy_m":scope["grid_bounds_xy_m"],"source_grid_extent_basis":scope["source_grid_basis"].as_str().unwrap_or("connected_drawn_axes"),"title_candidates":scope["title_candidates"],"comparison":c,"role_verified":false,"level_verified":false}));
        }
    }
    let result = json!({"schema":"tomoai.dxf-sheet-registration/1","reference_source_id":reference_pin.source_id,"reference_source_sha256":reference_pin.source_sha256,"reference_inventory_sha256":reference_pin.inventory_sha256,
        "reference_scope_id":reference_scope["sheet_grid_candidate_id"],"reference_nominal_mapping":reference_scope["nominal_mapping"],"axis_match_tolerance_mm":req.axis_match_tolerance_mm,
        "source_sheet_comparisons":results,"unique_nominal_mapping_count":results.iter().filter(|r|r["comparison"]["nominal_mapping"].is_object()).count(),
        "scope":"nominal alignment candidates per actual source sheet; no inferred role or level identity","measurement_verified":false,"physical_registration_verified":false,"provider_calls":0,"geometry_written":false});
    fs::write(
        req.out.join("sheet-registration.json"),
        serde_json::to_vec(&result).map_err(|_| bad("registration encoding"))?,
    )
    .map_err(|_| bad("registration receipt publication"))?;
    Ok(result)
}

#[cfg(test)]
mod local_grid_tests {
    use super::*;
    #[test]
    fn nominal_local_station_frame_honors_unique_span_order_and_preserves_ambiguity() {
        let offsets = |v: &[f64]| {
            v.iter()
                .map(|x| Offset {
                    value: *x,
                    reference: json!({"actual":x}),
                })
                .collect::<Vec<_>>()
        };
        let reference = [offsets(&[10., 14., 21.]), offsets(&[20., 25., 34.])];
        let hints = json!({"x_axis_span_m":5.,"y_axis_span_m":4.});
        let m = local_reference_mapping(&json!({}), &reference, &hints, 1e-6).unwrap();
        assert_eq!(m["linear_matrix"], json!([[0., 1.], [-1., 0.]]));
        assert_eq!(m["translation_m"], json!([-20., 21.]));
        assert_eq!(m["absolute_origin_verified"], false);
        assert!(local_reference_mapping(
            &json!({}),
            &reference,
            &json!({"source_origin_xy_m":[10.,20.]}),
            1e-6
        )
        .is_none());
        let square = [offsets(&[0., 5., 10.]), offsets(&[0., 5., 10.])];
        assert!(local_reference_mapping(
            &json!({}),
            &square,
            &json!({"x_axis_span_m":5.,"y_axis_span_m":5.}),
            1e-6
        )
        .is_none());
        let target = [offsets(&[110., 114., 121.]), offsets(&[220., 225., 234.])];
        let mut c = compare_relative_chains(&reference, &target, 1e-6);
        admit_relative_mapping(
            &mut c,
            [[1., 0.], [0., 1.]],
            [[0., 1.], [-1., 0.]],
            [-20., 21.],
        );
        assert_eq!(
            c["nominal_mapping"]["linear_matrix"],
            json!([[0., 1.], [-1., 0.]])
        );
        assert_eq!(c["nominal_mapping"]["translation_m"], json!([-220., 121.]));
    }

    #[test]
    fn relative_unlabeled_subchain_keeps_reflections_and_unique_asymmetry() {
        let offsets = |v: &[f64]| {
            v.iter()
                .enumerate()
                .map(|(i, x)| Offset {
                    value: *x,
                    reference: json!({"i":i}),
                })
                .collect::<Vec<_>>()
        };
        let a = [offsets(&[0., 3., 8., 17.]), offsets(&[0., 5., 12., 22.])];
        let b = [offsets(&[103., 108., 117.]), offsets(&[205., 212., 222.])];
        let unique = compare_relative_chains(&a, &b, 1e-6);
        assert_eq!(unique["best_distinct_axis_match_count"], 6);
        assert!(unique["nominal_relative_mapping"].is_object());
        assert!(unique["nominal_mapping"].is_null());
        let square = [offsets(&[0., 5., 10.]), offsets(&[0., 5., 10.])];
        let ambiguous = compare_relative_chains(&square, &square, 1e-6);
        assert!(ambiguous["nominal_relative_mapping"].is_null());
        assert!(ambiguous["relative_alignment_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["reflected"] == true));
    }

    #[test]
    fn native_local_grid_uses_other_shared_crossing_and_unique_spans() {
        let offsets = |xs: &[f64], ys: &[f64]| {
            [
                xs.iter()
                    .map(|v| Offset {
                        value: *v,
                        reference: json!(v),
                    })
                    .collect(),
                ys.iter()
                    .map(|v| Offset {
                        value: *v,
                        reference: json!(v),
                    })
                    .collect(),
            ]
        };
        let r = offsets(&[0., 4., 12.], &[0., 5., 13.]);
        let t = offsets(&[14., 22.], &[25., 33.]);
        let names = |x: f64, y: f64| {
            [
                (
                    "K17",
                    NamedAxis {
                        family: 0,
                        value: x,
                        span: [y, y + 8.],
                        elevation: 0.,
                        source: json!({"native_axis_chain_bubble_witness":{"label":0}}),
                    },
                ),
                (
                    "Q",
                    NamedAxis {
                        family: 1,
                        value: y,
                        span: [x, x + 8.],
                        elevation: 0.,
                        source: json!({"native_axis_chain_bubble_witness":{"label":1}}),
                    },
                ),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect::<BTreeMap<String, NamedAxis>>()
        };
        let rn = names(4., 5.);
        let mut tn = names(14., 25.);
        let result = compare(&r, &t, 1e-6, &rn, &tn);
        assert_eq!(
            result["nominal_mapping"]["translation_m"],
            json!([-10., -20.])
        );
        assert_eq!(
            result["nominal_mapping"]["actual_shared_drawn_axis_crossing"]["axis_labels"],
            json!(["K17", "Q"])
        );
        assert_eq!(
            result["nominal_mapping"]["actual_matched_axis_chain_spans"][0][0]
                ["target_actual_span_m"],
            8.
        );
        let symmetric = offsets(&[-4., 4., 12.], &[-3., 5., 13.]);
        assert!(compare(&symmetric, &t, 1e-6, &rn, &tn)["nominal_mapping"].is_null());
        tn.get_mut("K17").unwrap().span = [26., 33.];
        assert!(compare(&r, &t, 1e-6, &rn, &tn)["nominal_mapping"].is_null());
        let frame = [[0.8, 0.6], [-0.6, 0.8]];
        let local = [[0., 1.], [-1., 0.]];
        assert_eq!(
            reference_chart_matrix(compose_frame(local, frame), frame).unwrap(),
            local
        );
    }
    #[test]
    fn two_axis_local_grid_requires_four_named_drawn_crossings() {
        let offsets = |xs: &[f64], ys: &[f64]| {
            [
                xs.iter()
                    .map(|v| Offset {
                        value: *v,
                        reference: json!(v),
                    })
                    .collect(),
                ys.iter()
                    .map(|v| Offset {
                        value: *v,
                        reference: json!(v),
                    })
                    .collect(),
            ]
        };
        let reference = offsets(&[0., 4., 8.], &[0., 3., 6.]);
        let target = offsets(&[14., 18.], &[23., 26.]);
        let named = |dx: f64, dy: f64| {
            [
                ("2", 0, 4. + dx, [3. + dy, 6. + dy]),
                ("3", 0, 8. + dx, [3. + dy, 6. + dy]),
                ("B", 1, 3. + dy, [4. + dx, 8. + dx]),
                ("C", 1, 6. + dy, [4. + dx, 8. + dx]),
            ]
            .into_iter()
            .map(|(key, family, value, span)| {
                (
                    key.into(),
                    NamedAxis {
                        family,
                        value,
                        span,
                        elevation: 0.,
                        source: json!(key),
                    },
                )
            })
            .collect::<BTreeMap<String, NamedAxis>>()
        };
        let r = named(0., 0.);
        let mut t = named(10., 20.);
        let result = compare(&reference, &target, 1e-6, &r, &t);
        assert_eq!(
            result["nominal_mapping"]["translation_m"],
            json!([-10., -20.])
        );
        assert_eq!(result["nominal_mapping"]["local_scope_only"], true);
        t.get_mut("2").unwrap().span = [23., 24.];
        assert!(compare(&reference, &target, 1e-6, &r, &t)["nominal_mapping"].is_null());
        t.remove("C");
        assert!(compare(&reference, &target, 1e-6, &r, &t)["nominal_mapping"].is_null());
    }
}

#[cfg(test)]
mod retained_inventory_snapshot_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained inventory/native pins; no source reparse"]
    fn actual_retained_case_inventory_cache() {
        let pin: InventoryPin = serde_json::from_slice(
            &fs::read(std::env::var_os("TOMOAI_ACTUAL_CACHE_INVENTORY_PIN").unwrap()).unwrap(),
        )
        .unwrap();
        let native = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_CACHE_NATIVE").unwrap());
        let native_sha = std::env::var("TOMOAI_ACTUAL_CACHE_NATIVE_SHA").unwrap();
        let _prepared = crate::dxf_prepared_pages::begin_case_prepared_scope();
        let first;
        {
            let _case = begin_case_inventory_scope();
            // Actual draft requests carry two source pins but select geometry
            // from only one. Load the other source as earlier stages do,
            // before selecting the architectural inventory.
            let other: Option<InventoryPin> =
                std::env::var_os("TOMOAI_ACTUAL_CACHE_OTHER_INVENTORY_PIN")
                    .map(|p| serde_json::from_slice(&fs::read(p).unwrap()).unwrap());
            if let Some(other) = &other {
                let v = load_inventory(other, &native, &native_sha).unwrap();
                eprintln!(
                    "actual other source bytes={} parsed heap estimate={}",
                    fs::metadata(&other.inventory).unwrap().len(),
                    std::mem::size_of::<Value>().saturating_add(estimated_json_heap(&v))
                );
                drop(v);
            }
            let t = std::time::Instant::now();
            first = load_inventory(&pin, &native, &native_sha).unwrap();
            let load_seconds = t.elapsed().as_secs_f64();
            let estimate = std::mem::size_of::<Value>().saturating_add(estimated_json_heap(&first));
            eprintln!(
                "actual source bytes={} parsed heap estimate={} first_load_seconds={load_seconds}",
                fs::metadata(&pin.inventory).unwrap().len(),
                estimate
            );
            assert!(
                estimate <= CASE_INVENTORY_HEAP_BUDGET,
                "actual inventory exceeds cache budget"
            );
            let t = std::time::Instant::now();
            let second = load_inventory(&pin, &native, &native_sha).unwrap();
            assert!(Arc::ptr_eq(&first, &second));
            eprintln!("exact repeat load seconds={}", t.elapsed().as_secs_f64());
            // Optional actual, already registered source scope. Compare two
            // candidate DTOs and mutate the returned copy, never the cache.
            if let Ok(scope_id) = std::env::var("TOMOAI_ACTUAL_CACHE_SCOPE_ID") {
                let scope = first["sheet_grid_scopes"]["sheet_grid_candidates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|s| s["sheet_grid_candidate_id"] == scope_id)
                    .unwrap();
                let bounds: [f64; 4] =
                    serde_json::from_value(scope["grid_bounds_xy_m"].clone()).unwrap();
                let transform = &scope["nominal_mapping"];
                let classes = vec!["wall".to_owned(), "door".to_owned(), "window".to_owned()];
                let t = std::time::Instant::now();
                let expected = scoped_component_candidates_cached(
                    &first, &scope_id, bounds, 0.0005, transform, &classes,
                )
                .unwrap();
                eprintln!(
                    "actual initial scope extraction seconds={}",
                    t.elapsed().as_secs_f64()
                );
                // The normal envelope and jamb supplement use the same raw
                // drawing scope but different class filters. A subsequent
                // mapping also must not influence extraction in source XY.
                let key = ScopeGeometryKey {
                    scope_id: scope_id.clone(),
                    bounds: bounds.map(f64::to_bits),
                    tolerance: 0.0005f64.to_bits(),
                };
                let cached = || {
                    CASE_INVENTORIES.with(|cache| {
                        let cache = cache.borrow();
                        let entry = cache
                            .as_ref()?
                            .parsed
                            .iter()
                            .find(|e| Arc::ptr_eq(&first, &e.value))?;
                        assert_eq!(entry.scoped_geometry.len(), 1);
                        entry
                            .scoped_geometry
                            .iter()
                            .find(|(k, _, _)| *k == key)
                            .map(|(_, v, _)| Arc::clone(v))
                    })
                };
                let first_raw = cached().expect("actual scope fits the retained raw DTO budget");
                let t = std::time::Instant::now();
                let mut repeat = scoped_component_candidates_cached(
                    &first,
                    &scope_id,
                    bounds,
                    0.0005,
                    &json!({"translation_m": [1.0, -2.0]}),
                    &["wall".to_owned()],
                )
                .unwrap();
                assert!(Arc::ptr_eq(&first_raw, &cached().unwrap()));
                eprintln!(
                    "actual repeat scope extraction seconds={}",
                    t.elapsed().as_secs_f64()
                );
                assert_eq!(expected, repeat);
                repeat["connected_line_candidates"] = json!([]);
                assert_eq!(
                    expected,
                    scoped_component_candidates_cached(
                        &first, &scope_id, bounds, 0.0005, transform, &classes
                    )
                    .unwrap()
                );
            }

            let mut wrong = InventoryCacheKey {
                pin: pin.clone(),
                native: pin.source_native.clone().unwrap_or_else(|| native.clone()),
                native_sha: pin
                    .source_native_sha256
                    .clone()
                    .unwrap_or_else(|| native_sha.clone()),
            };
            wrong.pin.inventory_sha256 = "different-pin".into();
            assert!(cached_inventory(&wrong).is_none());
            assert!(!verified_inventory_identity(&wrong));
            if let Some(other) = &other {
                let key = InventoryCacheKey::new(other, &native, &native_sha).unwrap();
                assert!(verified_inventory_identity(&key));
                let retained = CASE_INVENTORIES.with(|cache| {
                    cache
                        .borrow()
                        .as_ref()
                        .unwrap()
                        .parsed
                        .iter()
                        .any(|e| e.key == key)
                });
                let t = std::time::Instant::now();
                let descriptor = verified_inventory_receipt(other, &native, &native_sha).unwrap();
                eprintln!(
                    "actual unselected source parsed retained={retained}, descriptor seconds={}",
                    t.elapsed().as_secs_f64()
                );
                assert_eq!(
                    descriptor,
                    json!({"source_id":other.source_id,"source_sha256":other.source_sha256,"inventory_sha256":other.inventory_sha256,"all_native_pages_read":true})
                );
                assert!(Arc::ptr_eq(
                    &first,
                    &load_inventory(&pin, &native, &native_sha).unwrap()
                ));
            }
            // Prove an actual verified source descriptor survives parsed LRU
            // eviction and does not reinsert a full inventory.
            let key = InventoryCacheKey::new(&pin, &native, &native_sha).unwrap();
            CASE_INVENTORIES.with(|cache| cache.borrow_mut().as_mut().unwrap().parsed.clear());
            assert!(cached_inventory(&key).is_none());
            assert!(verified_inventory_identity(&key));
            let t = std::time::Instant::now();
            assert_eq!(
                verified_inventory_receipt(&pin, &native, &native_sha).unwrap(),
                json!({"source_id":pin.source_id,"source_sha256":pin.source_sha256,"inventory_sha256":pin.inventory_sha256,"all_native_pages_read":true})
            );
            assert!(cached_inventory(&key).is_none());
            eprintln!(
                "actual verified evicted source descriptor seconds={}",
                t.elapsed().as_secs_f64()
            );
        }
        assert!(CASE_INVENTORIES.with(|c| c.borrow().is_none()));
        assert_eq!(
            crate::reference_runner::digest_file(&pin.inventory, INVENTORY_FILE_CAP).unwrap(),
            pin.inventory_sha256
        );
    }
}

#[cfg(test)]
mod case_metadata_reuse_tests {
    use super::*;
    #[test]
    fn exact_case_metadata_is_reused_but_changed_bytes_are_not() {
        let dir = std::env::temp_dir().join(format!(
            "tomoai-case-meta-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("receipt.json");
        let bytes = br#"{"schema":"source","level":1}"#;
        let pin = crate::agent_loop::hash(bytes);
        fs::write(&path, bytes).unwrap();
        let before = read_case_metadata(&path, &pin).unwrap();
        {
            let _case = begin_case_inventory_scope();
            let first = read_case_metadata(&path, &pin).unwrap();
            let hit = read_case_metadata(&path, &pin).unwrap();
            assert!(Arc::ptr_eq(&first, &hit));
            assert!(!Arc::ptr_eq(&before, &first));
            assert_eq!(*first, *before);
            fs::write(&path, br#"{"schema":"source","level":100}"#).unwrap();
            assert!(read_case_metadata(&path, &pin).is_err());
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore = "actual retained source request metadata pins, no native geometry"]
    fn actual_retained_case_metadata_reuse() {
        let request: Value = serde_json::from_slice(
            &fs::read(std::env::var_os("TOMOAI_ACTUAL_OPENING_REQUEST").unwrap()).unwrap(),
        )
        .unwrap();
        let sc = &request["scoped_registration"];
        let _case = begin_case_inventory_scope();
        for (path, pin) in [
            (&sc["registration"], &sc["registration_sha256"]),
            (
                &sc["level_table_receipt"]["path"],
                &sc["level_table_receipt"]["sha256"],
            ),
            (
                &sc["architectural_datum_receipt"]["path"],
                &sc["architectural_datum_receipt"]["sha256"],
            ),
        ] {
            let path = Path::new(path.as_str().unwrap());
            let pin = pin.as_str().unwrap();
            let start = std::time::Instant::now();
            let first = read_case_metadata(path, pin).unwrap();
            let first_elapsed = start.elapsed();
            let start = std::time::Instant::now();
            for _ in 0..10 {
                let hit = read_case_metadata(path, pin).unwrap();
                assert!(Arc::ptr_eq(&first, &hit));
            }
            eprintln!(
                "actual metadata bytes={} first {:?}, ten exact reuse hits {:?}",
                fs::metadata(path).unwrap().len(),
                first_elapsed,
                start.elapsed()
            );
            assert_eq!(
                crate::reference_runner::digest_file(path, u64::MAX).unwrap(),
                pin
            );
        }
    }
}

#[cfg(test)]
mod retained_opening_reuse_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained same-scope envelope and jamb evidence; no native write"]
    fn actual_retained_same_scope_opening_reuse() {
        let read = |kind: &str| {
            let path =
                PathBuf::from(std::env::var_os(format!("TOMOAI_ACTUAL_OPENING_{kind}")).unwrap());
            let expected = std::env::var(format!("TOMOAI_ACTUAL_OPENING_{kind}_SHA")).unwrap();
            let bytes = fs::read(path).unwrap();
            assert_eq!(
                crate::agent_loop::hash(&bytes),
                expected.to_ascii_lowercase()
            );
            serde_json::from_slice::<Value>(&bytes).unwrap()
        };
        let request = read("REQUEST");
        let envelope = read("CANDIDATE");
        let jamb = read("JAMB_CANDIDATE");
        assert_eq!(
            envelope["opening_source_evidence"],
            jamb["opening_source_evidence"]
        );
        let selected = &request["scoped_registration"];
        let [sel] = selected["selections"].as_array().unwrap().as_slice() else {
            panic!("actual single scope expected")
        };
        let scope_id = sel["sheet_grid_candidate_id"].as_str().unwrap();
        let native = Path::new(request["native"].as_str().unwrap());
        let native_sha = request["native_sha256"].as_str().unwrap();
        let sources: Vec<InventoryPin> =
            serde_json::from_value(selected["inventories"].clone()).unwrap();
        let source = sources
            .iter()
            .find(|p| sel["source_id"] == p.source_id)
            .unwrap();
        let _reports = crate::dxf_building_evidence::begin_case_report_scope();
        let _prepared = crate::dxf_prepared_pages::begin_case_prepared_scope();
        let _case = begin_case_inventory_scope();
        for other in sources.iter().filter(|p| p.source_id != source.source_id) {
            verified_inventory_receipt(other, native, native_sha).unwrap();
        }
        let inv = load_inventory(source, native, native_sha).unwrap();
        let scope = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["sheet_grid_candidate_id"] == scope_id)
            .unwrap();
        let bounds: [f64; 4] = serde_json::from_value(scope["grid_bounds_xy_m"].clone()).unwrap();
        let tol = request["nominal_quantization_max_residual_mm"]
            .as_f64()
            .unwrap()
            * 0.001;
        let _ = crate::dxf_building_evidence::load_from_inventory(&inv).unwrap();
        let start = std::time::Instant::now();
        let first = scoped_source_openings_cached(&inv, scope_id, bounds, tol);
        let cold = start.elapsed();
        assert_eq!(*first, envelope["opening_source_evidence"]);
        // The second draft reselects the same actual source after checking the
        // other drawing's provenance, exactly as envelope -> wall-only jamb.
        for other in sources.iter().filter(|p| p.source_id != source.source_id) {
            verified_inventory_receipt(other, native, native_sha).unwrap();
        }
        let another = load_inventory(source, native, native_sha).unwrap();
        assert!(Arc::ptr_eq(&inv, &another));
        let start = std::time::Instant::now();
        let hit = scoped_source_openings_cached(&another, scope_id, bounds, tol);
        let repeated = start.elapsed();
        assert!(
            Arc::ptr_eq(&first, &hit),
            "actual retained opening memo must hit"
        );
        assert_eq!(*hit, jamb["opening_source_evidence"]);
        let heap = std::mem::size_of::<Value>() + estimated_json_heap(&hit);
        eprintln!("actual scoped opening first={:?}, same source/scope hit={:?}, retained heap={} bytes, accepted={}, unresolved={}",
            cold,repeated,heap,hit["accepted_candidates"].as_array().unwrap().len(),hit["unresolved_candidates"].as_array().unwrap().len());
        assert!(heap <= 32 * 1024 * 1024);
    }
}
