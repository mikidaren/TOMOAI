//! Operator-invoked, isolated native CLI runner. This is deliberately not an
//! MCP/remote model tool. The executable and destination come from explicit
//! local invocation, never from model/source payloads. No live document path.
pub(crate) mod native_checkpoint_context;
pub(crate) mod progressive_floor;
use crate::{
    reference_session::plan_reference_session,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
/// Local native session-history bytes; matches the native checkpoint carrier.
/// Not a provider, public-source, report, or wire budget.
pub(crate) const MAX_NATIVE_CHECKPOINT_BYTES: usize = 192 * 1024 * 1024;
pub(crate) const MAX_NATIVE_KERNEL_BATCH_COMMANDS: usize = 1024;
const MAX_CP: usize = MAX_NATIVE_CHECKPOINT_BYTES;
fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
pub(crate) fn digest_file(p: &Path, max: u64) -> Result<String> {
    let mut f = File::open(p).map_err(|_| bad("cannot open pinned binary"))?;
    let size = f
        .metadata()
        .map_err(|_| bad("cannot describe pinned binary"))?
        .len();
    if size == 0 || size > max || !f.metadata().map_err(|_| bad("binary metadata"))?.is_file() {
        return Err(bad("invalid pinned binary size/type"));
    }
    let mut sha = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|_| bad("cannot read pinned binary"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > max {
            return Err(bad("binary exceeds budget"));
        }
        sha.update(&buf[..n]);
    }
    if total != size {
        return Err(bad("binary size changed"));
    }
    Ok(sha.finalize().iter().map(|v| format!("{v:02x}")).collect())
}
// Only for local source/evidence artifacts, not provider/request wire,
// command batches or native checkpoint codecs. Buffer typical files for
// fast slice parsing; stream larger files (or allocation misses). The
// buffer threshold is an optimization, not a source admission limit.
const SOURCE_JSON_FAST_BUFFER: u64 = 256 * 1024 * 1024;
struct SourceJsonReader {
    file: File,
    sha: Sha256,
    bytes: u64,
}
impl Read for SourceJsonReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        self.sha.update(&buf[..n]);
        self.bytes = self
            .bytes
            .checked_add(n as u64)
            .ok_or_else(|| std::io::Error::other("source artifact byte count overflow"))?;
        Ok(n)
    }
}
pub(crate) fn read_source_json(
    path: &Path,
    expected: Option<&str>,
) -> Result<(Value, String, u64)> {
    read_source_json_impl(path, expected, false)
}
pub(crate) fn read_source_index_json(path: &Path, expected: &str) -> Result<Value> {
    read_source_json_impl(path, Some(expected), true).map(|(v, _, _)| v)
}
fn read_source_json_impl(
    path: &Path,
    expected: Option<&str>,
    strict_index: bool,
) -> Result<(Value, String, u64)> {
    read_source_json_with_buffer(path, expected, strict_index, SOURCE_JSON_FAST_BUFFER)
}
fn read_source_json_with_buffer(
    path: &Path,
    expected: Option<&str>,
    strict_index: bool,
    fast_buffer_bytes: u64,
) -> Result<(Value, String, u64)> {
    let mut file = File::open(path).map_err(|_| bad("local source artifact open"))?;
    let metadata = file
        .metadata()
        .map_err(|_| bad("local source artifact metadata"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(bad("local source artifact must be a nonempty regular file"));
    }
    // The slice parser avoids serde_json's per-byte Read adapter cost.
    // Reserve before reading; an allocation miss leaves the same file
    // untouched for the streaming fallback. Verify exact EOF even here.
    if !strict_index && metadata.len() <= fast_buffer_bytes {
        if let Ok(size) = usize::try_from(metadata.len()) {
            let mut bytes = Vec::new();
            if bytes.try_reserve_exact(size).is_ok() {
                bytes.resize(size, 0);
                file.read_exact(&mut bytes)
                    .map_err(|_| bad("local source artifact read"))?;
                let mut extra = [0u8; 1];
                if file
                    .read(&mut extra)
                    .map_err(|_| bad("local source artifact read"))?
                    != 0
                {
                    return Err(bad("local source artifact size changed"));
                }
                let value = serde_json::from_slice(&bytes)
                    .map_err(|_| bad("local source artifact JSON"))?;
                let actual = digest(&bytes);
                return source_json_result(value, actual, metadata.len(), expected);
            }
        }
    }
    let mut input = SourceJsonReader {
        file,
        sha: Sha256::new(),
        bytes: 0,
    };
    // BufReader must wrap the hashing reader, so parser byte reads do not
    // produce per-byte file syscalls or hash updates.
    let reader = std::io::BufReader::with_capacity(64 * 1024, &mut input);
    let value = if strict_index {
        crate::request::strict_source_index_reader(reader)
    } else {
        serde_json::from_reader(reader)
    }
    .map_err(|_| bad("local source artifact JSON"))?;
    if input.bytes != metadata.len() {
        return Err(bad("local source artifact size changed"));
    }
    let actual: String = input
        .sha
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    source_json_result(value, actual, input.bytes, expected)
}
fn source_json_result(
    value: Value,
    actual: String,
    bytes: u64,
    expected: Option<&str>,
) -> Result<(Value, String, u64)> {
    if expected.is_some_and(|pin| pin != actual) {
        return Err(Fault::new(
            ErrorCode::Stale,
            "local source artifact pin differs",
        ));
    }
    Ok((value, actual, bytes))
}
struct SourceJsonWriter {
    file: File,
    sha: Option<Sha256>,
}
impl Write for SourceJsonWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(buf)?;
        if let Some(sha) = self.sha.as_mut() {
            sha.update(&buf[..n]);
        }
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}
/// Publish local source evidence once; compute the pin from the bytes
/// actually written, only when the in-process consumer needs it.
pub(crate) fn write_source_json(
    path: &Path,
    value: &Value,
    pin_requested: bool,
) -> Result<Option<String>> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| bad("local source artifact create"))?;
    let mut output = SourceJsonWriter {
        file,
        sha: pin_requested.then(Sha256::new),
    };
    {
        let mut writer = std::io::BufWriter::with_capacity(64 * 1024, &mut output);
        serde_json::to_writer(&mut writer, value)
            .map_err(|_| bad("local source artifact write"))?;
        writer
            .flush()
            .map_err(|_| bad("local source artifact flush"))?;
    }
    Ok(output
        .sha
        .map(|sha| sha.finalize().iter().map(|b| format!("{b:02x}")).collect()))
}
fn read_bounded(p: &Path, cap: usize) -> Result<Vec<u8>> {
    let f = File::open(p).map_err(|_| bad("cannot read native artifact"))?;
    if !f
        .metadata()
        .map_err(|_| bad("artifact metadata"))?
        .is_file()
    {
        return Err(bad("artifact must be regular file"));
    }
    let mut b = Vec::new();
    f.take(cap.saturating_add(1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| bad("cannot read artifact"))?;
    if b.len() > cap {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "native artifact exceeds byte budget",
        ));
    }
    Ok(b)
}
/// Read only a pinned native checkpoint under the native history byte budget.
/// Source inventory and receipt readers keep their own limits.
pub(crate) fn read_checkpoint(p: &Path, expected_sha: &str) -> Result<Value> {
    if digest_file(p, MAX_NATIVE_CHECKPOINT_BYTES as u64)? != expected_sha {
        return Err(bad("native checkpoint pin differs"));
    }
    serde_json::from_slice(&read_bounded(p, MAX_NATIVE_CHECKPOINT_BYTES)?)
        .map_err(|_| bad("native checkpoint JSON"))
}
fn write_new(p: &Path, b: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|_| bad("cannot create new isolated file"))?;
    f.write_all(b)
        .map_err(|_| bad("cannot write isolated file"))?;
    f.sync_all().map_err(|_| bad("cannot sync isolated file"))
}
fn json_new(p: &Path, v: &Value) -> Result<()> {
    write_new(
        p,
        &serde_json::to_vec(v).map_err(|_| bad("invalid result serialization"))?,
    )
}
fn archive(
    p: &Path,
    rev: usize,
) -> Result<(
    String,
    BTreeMap<String, String>,
    BTreeMap<String, ([f64; 3], [f64; 3])>,
)> {
    let b = read_bounded(p, MAX_CP)?;
    let cp: Value = serde_json::from_slice(&b).map_err(|_| bad("bad native checkpoint JSON"))?;
    if cp["schema"] != "tomo.session-history/1" || cp["revision"].as_u64() != Some(rev as u64) {
        return Err(bad("native revision/schema mismatch"));
    }
    let current = cp["current"]
        .as_array()
        .ok_or_else(|| bad("native current manifest absent"))?;
    let snap = cp["snapshots"]
        .as_array()
        .ok_or_else(|| bad("native snapshots absent"))?;
    let mut observed = BTreeMap::new();
    let mut bounds = BTreeMap::new();
    for row in current {
        let i = row
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| bad("native snapshot index invalid"))?;
        let item = snap.get(i).ok_or_else(|| bad("native snapshot missing"))?;
        if item["kind"] != "body" {
            return Err(bad("non-body in generated reference draft"));
        }
        let text = item["archive"]
            .as_str()
            .ok_or_else(|| bad("native body archive missing"))?;
        let body: Value =
            serde_json::from_str(text).map_err(|_| bad("native body archive corrupted"))?;
        if body["schema"] != "tomo.brep/2"
            || body["shells"]
                .as_array()
                .is_none_or(|s| s.len() != 1 || s[0]["kind"] != "outer")
            || body["faces"]
                .as_array()
                .is_none_or(|a| a.len() != 6 || a.iter().any(|f| f["surface"]["kind"] != "plane"))
            || body["vertices"].as_array().is_none_or(|a| a.len() != 8)
            || body["edges"].as_array().is_none_or(|a| a.len() != 12)
        {
            return Err(bad("unexpected generated body topology"));
        }
        let id = body["id"]
            .as_str()
            .ok_or_else(|| bad("native body id missing"))?;
        bounds.insert(id.to_owned(), bbox(&body)?);
        if observed
            .insert(id.to_owned(), digest(text.as_bytes()))
            .is_some()
        {
            return Err(bad("duplicated live body"));
        }
    }
    Ok((digest(&b), observed, bounds))
}
fn xyz(v: &Value) -> Result<[f64; 3]> {
    let f = |k: &str| {
        v[k].as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad("nonfinite world coordinate"))
    };
    Ok([f("x")?, f("y")?, f("z")?])
}
fn triple(v: &Value) -> Result<[f64; 3]> {
    let a = v
        .as_array()
        .filter(|x| x.len() == 3)
        .ok_or_else(|| bad("invalid protected void triple"))?;
    let get = |i: usize| {
        a[i].as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad("invalid protected void coordinate"))
    };
    Ok([get(0)?, get(1)?, get(2)?])
}
fn bbox(body: &Value) -> Result<([f64; 3], [f64; 3])> {
    let p = &body["placement"];
    let o = xyz(&p["origin"])?;
    let u = xyz(&p["x_axis"])?;
    let v = xyz(&p["y_axis"])?;
    let n = xyz(&p["normal"])?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for vertex in body["vertices"]
        .as_array()
        .ok_or_else(|| bad("missing vertices"))?
    {
        let q = xyz(&vertex["position"])?;
        for i in 0..3 {
            let x = o[i] + u[i] * q[0] + v[i] * q[1] + n[i] * q[2];
            if !x.is_finite() {
                return Err(bad("world bound invalid"));
            }
            lo[i] = lo[i].min(x);
            hi[i] = hi[i].max(x);
        }
    }
    if (0..3).any(|i| !(hi[i] > lo[i])) {
        return Err(bad("collapsed world bound"));
    }
    Ok((lo, hi))
}
/// Convert a declared cardinal support into local geometry + same-batch
/// rigid placement. Only freshly created IDs are moved. Never round source
/// coordinates to a different grid, never retry a failed legacy operation.
fn local_stage_commands(cmds: &[Value], enabled: bool) -> Result<(Vec<Value>, usize)> {
    let mut result = Vec::new();
    let mut moves = 0;
    for c in cmds {
        if enabled && c["type"] == "extrude_profile_options" {
            let id = c["id"].as_str().ok_or_else(|| bad("support ID"))?;
            let o = xyz(&c["profile"]["frame"]["origin"])?;
            if c["profile"]["frame"]["x_axis"] != json!({"x":1.,"y":0.,"z":0.})
                || c["profile"]["frame"]["y_axis"] != json!({"x":0.,"y":0.,"z":1.})
                || c["direction"] != json!({"x":0.,"y":-1.,"z":0.})
            {
                return Err(bad("only exact cardinal support placement admitted"));
            }
            let mut local = c.clone();
            local["profile"]["frame"]["origin"] = json!({"x":0.,"y":0.,"z":0.});
            result.push(local);
            if o.iter().any(|v| *v != 0.) {
                result.push(json!({"type":"move","body":id,"world_displacement":{"x":o[0],"y":o[1],"z":o[2]}}));
                moves += 1;
            }
        } else {
            result.push(c.clone());
        }
    }
    if result.len() > 256 {
        return Err(bad("local placement command budget"));
    }
    Ok((result, moves))
}
fn command_bbox(c: &Value) -> Result<([f64; 3], [f64; 3])> {
    if c["type"] == "box" {
        let o = xyz(&c["placement"]["origin"])?;
        let d = [
            c["width"].as_f64().ok_or_else(|| bad("width"))?,
            c["depth"].as_f64().ok_or_else(|| bad("depth"))?,
            c["height"].as_f64().ok_or_else(|| bad("height"))?,
        ];
        return Ok((o, [o[0] + d[0], o[1] + d[1], o[2] + d[2]]));
    }
    if c["type"] != "extrude_profile_options" {
        return Err(bad("unsupported support command bounds"));
    }
    let o = xyz(&c["profile"]["frame"]["origin"])?;
    let extrusion = c["distance"].as_f64().ok_or_else(|| bad("distance"))?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for edge in c["profile"]["outer"]
        .as_array()
        .ok_or_else(|| bad("profile edges"))?
    {
        let p = &edge["start"];
        let x = p[0].as_f64().ok_or_else(|| bad("profile x"))?;
        let z = p[1].as_f64().ok_or_else(|| bad("profile z"))?;
        for y in [o[1], o[1] - extrusion] {
            let a = [o[0] + x, y, o[2] + z];
            for i in 0..3 {
                lo[i] = lo[i].min(a[i]);
                hi[i] = hi[i].max(a[i]);
            }
        }
    }
    if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] >= hi[i]) {
        return Err(bad("profile bounds"));
    }
    Ok((lo, hi))
}
fn verify_voids(path: &Path, plan: &Value) -> Result<Value> {
    let cp: Value = serde_json::from_slice(&read_bounded(path, MAX_CP)?)
        .map_err(|_| bad("invalid native draft for void check"))?;
    let snap = cp["snapshots"]
        .as_array()
        .ok_or_else(|| bad("snapshots missing"))?;
    let mut bodies = BTreeMap::new();
    for i in cp["current"]
        .as_array()
        .ok_or_else(|| bad("current entities missing"))?
    {
        let ix = i
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| bad("bad snapshot index"))?;
        let body: Value = serde_json::from_str(
            snap.get(ix)
                .and_then(|x| x["archive"].as_str())
                .ok_or_else(|| bad("archive missing"))?,
        )
        .map_err(|_| bad("bad body JSON"))?;
        let id = body["id"].as_str().ok_or_else(|| bad("body id missing"))?;
        if bodies.insert(id.to_owned(), bbox(&body)?).is_some() {
            return Err(bad("duplicate body in void check"));
        }
    }
    let zones = plan["protected_voids"]
        .as_array()
        .ok_or_else(|| bad("missing protected voids"))?;
    let mut clear = 0usize;
    let mut conflicts = Vec::new();
    for z in zones {
        let pane = z["pane"]
            .as_str()
            .ok_or_else(|| bad("protected pane id missing"))?;
        if !bodies.contains_key(pane) {
            return Err(bad("protected pane missing from actual geometry"));
        }
        let lo = triple(&z["min_m"])?;
        let hi = triple(&z["max_m"])?;
        if (0..3).any(|i| hi[i] <= lo[i]) {
            return Err(bad("invalid protected void bounds"));
        }
        let hits = bodies
            .iter()
            .filter(|(_, (a, b))| (0..3).all(|i| hi[i].min(b[i]) - lo[i].max(a[i]) > 1e-8))
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        if hits.is_empty() {
            clear += 1;
        } else {
            conflicts.push(json!({"pane":pane,"possible_obstructors":hits}));
        }
    }
    Ok(
        json!({"candidate_recesses":zones.len(),"proven_clear_by_disjoint_actual_world_bounds":clear,"possible_obstructed_recesses":conflicts.len(),"conflicts":conflicts,"actual_survey_or_window_identity_verified":false}),
    )
}
fn verify_projected_roof(path: &Path, plan: &Value) -> Result<Option<Value>> {
    let roof = &plan["stage_reports"]["roof"];
    if roof["projective_camera"].is_null() {
        return Ok(None);
    }
    let camera: crate::reference_camera::ChartFit =
        serde_json::from_value(roof["projective_camera"].clone())
            .map_err(|_| bad("projective camera receipt"))?;
    let cp: Value = serde_json::from_slice(&read_bounded(path, MAX_CP)?)
        .map_err(|_| bad("projective roof native checkpoint"))?;
    let snapshots = cp["snapshots"]
        .as_array()
        .ok_or_else(|| bad("snapshot rows"))?;
    let mut actual = BTreeMap::new();
    for item in cp["current"]
        .as_array()
        .ok_or_else(|| bad("current rows"))?
    {
        let ix = item
            .as_u64()
            .and_then(|x| usize::try_from(x).ok())
            .ok_or_else(|| bad("snapshot index"))?;
        let body: Value = serde_json::from_str(
            snapshots
                .get(ix)
                .and_then(|v| v["archive"].as_str())
                .ok_or_else(|| bad("archive missing"))?,
        )
        .map_err(|_| bad("body archive"))?;
        let id = body["id"].as_str().ok_or_else(|| bad("body ID"))?;
        if id.starts_with("visual-roof-") {
            actual.insert(id.to_string(), bbox(&body)?);
        }
    }
    let fits = roof["silhouette_fit_reports"]
        .as_array()
        .ok_or_else(|| bad("projected roof fits"))?;
    if actual.len() != fits.len() {
        return Err(bad("actual projected roof body count differs"));
    }
    let mut results = Vec::new();
    for row in fits {
        let id = row["id"].as_str().ok_or_else(|| bad("silhouette fit id"))?;
        let prefix = format!("visual-roof-{id}-");
        let matches = actual
            .iter()
            .filter(|(id, _)| id.starts_with(&prefix))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(bad("ambiguous actual projected roof body"));
        }
        let f = &row["fit"];
        let ridge: [[f64; 2]; 2] = serde_json::from_value(f["projection_ridge_px"].clone())
            .map_err(|_| bad("projection ridge"))?;
        let pad = f["clip_pad_px"]
            .as_f64()
            .ok_or_else(|| bad("projection pad"))?;
        let target: [f64; 4] =
            serde_json::from_value(f["target_bbox_px"].clone()).map_err(|_| bad("target bbox"))?;
        let planned: [f64; 4] = serde_json::from_value(f["fitted_projected_bbox_px"].clone())
            .map_err(|_| bad("planned bbox"))?;
        let (body, (lo, hi)) = matches[0];
        let bbox =
            crate::reference_roof_fit::visible_box_bbox_world(&camera, *lo, *hi, ridge, pad)?;
        let err = (0..4)
            .map(|i| (bbox[i] - target[i]).abs())
            .fold(0., f64::max);
        if err > 6. || (0..4).any(|i| (bbox[i] - planned[i]).abs() > 1e-6) {
            return Err(bad(
                "actual projected roof disagrees with selected visual target plan",
            ));
        }
        results.push(json!({"id":body,"actual_projected_bbox_px":bbox,"target_bbox_px":target,"max_edge_error_px":err,"physical_geometry_certified_by_image":false}));
    }
    Ok(Some(
        json!({"state":"actual_native_bounds_reprojected","observations":results,"not_survey_or_independent_camera_certification":true}),
    ))
}
fn execute_stage(
    cli: &Path,
    dir: &Path,
    batch: &Path,
    previous: Option<&Path>,
    next: &Path,
    i: usize,
) -> Result<Value> {
    execute_stage_kind(cli, dir, batch, previous, next, i, false)
}
fn execute_stage_kind(
    cli: &Path,
    dir: &Path,
    batch: &Path,
    previous: Option<&Path>,
    next: &Path,
    i: usize,
    level_bake: bool,
) -> Result<Value> {
    if level_bake && previous.is_some() {
        return Err(bad("fresh level bake requires empty predecessor"));
    }
    let stdout = dir.join(format!("stage-{i:03}.stdout.json"));
    let stderr = dir.join(format!("stage-{i:03}.stderr.txt"));
    let file = |p: &Path| {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|_| bad("cannot create invocation receipt"))
    };
    let mut cmd = Command::new(cli);
    cmd.arg("kernel");
    if level_bake {
        cmd.arg("bake-levels").arg(batch);
    } else {
        cmd.arg("apply").arg("--commands").arg(batch);
    }
    if let Some(p) = previous {
        cmd.arg("--checkpoint-in").arg(p);
    }
    cmd.arg("--checkpoint-out")
        .arg(next)
        .stdin(Stdio::null())
        .stdout(Stdio::from(file(&stdout)?))
        .stderr(Stdio::from(file(&stderr)?));
    let mut child = cmd
        .spawn()
        .map_err(|_| bad("cannot launch pinned native CLI"))?;
    let now = Instant::now();
    let status = loop {
        if let Some(s) = child
            .try_wait()
            .map_err(|_| bad("native status unavailable"))?
        {
            break s;
        }
        if now.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Fault::new(
                ErrorCode::LimitExceeded,
                "native isolated stage timed out; no automatic retry",
            ));
        }
        thread::sleep(Duration::from_millis(25));
    };
    if !status.success() {
        return Err(bad(format!(
            "native isolated stage {i} failed; see local receipt; no retry"
        )));
    }
    let b = read_bounded(&stdout, 65536)?;
    serde_json::from_slice(&b).map_err(|_| bad("native receipt invalid"))
}
/// CLI-only trusted operator lane. A supplied evidence packet is not by
/// itself permission to run. The invocation pins the binary and creates
/// a new directory; partial work stays explicitly unpublished.
pub fn run_reference_isolated(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    run_reference_with_placement(bytes, native, expected_sha, output, false)
}
/// Visual-only concept from explicit host image planes and adjustable
/// geometry assumptions, without the source-paper prerequisite.
pub fn run_reference_image_concept(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    out: &Path,
) -> Result<Value> {
    run_reference_with_placement(bytes, native, expected_sha, out, true)
}
pub fn run_source_selected_variant(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let variant = crate::reference_source_variant::prepare_source_variant(bytes)?;
    let effective = variant["effective_session_json"]
        .as_str()
        .ok_or_else(|| bad("effective reference input"))?;
    let mut report =
        run_reference_with_placement(effective.as_bytes(), native, expected_sha, output, true)?;
    let mut audit = variant.clone();
    audit
        .as_object_mut()
        .unwrap()
        .remove("effective_session_json");
    json_new(&output.join("source-selected-variant-audit.json"), &audit)?;
    report["source_selected_variant"] = audit;
    Ok(report)
}
pub fn run_visual_roof_variant(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let variant = crate::reference_roof_variant::prepare_roof_variant(bytes)?;
    let effective = variant["effective_session_json"]
        .as_str()
        .ok_or_else(|| bad("effective visual roof input"))?;
    let mut report =
        run_reference_with_placement(effective.as_bytes(), native, expected_sha, output, true)?;
    let mut audit = variant.clone();
    audit
        .as_object_mut()
        .unwrap()
        .remove("effective_session_json");
    json_new(&output.join("visual-roof-variant-audit.json"), &audit)?;
    report["visual_roof_variant"] = audit;
    Ok(report)
}
pub fn run_evidence_reference_concept(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let concept = crate::evidence_reference_concept::prepare_evidence_concept(bytes)?;
    let effective = concept["effective_session_json"]
        .as_str()
        .ok_or_else(|| bad("evidence-derived session input"))?;
    let mut report =
        run_reference_with_placement(effective.as_bytes(), native, expected_sha, output, true)?;
    let mut audit = concept.clone();
    audit
        .as_object_mut()
        .unwrap()
        .remove("effective_session_json");
    json_new(&output.join("evidence-derived-concept-audit.json"), &audit)?;
    report["evidence_derived_concept"] = audit;
    Ok(report)
}
fn run_reference_with_placement(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    output: &Path,
    local_placement: bool,
) -> Result<Value> {
    let plan = plan_reference_session(bytes)?;
    if plan["state"] != "partial_isolated_plan" {
        return Err(bad(
            "reference evidence has not produced a runnable isolated plan",
        ));
    }
    run_compiled_reference_plan(plan, native, expected_sha, output, local_placement)
}

fn run_compiled_reference_plan(
    plan: Value,
    native: &Path,
    expected_sha: &str,
    output: &Path,
    local_placement: bool,
) -> Result<Value> {
    if !native.is_absolute()
        || !output.is_absolute()
        || expected_sha.len() != 64
        || !expected_sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad(
            "operator must supply absolute native/output paths and exact binary SHA256",
        ));
    }
    let native = fs::canonicalize(native).map_err(|_| bad("native path unavailable"))?;
    if digest_file(&native, 256 * 1024 * 1024)? != expected_sha {
        return Err(bad("pinned native executable SHA256 mismatch"));
    }
    fs::create_dir(output).map_err(|_| bad("isolated destination must be a new directory"))?;
    let dir = fs::canonicalize(output).map_err(|_| bad("cannot identify isolated directory"))?;
    json_new(&dir.join("plan.json"), &plan)?;
    let mut prev: Option<PathBuf> = None;
    let mut expected = BTreeSet::new();
    let mut old = BTreeMap::new();
    let mut receipts = Vec::new();
    let mut native_revision = 0usize;
    let mut total_moves = 0usize;
    let batches = plan["batches"]
        .as_array()
        .ok_or_else(|| bad("internal plan missing batches"))?;
    for (i, b) in batches.iter().enumerate() {
        let prior = expected.len();
        if b["expected_revision"].as_u64() != Some(prior as u64) {
            return Err(bad("plan revision mismatch"));
        }
        let cmds = b["commands"]
            .as_array()
            .ok_or_else(|| bad("internal commands missing"))?;
        for c in cmds {
            let id = c["id"]
                .as_str()
                .ok_or_else(|| bad("internal body id missing"))?;
            if !matches!(c["type"].as_str(), Some("box" | "extrude_profile_options"))
                || !expected.insert(id.to_owned())
            {
                return Err(bad("internal create scope mismatch"));
            }
        }
        let (actual_commands, moves) = local_stage_commands(cmds, local_placement)?;
        let actual_count = actual_commands.len();
        let prior_native = native_revision;
        native_revision += actual_count;
        total_moves += moves;
        let actual_batch = json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":prior_native,"commands":actual_commands});
        let batch = dir.join(format!("stage-{i:03}.batch.json"));
        json_new(&batch, if local_placement { &actual_batch } else { b })?;
        let next = dir.join(format!("stage-{i:03}.checkpoint.json"));
        // Check exact executable pin at each launch; no executable selection from
        // untrusted source/model output. Actual host owner still controls consent.
        if digest_file(&native, 256 * 1024 * 1024)? != expected_sha {
            return Err(bad("pinned binary changed between stages"));
        }
        let o = execute_stage(&native, &dir, &batch, prev.as_deref(), &next, i)?;
        if o["ok"] != true
            || o["base_revision"].as_u64() != Some(prior_native as u64)
            || o["revision"].as_u64() != Some(native_revision as u64)
            || o["body_count"].as_u64() != Some(expected.len() as u64)
            || o["changed_count"].as_u64() != Some(actual_count as u64)
            || o["curve_count"] != 0
            || o["point_count"] != 0
        {
            return Err(bad(
                "native count/revision receipt mismatch; no final draft",
            ));
        }
        let (sha, live, bounds) = archive(&next, native_revision)?;
        if live.keys().cloned().collect::<BTreeSet<_>>() != expected
            || old.iter().any(|(id, hash)| live.get(id) != Some(hash))
        {
            return Err(bad("native IDs or protected source bodies changed"));
        }
        if local_placement {
            for c in cmds {
                let id = c["id"].as_str().ok_or_else(|| bad("missing new id"))?;
                let actual = bounds.get(id).ok_or_else(|| bad("missing new bounds"))?;
                let want = command_bbox(c)?;
                if (0..3).any(|i| {
                    (actual.0[i] - want.0[i]).abs() > 1e-9 || (actual.1[i] - want.1[i]).abs() > 1e-9
                }) {
                    return Err(bad(
                        "local placement actual bounds differ; no final publication",
                    ));
                }
            }
        }
        let receipt = json!({"stage":i,"revision":native_revision,"native_command_count":actual_count,"local_placement_moves":moves,"body_count":live.len(),"prior_archives_unchanged":old.len(),"checkpoint_sha256":sha,"checkpoint_file":next.file_name().and_then(|x|x.to_str())});
        json_new(&dir.join(format!("stage-{i:03}.verified.json")), &receipt)?;
        receipts.push(receipt);
        old = live;
        // Each successful checkpoint contains complete native history. Remove
        // only our prior temporary checkpoint after observing the successor.
        if let Some(p) = prev.take() {
            fs::remove_file(p)
                .map_err(|_| bad("failed to retire prior isolated temporary archive"))?;
        }
        prev = Some(next);
    }
    let last = prev.ok_or_else(|| bad("no verified isolated draft"))?;
    let recess = verify_voids(&last, &plan)?;
    json_new(&dir.join("recess-verification.json"), &recess)?;
    if recess["possible_obstructed_recesses"] != 0 {
        return Err(bad(
            "protected recess possibly obstructed; preserve isolated temporary candidate, no final publication",
        ));
    }
    let section_verification = if let Some(zones) = plan["protected_section_voids"].as_array() {
        if zones.len() > 64 {
            return Err(bad("section void budget"));
        }
        let (_, _, bounds) = archive(&last, native_revision)?;
        let mut clear = Vec::new();
        for z in zones {
            let lo = triple(&z["min_m"])?;
            let hi = triple(&z["max_m"])?;
            if (0..3).any(|i| hi[i] <= lo[i])
                || bounds
                    .values()
                    .any(|(a, b)| (0..3).all(|i| hi[i].min(b[i]) - lo[i].max(a[i]) > 1e-8))
            {
                return Err(bad(
                    "concept section protected void possibly obstructed; no final publication",
                ));
            }
            clear.push(json!({"id":z["id"],"world_bounds_m":[lo,hi],"clear_by_disjoint_actual_bounds":true}));
        }
        let v = json!({"verified_clear_section_zones":clear,"count":clear.len(),"actual_building_circulation_not_verified":true});
        json_new(&dir.join("section-void-verification.json"), &v)?;
        Some(v)
    } else {
        None
    };
    let roof_projection = verify_projected_roof(&last, &plan)?;
    if let Some(v) = &roof_projection {
        json_new(&dir.join("roof-projection-verification.json"), v)?;
    }
    let final_path = dir.join("master.checkpoint.json");
    // New directory, no model-chosen destination; preserve final native bytes.
    if final_path.exists() {
        return Err(bad("unexpected final output collision"));
    }
    fs::rename(&last, &final_path).map_err(|_| bad("cannot publish isolated draft"))?;
    let sha = receipts.last().unwrap()["checkpoint_sha256"].clone();
    let mut report = json!({"schema":"tomoai.reference-run/1","state":"isolated_native_archive_created","checkpoint":"master.checkpoint.json","checkpoint_sha256":sha,
 "component_count":expected.len(),"native_revision":native_revision,"local_placement_moves":total_moves,"local_placement_bounds_checked":local_placement,"recess_verification":recess,"roof_projection_verification":roof_projection,"native_invocations":receipts.len(),"stage_receipts":receipts,"native_cli_sha256":expected_sha,
 "actual_geometry_generated":true,"observed_native_archive_topology":true,"independent_step_readback_measured":false,
 "project_write_authorized":false,"live_desktop_verified":false,"model_calls":0,"network_calls":0,"multi_batch_atomic":false});
    if let Some(v) = section_verification {
        report["section_void_verification"] = v;
    }
    json_new(&dir.join("run-report.json"), &report)?;
    Ok(report)
}
#[cfg(test)]
mod source_variant_tests {
    use super::*;
    #[test]
    fn only_fresh_local_support_is_moved_and_original_target_remains() {
        let c = json!({"type":"extrude_profile_options","id":"support","profile":{"frame":{"origin":{"x":125.7,"y":7.,"z":0.},"x_axis":{"x":1.,"y":0.,"z":0.},"y_axis":{"x":0.,"y":0.,"z":1.}},"outer":[{"start":[0.625,0.]},{"start":[2.375,0.]},{"start":[3.,8.]},{"start":[0.,8.]}]},"direction":{"x":0.,"y":-1.,"z":0.},"distance":2.625});
        let cmds = [c.clone()];
        let (out, moves) = local_stage_commands(&cmds, true).unwrap();
        assert_eq!(moves, 1);
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0]["profile"]["frame"]["origin"],
            json!({"x":0.,"y":0.,"z":0.})
        );
        assert_eq!(
            out[1],
            json!({"type":"move","body":"support","world_displacement":{"x":125.7,"y":7.,"z":0.}})
        );
        assert_eq!(
            command_bbox(&c).unwrap(),
            ([125.7, 4.375, 0.], [128.7, 7., 8.])
        );
        assert_eq!(local_stage_commands(&cmds, false).unwrap().0, cmds);
        assert_eq!(cmds[0], c);
    }
}

/// Separate operator-only partial CAD drawing witness. No actual host or
/// opening ID is inferred from lexical tags; only a new conceptual type.
pub fn run_drawing_type_witness(
    bytes: &[u8],
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let review = crate::drawing_annotation::review_drawing_annotations(bytes)?;
    let batch = &review["candidate_native_batch"];
    let witness = &review["type_witness"];
    if !batch.is_object() || !witness.is_object() {
        return Err(bad("explicit drawing type witness absent"));
    }
    if !native.is_absolute()
        || !output.is_absolute()
        || expected_sha.len() != 64
        || !expected_sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad(
            "operator absolute native/output paths and exact binary SHA required",
        ));
    }
    let native = fs::canonicalize(native).map_err(|_| bad("native path unavailable"))?;
    if digest_file(&native, 256 * 1024 * 1024)? != expected_sha {
        return Err(bad("pinned native binary mismatch"));
    }
    fs::create_dir(output).map_err(|_| bad("new isolated drawing destination required"))?;
    let dir = fs::canonicalize(output).map_err(|_| bad("isolated drawing directory"))?;
    json_new(&dir.join("annotation-review.json"), &review)?;
    let batch_path = dir.join("stage-000.batch.json");
    json_new(&batch_path, batch)?;
    let tmp = dir.join("stage-000.checkpoint.json");
    let o = execute_stage(&native, &dir, &batch_path, None, &tmp, 0)?;
    if o["ok"] != true
        || o["base_revision"] != 0
        || o["revision"] != 1
        || o["body_count"] != 1
        || o["command_count"] != 1
        || o["curve_count"] != 0
        || o["point_count"] != 0
    {
        return Err(bad("drawing type native receipt mismatch"));
    }
    let b = read_bounded(&tmp, MAX_CP)?;
    let cp: Value = serde_json::from_slice(&b).map_err(|_| bad("drawing type checkpoint"))?;
    if cp["schema"] != "tomo.session-history/1" || cp["revision"] != 1 {
        return Err(bad("drawing type cold read mismatch"));
    }
    let current = cp["current"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or_else(|| bad("drawing type current body count"))?;
    let ix = current[0]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| bad("drawing type index"))?;
    let body: Value = serde_json::from_str(
        cp["snapshots"]
            .as_array()
            .and_then(|a| a.get(ix))
            .and_then(|v| v["archive"].as_str())
            .ok_or_else(|| bad("drawing type body absent"))?,
    )
    .map_err(|_| bad("drawing body archive"))?;
    if body["schema"] != "tomo.brep/2"
        || body["id"] != "drawing-door-type-witness"
        || body["shells"]
            .as_array()
            .is_none_or(|s| s.len() != 1 || s[0]["kind"] != "outer")
        || body["vertices"].as_array().is_none_or(|a| a.len() != 16)
        || body["edges"].as_array().is_none_or(|a| a.len() != 24)
        || body["faces"]
            .as_array()
            .is_none_or(|a| a.len() != 10 || a.iter().any(|f| f["surface"]["kind"] != "plane"))
    {
        return Err(bad("unexpected exact U-profile native topology"));
    }
    let (lo, hi) = bbox(&body)?;
    let ground = witness["ground_level_mm"]
        .as_i64()
        .ok_or_else(|| bad("ground level"))? as f64
        / 1000.;
    let size = witness["concept_body_size_mm"]
        .as_array()
        .filter(|v| v.len() == 3)
        .ok_or_else(|| bad("type bounds"))?;
    let dims = [
        size[0].as_i64().ok_or_else(|| bad("width"))? as f64 / 1000.,
        size[1].as_i64().ok_or_else(|| bad("depth"))? as f64 / 1000.,
        size[2].as_i64().ok_or_else(|| bad("height"))? as f64 / 1000.,
    ];
    let ideal_lo = [0., 0., ground];
    let ideal_hi = [dims[0], dims[1], ground + dims[2]];
    if (0..3).any(|i| (lo[i] - ideal_lo[i]).abs() > 1e-9 || (hi[i] - ideal_hi[i]).abs() > 1e-9) {
        return Err(bad("actual drawing type bounds differ"));
    }
    fs::rename(&tmp, dir.join("master.checkpoint.json"))
        .map_err(|_| bad("drawing type final archive"))?;
    let report = json!({"schema":"tomoai.drawing-type-native-witness/1","state":"isolated_concept_type_created","component_count":1,"checkpoint_sha256":digest(&b),"checkpoint":"master.checkpoint.json","native_cli_sha256":expected_sha,"native_revision":1,"world_bounds_m":[lo,hi],"observed_body_topology":{"vertices":16,"edges":24,"faces":10},"type_witness":witness,"independent_step_and_void_readback_measured":false,"actual_host_wall_reconstructed":false,"actual_instance_bound":false,"project_write_authorized":false,"model_calls":0,"network_calls":0});
    json_new(&dir.join("run-report.json"), &report)?;
    Ok(report)
}

/// Execute an independently source-bound representative loggia, never a
/// current building modification. Reuse pinned native runner and cold archive
/// topology/bounds checks, including explicit air-cavity protection.
pub fn run_source_glazing_loggia_family(
    bytes: &[u8],
    source_root: &Path,
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let review = crate::reference_loggia_family::prepare_glazing_loggia_family(bytes, source_root)?;
    if review["state"] != "representative_concept_family_prepared" {
        return Err(bad(
            "paired source dimensions and explicit concept assumptions required",
        ));
    }
    let plan = &review["assembly"];
    let batches = plan["batches"]
        .as_array()
        .ok_or_else(|| bad("family assembly batches"))?;
    if batches.len() != 1 {
        return Err(bad("representative family must fit one native batch"));
    }
    let cmds = batches[0]["commands"]
        .as_array()
        .filter(|v| (10..=128).contains(&v.len()))
        .ok_or_else(|| bad("unexpected family parts"))?;
    let count = cmds.len();
    if !native.is_absolute()
        || !output.is_absolute()
        || expected_sha.len() != 64
        || !expected_sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad(
            "absolute trusted native/output path and exact binary SHA required",
        ));
    }
    let native = fs::canonicalize(native).map_err(|_| bad("native path unavailable"))?;
    if digest_file(&native, 256 * 1024 * 1024)? != expected_sha {
        return Err(bad("pinned native binary mismatch"));
    }
    fs::create_dir(output).map_err(|_| bad("new isolated family output required"))?;
    let dir = fs::canonicalize(output).map_err(|_| bad("family directory"))?;
    json_new(&dir.join("family-review.json"), &review)?;
    json_new(&dir.join("plan.json"), plan)?;
    let batch = dir.join("stage-000.batch.json");
    json_new(&batch, &batches[0])?;
    let tmp = dir.join("stage-000.checkpoint.json");
    let o = execute_stage(&native, &dir, &batch, None, &tmp, 0)?;
    if o["ok"] != true
        || o["base_revision"] != 0
        || o["revision"].as_u64() != Some(count as u64)
        || o["body_count"].as_u64() != Some(count as u64)
        || o["command_count"].as_u64() != Some(count as u64)
        || o["curve_count"] != 0
        || o["point_count"] != 0
    {
        return Err(bad("family native receipt mismatch"));
    }
    let (hash, actual, bounds) = archive(&tmp, count)?;
    if actual.len() != cmds.len() {
        return Err(bad("family body count mismatch"));
    }
    for c in cmds {
        if c["type"] != "box" {
            return Err(bad("unexpected family native shape"));
        }
        let id = c["id"].as_str().ok_or_else(|| bad("family ID missing"))?;
        let b = bounds
            .get(id)
            .ok_or_else(|| bad("family ID missing in cold native archive"))?;
        let ideal = command_bbox(c)?;
        if (0..3).any(|i| (b.0[i] - ideal.0[i]).abs() > 1e-9 || (b.1[i] - ideal.1[i]).abs() > 1e-9)
        {
            return Err(bad("family native bounds differ"));
        }
    }
    let bounds_vec = bounds.iter().collect::<Vec<_>>();
    let positive_overlap = |a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])| {
        (0..3).all(|i| a.1[i].min(b.1[i]) - a.0[i].max(b.0[i]) > 1e-9)
    };
    for (i, (_, a)) in bounds_vec.iter().enumerate() {
        for (_, b) in bounds_vec.iter().skip(i + 1) {
            if positive_overlap(a, b) {
                return Err(bad("actual family material positive-volume overlap"));
            }
        }
    }
    let cavity = &review["protected_loggia_cavity"];
    let mm = |k: &str| -> Result<[f64; 3]> {
        let v = cavity[k]
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or_else(|| bad("cavity bounds"))?;
        let mut a = [0.; 3];
        for (i, n) in v.iter().enumerate() {
            a[i] = n
                .as_i64()
                .ok_or_else(|| bad("cavity integer coordinates"))? as f64
                / 1000.;
        }
        Ok(a)
    };
    let cavity_m = (mm("lo_mm")?, mm("hi_mm")?);
    if (0..3).any(|i| cavity_m.1[i] <= cavity_m.0[i])
        || bounds.values().any(|x| positive_overlap(x, &cavity_m))
    {
        return Err(bad("protected loggia cavity occupied"));
    }
    fs::rename(&tmp, dir.join("master.checkpoint.json"))
        .map_err(|_| bad("family master archive"))?;
    let report = json!({"schema":"tomoai.source-glazing-loggia-native/1","state":"isolated_representative_concept_created",
        "component_count":actual.len(),"native_revision":count,"checkpoint":"master.checkpoint.json","checkpoint_sha256":hash,
        "native_cli_sha256":expected_sha,"native_body_archive_sha256":actual,"native_body_bounds_m":bounds,
        "actual_all_boxes_cold_topology_verified":true,"actual_material_positive_overlap_pairs":0,
        "actual_cavity_world_bounds_m":[cavity_m.0,cavity_m.1],"actual_cavity_clear_by_bounds":true,
        "reported_glazing_extent_mm":review["reported_glazing_extent_mm"],"explicit_concept_assumptions":review["explicit_concept_assumptions"],
        "actual_geometry_generated":true,"independent_step_readback_measured":false,
        "actual_bay_binding":false,"actual_building_reconstruction":false,"photographic_similarity_verified":false,
        "model_calls":0,"network_calls":0,"project_write_authorized":false});
    json_new(&dir.join("run-report.json"), &report)?;
    Ok(report)
}

/// New isolated concept archive, sourced remapping only; no mutation of
/// previously delivered model or live project.
pub fn run_grid_concept_repair(
    bytes: &[u8],
    root: &Path,
    target: &Path,
    public_photo_dir: &Path,
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let repair = crate::reference_grid_concept_repair::prepare_grid_concept_repair(
        bytes,
        root,
        target,
        public_photo_dir,
    )?;
    let effective = repair["effective_session_json"]
        .as_str()
        .ok_or_else(|| bad("repaired session missing"))?;
    let mut report =
        run_reference_with_placement(effective.as_bytes(), native, expected_sha, output, true)?;
    let mut audit = repair.clone();
    audit
        .as_object_mut()
        .unwrap()
        .remove("effective_session_json");
    json_new(
        &output.join("source-grid-concept-repair-audit.json"),
        &audit,
    )?;
    report["source_grid_concept_repair"] = audit;
    Ok(report)
}

pub fn run_reference_depth_concept(
    bytes: &[u8],
    root: &Path,
    target: &Path,
    public_photo_dir: &Path,
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let repair = crate::reference_depth_concept::prepare_reference_depth_concept(
        bytes,
        root,
        target,
        public_photo_dir,
    )?;
    let effective = repair["effective_session_json"]
        .as_str()
        .ok_or_else(|| bad("depth concept session missing"))?;
    let mut report =
        run_reference_with_placement(effective.as_bytes(), native, expected_sha, output, true)?;
    let mut audit = repair.clone();
    audit
        .as_object_mut()
        .unwrap()
        .remove("effective_session_json");
    json_new(&output.join("depth-concept-audit.json"), &audit)?;
    report["depth_concept"] = audit;
    Ok(report)
}

/// Isolated source-derived typical-section concept. Component envelopes are
/// exact individual boxes, not actual material layers or a complete dwelling.
pub fn run_typical_section(
    bytes: &[u8],
    root: &Path,
    diagram: &Path,
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let r = crate::reference_typical_section::prepare_typical_section(bytes, root, diagram)?;
    if r["state"] != "representative_section_concept_prepared" {
        return Err(bad("section topology evidence required for concept"));
    }
    let plan = &r["assembly"];
    let batches = plan["batches"]
        .as_array()
        .filter(|b| b.len() == 1)
        .ok_or_else(|| bad("section concept batch"))?;
    let cmds = batches[0]["commands"]
        .as_array()
        .filter(|c| c.len() == 7)
        .ok_or_else(|| bad("section concept body count"))?;
    if !native.is_absolute()
        || !output.is_absolute()
        || expected_sha.len() != 64
        || !expected_sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad("absolute native/output and exact pin required"));
    }
    let native = fs::canonicalize(native).map_err(|_| bad("native executable unavailable"))?;
    if digest_file(&native, 256 * 1024 * 1024)? != expected_sha {
        return Err(bad("native executable pin mismatch"));
    }
    fs::create_dir(output).map_err(|_| bad("fresh representative section output required"))?;
    let p = fs::canonicalize(output).map_err(|_| bad("section output root"))?;
    json_new(&p.join("section-review.json"), &r)?;
    json_new(&p.join("plan.json"), plan)?;
    let batch = p.join("stage-000.batch.json");
    json_new(&batch, &batches[0])?;
    let next = p.join("stage-000.checkpoint.json");
    let receipt = execute_stage(&native, &p, &batch, None, &next, 0)?;
    if receipt["ok"] != true
        || receipt["revision"] != 7
        || receipt["body_count"] != 7
        || receipt["command_count"] != 7
        || receipt["curve_count"] != 0
        || receipt["point_count"] != 0
    {
        return Err(bad("native section concept receipt mismatch"));
    }
    let (sha, observed, bounds) = archive(&next, 7)?;
    if observed.len() != cmds.len() {
        return Err(bad("section archive count"));
    }
    for cmd in cmds {
        let id = cmd["id"].as_str().ok_or_else(|| bad("section body ID"))?;
        let a = bounds
            .get(id)
            .ok_or_else(|| bad("section native ID mismatch"))?;
        let b = command_bbox(cmd)?;
        if (0..3).any(|i| (a.0[i] - b.0[i]).abs() > 1e-9 || (a.1[i] - b.1[i]).abs() > 1e-9) {
            return Err(bad("section world bounds mismatch"));
        }
    }
    let positive_overlap = |a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])| {
        (0..3).all(|i| a.1[i].min(b.1[i]) - a.0[i].max(b.0[i]) > 1e-9)
    };
    let bs: Vec<_> = bounds.values().collect();
    for (i, a) in bs.iter().enumerate() {
        for b in bs.iter().skip(i + 1) {
            if positive_overlap(a, b) {
                return Err(bad("section envelope material overlap"));
            }
        }
    }
    let zones = r["protected_voids"]
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| bad("section void zones"))?;
    let mut verified = Vec::new();
    for z in zones {
        let as_m = |k: &str| -> Result<[f64; 3]> {
            let a = z[k]
                .as_array()
                .filter(|v| v.len() == 3)
                .ok_or_else(|| bad("section void bounds"))?;
            let mut b = [0.; 3];
            for (i, v) in a.iter().enumerate() {
                b[i] = v.as_i64().ok_or_else(|| bad("void integer coordinate"))? as f64 / 1000.;
            }
            Ok(b)
        };
        let a = (as_m("lo_mm")?, as_m("hi_mm")?);
        if (0..3).any(|i| a.1[i] <= a.0[i]) || bs.iter().any(|b| positive_overlap(&a, b)) {
            return Err(bad("actual section protected void occupied"));
        }
        verified
            .push(json!({"id":z["id"],"world_bounds_m":[a.0,a.1],"clear_by_disjoint_bounds":true}));
    }
    fs::rename(&next, p.join("master.checkpoint.json"))
        .map_err(|_| bad("section master archive"))?;
    let report = json!({"schema":"tomoai.typical-section-native/1","state":"isolated_section_concept_created",
        "actual_geometry_generated":true,"component_count":7,"native_revision":7,"checkpoint_sha256":sha,
        "actual_native_body_archive_sha256":observed,"actual_native_bounds_m":bounds,
        "actual_clear_zones":verified,"positive_material_overlap_pairs":0,"native_cli_sha256":expected_sha,
        "source_design":r["source_design"],"diagram_proportions":r["topology_diagram"],
        "independent_step_readback_measured":false,"not_actual_typical_apartment_survey_or_building":true,
        "execution_authorized":false,"project_write_authorized":false,"actual_model_calls":0,"actual_network_calls":0});
    json_new(&p.join("run-report.json"), &report)?;
    Ok(report)
}

pub fn run_section_stack_variant(
    bytes: &[u8],
    source_root: &Path,
    target: &Path,
    photo: &Path,
    section_root: &Path,
    diagram: &Path,
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    let q = crate::reference_section_stack_variant::prepare_section_stack_variant(
        bytes,
        source_root,
        target,
        photo,
        section_root,
        diagram,
    )?;
    let effective = q["effective_session_json"]
        .as_str()
        .ok_or_else(|| bad("section concept session missing"))?;
    let mut out =
        run_reference_with_placement(effective.as_bytes(), native, expected_sha, output, true)?;
    let mut audit = q.clone();
    audit
        .as_object_mut()
        .unwrap()
        .remove("effective_session_json");
    json_new(&output.join("section-stack-audit.json"), &audit)?;
    out["section_stack_variant"] = audit;
    Ok(out)
}

fn verify_nested_occurrence_queries(
    plan: &Value,
    native: &Path,
    pin: &str,
    checkpoint: &Path,
    after: &[u8],
    dir: &Path,
    revision: u64,
) -> Result<Value> {
    let expected = crate::reference_document_assembly::nested_occurrence_expectations(plan, after)?;
    let start = Instant::now();
    let mut leaves = 0usize;
    let mut receipts = Vec::new();
    let key = |v: &Value| -> Result<String> {
        serde_json::to_string(&json!([v["instance_path"], v["object_id"]]))
            .map_err(|_| bad("nested occurrence identity"))
    };
    for (i, (root, rows)) in expected.into_iter().enumerate() {
        if digest_file(native, 1024 * 1024 * 1024)? != pin
            || read_bounded(checkpoint, MAX_CP)?.as_slice() != after
        {
            return Err(bad("nested query inputs changed"));
        }
        if !(1..=1024).contains(&rows.len()) || start.elapsed() > Duration::from_secs(120) {
            return Err(bad("nested query execution budget"));
        }
        let out = dir.join(format!("occurrence-{i:03}.stdout.json"));
        let err = dir.join(format!("occurrence-{i:03}.stderr.txt"));
        let file = |p: &Path| {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(p)
                .map_err(|_| bad("cannot create nested query receipt"))
        };
        let mut child = Command::new(native)
            .arg("kernel")
            .arg("3dm-occurrences")
            .arg(checkpoint)
            .arg("--root")
            .arg(&root)
            .arg("--expect-revision")
            .arg(revision.to_string())
            .arg("--limit")
            .arg(rows.len().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::from(file(&out)?))
            .stderr(Stdio::from(file(&err)?))
            .spawn()
            .map_err(|_| bad("cannot launch pinned native occurrence query"))?;
        let state = loop {
            if let Some(s) = child
                .try_wait()
                .map_err(|_| bad("nested query status unavailable"))?
            {
                break s;
            }
            if start.elapsed() > Duration::from_secs(120)
                || fs::metadata(&out).map_or(true, |m| m.len() > 4 * 1024 * 1024)
                || fs::metadata(&err).map_or(true, |m| m.len() > 65536)
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(bad("nested query budget exceeded; no retry"));
            }
            thread::sleep(Duration::from_millis(25));
        };
        if !state.success() {
            return Err(bad("native occurrence query refused; no automatic retry"));
        }
        let raw = read_bounded(&out, 4 * 1024 * 1024)?;
        let result: Value = serde_json::from_slice(&raw)
            .map_err(|_| bad("invalid native occurrence query receipt"))?;
        if result["revision"].as_u64() != Some(revision)
            || result["inspection_only"] != true
            || result["source_omissions"] != json!([])
        {
            return Err(bad("native occurrence receipt scope differs"));
        }
        let mut wanted = BTreeMap::new();
        for row in rows {
            if wanted.insert(key(&row)?, row).is_some() {
                return Err(bad("duplicate expected nested leaf"));
            }
        }
        let actual = result["leaves"]
            .as_array()
            .ok_or_else(|| bad("nested occurrence leaves missing"))?;
        if actual.len() != wanted.len() {
            return Err(bad("nested occurrence leaf count differs"));
        }
        for row in actual {
            if wanted.remove(&key(row)?).as_ref() != Some(row) {
                return Err(bad(
                    "actual nested occurrence identity, transform or material differs",
                ));
            }
        }
        if !wanted.is_empty() {
            return Err(bad("incomplete nested occurrence verification"));
        }
        leaves += actual.len();
        receipts.push(json!({"root_instance_id":root,"leaf_count":actual.len(),"receipt_sha256":digest(&raw)}));
    }
    if digest_file(native, 1024 * 1024 * 1024)? != pin
        || read_bounded(checkpoint, MAX_CP)?.as_slice() != after
        || plan["expanded_leaf_count"].as_u64() != Some(leaves as u64)
    {
        return Err(bad("nested occurrence query inputs or total changed"));
    }
    Ok(json!({"actual_cold_queries":receipts.len(),"leaves_verified":leaves,"receipts":receipts}))
}

pub(crate) fn run_document_assembly(
    bytes: &[u8],
    checkpoint: &Path,
    native: &Path,
    expected_sha: &str,
    out: &Path,
) -> Result<Value> {
    run_document_assembly_mode(bytes, checkpoint, native, expected_sha, out, false)
}
pub(crate) fn run_document_assembly_mode(
    bytes: &[u8],
    checkpoint: &Path,
    native: &Path,
    expected_sha: &str,
    out: &Path,
    force_atomic: bool,
) -> Result<Value> {
    if !checkpoint.is_absolute()
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || !native.is_file()
        || digest_file(native, 1024 * 1024 * 1024)? != expected_sha
    {
        return Err(bad("absolute checkpoint/pinned native/new output required"));
    }
    let source = read_bounded(checkpoint, MAX_CP)?;
    let plan = crate::reference_document_assembly::prepare(bytes, &source)?;
    let physical =
        crate::reference_document_assembly::physical_batch(&plan, &source, force_atomic)?;
    fs::create_dir(out).map_err(|_| bad("cannot create new isolated document directory"))?;
    let copied = out.join("source.checkpoint.json");
    write_new(&copied, &source)?;
    json_new(&out.join("document-plan.json"), &plan)?;
    let batch = out.join("document.batch.json");
    json_new(&batch, &physical)?;
    let next = out.join("master.checkpoint.json");
    let native_receipt = execute_stage(native, out, &batch, Some(&copied), &next, 0)?;
    let after = read_bounded(&next, MAX_CP)?;
    let mut report = crate::reference_document_assembly::verify(&plan, &source, &after)?;
    if physical != plan["batch"] {
        let proof = &report["atomic_assembly"];
        if proof["physical_mode"] != "atomic_flat_block_assembly"
            || native_receipt["ok"] != true
            || native_receipt["base_revision"] != physical["expected_revision"]
            || native_receipt["revision"] != report["native_revision"]
            || native_receipt["command_count"] != proof["physical_native_command_count"]
            || read_bounded(checkpoint, MAX_CP)? != source
            || read_bounded(&copied, MAX_CP)? != source
            || digest_file(native, 1024 * 1024 * 1024)? != expected_sha
        {
            return Err(bad(
                "atomic assembly actual carrier receipt or retained source differs",
            ));
        }
    }
    if plan["schema"] == "tomoai.reference-document-assembly-plan/2" {
        let rev = report["native_revision"]
            .as_u64()
            .ok_or_else(|| bad("nested revision missing"))?;
        let observed =
            verify_nested_occurrence_queries(&plan, native, expected_sha, &next, &after, out, rev)?;
        if read_bounded(checkpoint, MAX_CP)? != source || read_bounded(&copied, MAX_CP)? != source {
            return Err(bad("nested source changed during native verification"));
        }
        report["native_occurrence_query_verified"] = json!(true);
        report["native_nested_query_evidence"] = observed;
    }
    report["native_receipt"] = native_receipt;
    report["native_cli_sha256"] = json!(expected_sha);
    report["actual_native_document_written"] = json!(true);
    report["project_write_authorized"] = json!(false);
    json_new(&out.join("document-readback.json"), &report)?;
    Ok(report)
}

/// Trusted in-memory agent receipt only. Do not expose a raw plan import MCP
/// or CLI: the host must obtain this plan from the same accepted agent loop.
pub(crate) fn run_agent_draft(
    candidate: &Value,
    binding: &Value,
    native: &Path,
    expected_sha: &str,
    output: &Path,
) -> Result<Value> {
    if !native.is_absolute()
        || !output.is_absolute()
        || output.exists()
        || digest_file(native, 256 * 1024 * 1024)? != expected_sha
        || candidate["execution_authorized"] != false
    {
        return Err(bad(
            "new isolated destination, pinned native and unexecuted agent receipt required",
        ));
    }
    let schema = candidate["schema"].as_str().unwrap_or("");
    if schema == "tomoai.parametric-wall-blueprint-plan/1" {
        return run_agent_wall(candidate, binding, native, expected_sha, output);
    }
    if schema == "tomoai.component-layout-analytic-plan/1" {
        return run_agent_analytic_layout(candidate, binding, native, expected_sha, output);
    }
    let is_layout = schema == "tomoai.component-layout-plan/1";
    let mut assembly = if is_layout {
        let source = &binding["source_evidence"];
        let valid_photo = candidate["evidence"]["state"] == "declared_only"
            && source["state"] == "host_attached_public_photo"
            && source["source_id"] == candidate["evidence"]["source_id"]
            && source["encoded_sha256"] == candidate["evidence"]["sha256"];
        if !(candidate["evidence"]["state"] == "explicit_concept" || valid_photo)
            || !candidate["document_manifest_template"]["checkpoint_sha256"].is_null()
        {
            return Err(bad("unbound concept layout receipt required"));
        }
        candidate["assembly_plan"].clone()
    } else if matches!(
        schema,
        "tomoai.arch-assembly-plan/1" | "tomoai.arch-assembly-plan/2"
    ) {
        candidate.clone()
    } else {
        return Err(bad(
            "isolated execution not implemented for this agent draft kind",
        ));
    };
    if !matches!(
        assembly["schema"].as_str(),
        Some("tomoai.arch-assembly-plan/1" | "tomoai.arch-assembly-plan/2")
    ) || assembly["actual_geometry_generated"] != false
        || assembly["execution_authorized"] != false
    {
        return Err(bad("unexpected assembly receipt"));
    }
    // No source-derived protected recesses here. Generic layout protection
    // uses explicit world occurrences and voids checked against actual seed bounds below.
    assembly["protected_voids"] = json!([]);
    let candidate_sha =
        digest(&serde_json::to_vec(candidate).map_err(|_| bad("candidate encoding"))?);
    fs::create_dir(output).map_err(|_| bad("new isolated destination required"))?;
    let dir = fs::canonicalize(output).map_err(|_| bad("isolated path"))?;
    json_new(&dir.join("agent-candidate.json"), candidate)?;
    json_new(&dir.join("agent-binding.json"), binding)?;
    let geometry = dir.join("geometry");
    let report = run_compiled_reference_plan(assembly, native, expected_sha, &geometry, true)?;
    let checkpoint = geometry.join("master.checkpoint.json");
    let mut result = json!({"schema":"tomoai.agent-isolated-draft/1","state":"native_seed_verified","candidate_sha256":candidate_sha,"binding":binding,"geometry":report,"actual_geometry_generated":true,"project_write_authorized":false,"live_desktop_verified":false,"independent_step_readback_measured":false});
    if is_layout {
        let rev = report["native_revision"]
            .as_u64()
            .ok_or_else(|| bad("native revision missing"))? as usize;
        let (sha, _, bounds) = archive(&checkpoint, rev)?;
        let mut manifest = candidate["document_manifest_template"].clone();
        let mut translations = BTreeMap::new();
        for p in manifest["prototypes"]
            .as_array()
            .ok_or_else(|| bad("prototype manifest"))?
        {
            for i in p["instances"]
                .as_array()
                .ok_or_else(|| bad("instances manifest"))?
            {
                let key = i["key"].as_str().ok_or_else(|| bad("instance key"))?;
                let t = triple(&i["translation_mm"])?;
                let t = t.map(|x| x / 1000.);
                if translations.insert(key, t).is_some() {
                    return Err(bad("duplicated instance"));
                }
            }
        }
        let mut placed = Vec::new();
        let mut family_actual = BTreeMap::new();
        for w in candidate["world_components"]
            .as_array()
            .ok_or_else(|| bad("placed component witness missing"))?
        {
            let id = w["definition_body"]
                .as_str()
                .ok_or_else(|| bad("definition body"))?;
            let instance = w["instance"].as_str().ok_or_else(|| bad("instance key"))?;
            let (lo, hi) = bounds
                .get(id)
                .ok_or_else(|| bad("native definition bounds missing"))?;
            let tr = translations
                .get(instance)
                .ok_or_else(|| bad("instance transform missing"))?;
            let origin = triple(&w["bounds_mm"]["origin_mm"])?.map(|x| x / 1000.);
            let size = triple(&w["bounds_mm"]["size_mm"])?.map(|x| x / 1000.);
            let mut a = [0.; 3];
            let mut b = [0.; 3];
            for k in 0..3 {
                a[k] = lo[k] + tr[k];
                b[k] = hi[k] + tr[k];
                if (a[k] - origin[k]).abs() > 1e-9 || (b[k] - origin[k] - size[k]).abs() > 1e-9 {
                    return Err(bad("actual placed definition differs from planned bounds"));
                }
            }
            if (candidate.get("fixed_window_families").is_some()
                || candidate.get("single_leaf_door_families").is_some()
                || candidate.get("rectangular_curtain_wall_families").is_some()
                || candidate.get("rectangular_railing_families").is_some())
                && family_actual
                    .insert((instance.to_owned(), id.to_owned()), (a, b))
                    .is_some()
            {
                return Err(bad("duplicate actual hosted family occurrence"));
            }
            placed.push((a, b));
        }
        let mut overlap = false;
        crate::component_layout::visit_rect_candidates(&placed, |i, j| {
            let (a, b) = placed[i];
            let (l, h) = placed[j];
            if (0..3).all(|k| b[k].min(h[k]) - a[k].max(l[k]) > 1e-8) {
                overlap = true;
            }
        });
        if overlap {
            return Err(bad("actual placed component overlap"));
        }
        if let Some(n) = binding["source_evidence"].get("reported_envelope") {
            let want = triple(&n["nominal_span_mm"])?.map(|x| x / 1000.);
            let mut low = [f64::INFINITY; 3];
            let mut high = [f64::NEG_INFINITY; 3];
            for (a, b) in &placed {
                for k in 0..3 {
                    low[k] = low[k].min(a[k]);
                    high[k] = high[k].max(b[k]);
                }
            }
            if placed.is_empty() || (0..3).any(|k| ((high[k] - low[k]) - want[k]).abs() > 1e-9) {
                return Err(bad(
                    "actual native placed extents differ from selected reported nominal envelope",
                ));
            }
            result["native_draft_nominal_dimensions_matched"] = json!(true);
            result["reported_nominal_span_m"] = json!(want);
            result["observed_native_placed_span_m"] =
                json!([high[0] - low[0], high[1] - low[1], high[2] - low[2]]);
            result["survey_measurement_verified"] = json!(false);
        }
        let voids = candidate["world_protected_voids"]
            .as_array()
            .ok_or_else(|| bad("protected void witness missing"))?;
        if !voids.is_empty() {
            let mut bounds = placed.clone();
            for zone in voids {
                let origin = triple(&zone["bounds_mm"]["origin_mm"])?.map(|x| x / 1000.);
                let size = triple(&zone["bounds_mm"]["size_mm"])?.map(|x| x / 1000.);
                if size.iter().any(|x| *x <= 0.) {
                    return Err(bad("actual occurrence intrudes protected void"));
                }
                let high = std::array::from_fn(|i| origin[i] + size[i]);
                bounds.push((origin, high));
            }
            let mut intrusion = false;
            crate::component_layout::visit_rect_candidates(&bounds, |i, j| {
                if i < placed.len() && j >= placed.len() {
                    let (l, h) = bounds[i];
                    let (origin, high) = bounds[j];
                    if (0..3).all(|k| h[k].min(high[k]) - l[k].max(origin[k]) > 1e-8) {
                        intrusion = true;
                    }
                }
            });
            if intrusion {
                return Err(bad("actual occurrence intrudes protected void"));
            }
        }
        manifest["checkpoint_sha256"] = json!(sha);
        let doc = run_document_assembly(
            &serde_json::to_vec(&manifest).map_err(|_| bad("manifest encoding"))?,
            &checkpoint,
            native,
            expected_sha,
            &dir.join("document"),
        )?;
        result["state"] = json!("isolated_native_document_verified");
        result["native_document"] = doc;
        result["actual_occurrence_bounds_checked"] = json!(placed.len());
        result["protected_voids_checked"] = json!(voids.len());
        if candidate.get("fixed_window_families").is_some() {
            let raw = read_bounded(&dir.join("document/master.checkpoint.json"), MAX_CP)?;
            if result["native_document"]["native_checkpoint_sha256"] != digest(&raw) {
                return Err(bad("native family document pin changed"));
            }
            let cp: Value =
                serde_json::from_slice(&raw).map_err(|_| bad("native family document JSON"))?;
            result["fixed_window_family_proof"] =
                crate::window_family::verify_native(candidate, &family_actual, &cp)?;
        }
        if candidate.get("single_leaf_door_families").is_some() {
            let raw = read_bounded(&dir.join("document/master.checkpoint.json"), MAX_CP)?;
            let cp: Value =
                serde_json::from_slice(&raw).map_err(|_| bad("native door document JSON"))?;
            result["single_leaf_door_family_proof"] =
                crate::door_family::verify_native(candidate, &family_actual, &cp)?;
        }
        if candidate.get("rectangular_curtain_wall_families").is_some() {
            let raw = read_bounded(&dir.join("document/master.checkpoint.json"), MAX_CP)?;
            let cp: Value = serde_json::from_slice(&raw)
                .map_err(|_| bad("native curtain wall document JSON"))?;
            result["rectangular_curtain_wall_family_proof"] =
                crate::curtain_wall_family::verify_native(candidate, &family_actual, &cp)?;
        }
        if candidate.get("rectangular_railing_families").is_some() {
            let raw = read_bounded(&dir.join("document/master.checkpoint.json"), MAX_CP)?;
            let cp: Value =
                serde_json::from_slice(&raw).map_err(|_| bad("native railing document JSON"))?;
            result["rectangular_railing_family_proof"] =
                crate::railing_family::verify_native(candidate, &family_actual, &cp)?;
        }
        if let Some(scope) = candidate.get("spatial_scope_receipt") {
            result["nominal_spatial_scope"] = scope.clone();
            result["nominal_spatial_scope"]["actual_world_exact_private_occupancy_verified"] =
                json!(false);
            result["nominal_spatial_scope"]
                ["actual_geometry_corresponds_to_plan_at_existing_tolerance"] = json!(true);
            if binding["source_evidence"]["state"] == "research_context_assumption_isolated" {
                result["fidelity_scope"] = json!("editable_assumption_based_concept");
                result["named_reconstruction_completed"] = json!(false);
            }
        }

        if candidate.get("declared_support").is_some() {
            let graph = read_bounded(&dir.join("document/master.checkpoint.json"), MAX_CP)?;
            let stage = read_bounded(&checkpoint, MAX_CP)?;
            let mut diagnostic = None;
            match crate::analytic_native_runner::verify_native_support_with_diagnostic(
                &graph,
                &stage,
                candidate,
                &mut diagnostic,
            ) {
                Ok(proof) => result["native_support_contact_proof"] = proof,
                Err(original) => {
                    if let Some(d) = diagnostic {
                        // Do not replace the original refusal if best-effort
                        // publication in this isolated directory is unavailable.
                        if serde_json::to_vec(&d).is_ok_and(|b| b.len() <= 8192) {
                            let _ = json_new(&dir.join("support-diagnostic.json"), &d);
                        }
                    }
                    return Err(original);
                }
            }
        }
    }
    if is_layout {
        if let Some(review) = crate::preliminary_design_review::native_review(candidate, &result) {
            result["preliminary_design_review"] = review;
        }
    }
    json_new(&dir.join("agent-draft-result.json"), &result)?;
    Ok(result)
}

fn run_agent_analytic_layout(
    candidate: &Value,
    binding: &Value,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    use crate::analytic_native_runner::{
        preflight_analytic_plan, run_analytic_native, verify_analytic_occurrences, AnalyticBody,
    };
    let source = &binding["source_evidence"];
    let photo = candidate["evidence"]["state"] == "declared_only"
        && source["state"] == "host_attached_public_photo"
        && source["source_id"] == candidate["evidence"]["source_id"]
        && source["encoded_sha256"] == candidate["evidence"]["sha256"];
    if !(candidate["evidence"]["state"] == "explicit_concept" || photo)
        || candidate["document_manifest_template"]["checkpoint_sha256"] != Value::Null
        || candidate["actual_geometry_generated"] != false
    {
        return Err(bad("unbound analytic draft"));
    }
    preflight_analytic_plan(candidate)?;
    let bodies: Vec<AnalyticBody> = serde_json::from_value(candidate["native_bodies"].clone())
        .map_err(|_| bad("analytic bodies"))?;
    fs::create_dir(out).map_err(|_| bad("fresh analytic draft directory required"))?;
    json_new(&out.join("agent-candidate.json"), candidate)?;
    json_new(&out.join("agent-binding.json"), binding)?;
    let dir = out.join("geometry");
    let stage = run_analytic_native(&bodies, native, pin, &dir)?;
    let checkpoint = dir.join("master.checkpoint.json");
    let source_bytes = read_bounded(&checkpoint, MAX_CP)?;
    let mut manifest = candidate["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = json!(digest(&source_bytes));
    let native_doc = run_document_assembly(
        &serde_json::to_vec(&manifest).map_err(|_| bad("analytic manifest encoding"))?,
        &checkpoint,
        native,
        pin,
        &out.join("document"),
    )?;
    let final_bytes = read_bounded(&out.join("document/master.checkpoint.json"), MAX_CP)?;
    let proof = verify_analytic_occurrences(&final_bytes, &source_bytes, candidate)?;
    let mut result = json!({"schema":"tomoai.agent-isolated-draft/1","state":"isolated_native_document_verified","candidate_sha256":digest(&serde_json::to_vec(candidate).map_err(|_|bad("analytic candidate encoding"))?),"binding":binding,"geometry":stage,"native_document":native_doc,"analytic_occurrence_proof":proof,"actual_occurrence_bounds_checked":proof["verified_world_component_count"],"protected_voids_checked":proof["verified_clear_declared_void_count"],"actual_geometry_generated":true,"project_write_authorized":false,"live_desktop_verified":false,"independent_step_readback_measured":false});
    if candidate.get("switchback_stair_families").is_some() {
        let cp: Value = serde_json::from_slice(&final_bytes)
            .map_err(|_| bad("native switchback stair document JSON"))?;
        result["switchback_stair_family_proof"] =
            crate::switchback_stair_family::verify_native(candidate, &cp)?;
    }
    if candidate.get("straight_wall_opening_families").is_some() {
        let cp: Value =
            serde_json::from_slice(&final_bytes).map_err(|_| bad("native wall document JSON"))?;
        result["straight_wall_opening_family_proof"] =
            crate::wall_opening_family::verify_native(candidate, &cp)?;
    }
    if candidate.get("single_leaf_door_families").is_some() {
        let cp: Value =
            serde_json::from_slice(&final_bytes).map_err(|_| bad("native door document JSON"))?;
        result["single_leaf_door_family_proof"] =
            crate::door_family::verify_analytic_native(candidate, &cp)?;
    }
    if candidate.get("rectangular_curtain_wall_families").is_some() {
        let cp: Value = serde_json::from_slice(&final_bytes)
            .map_err(|_| bad("native curtain wall document JSON"))?;
        result["rectangular_curtain_wall_family_proof"] =
            crate::curtain_wall_family::verify_analytic_native(candidate, &cp)?;
    }
    if candidate.get("rectangular_railing_families").is_some() {
        let cp: Value = serde_json::from_slice(&final_bytes)
            .map_err(|_| bad("native railing document JSON"))?;
        result["rectangular_railing_family_proof"] =
            crate::railing_family::verify_analytic_native(candidate, &cp)?;
    }
    if let Some(n) = source.get("reported_envelope") {
        // All placed analytic shapes have been independently matched exactly to the same compiled plan.
        result["reported_nominal_span_mm"] = n["nominal_span_mm"].clone();
        result["native_draft_nominal_dimensions_matched"] = json!(true);
        result["survey_measurement_verified"] = json!(false);
    }
    if let Some(review) = crate::preliminary_design_review::native_review(candidate, &result) {
        result["preliminary_design_review"] = review;
    }
    json_new(&out.join("agent-draft-result.json"), &result)?;
    Ok(result)
}

fn run_agent_wall(
    candidate: &Value,
    binding: &Value,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let plan = &candidate["native_bake_plan"];
    if plan["schema"] != "tomo.cli.level-bake/1"
        || plan["expected_revision"] != 0
        || candidate["actual_geometry_generated"] != false
    {
        return Err(bad("fresh editable wall plan required"));
    }
    let pairs = |v: &Value| -> Result<[f64; 2]> {
        let a = v
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| bad("wall centerline pair"))?;
        Ok([
            a[0].as_i64().ok_or_else(|| bad("wall centerline x"))? as f64 / 1000.,
            a[1].as_i64().ok_or_else(|| bad("wall centerline y"))? as f64 / 1000.,
        ])
    };
    let number = |v: &Value| -> Result<f64> {
        Ok(v.as_i64().ok_or_else(|| bad("wall integer mm"))? as f64 / 1000.)
    };
    let mut want = BTreeMap::new();
    for w in candidate["wall_bindings"]
        .as_array()
        .ok_or_else(|| bad("wall bindings absent"))?
    {
        let (a, b) = (
            pairs(&w["centerline_start_mm"])?,
            pairs(&w["centerline_end_mm"])?,
        );
        let (half, height, base) = (
            number(&w["thickness_mm"])? / 2.,
            number(&w["height_mm"])?,
            number(&w["base_mm"])?,
        );
        let (mut lo, mut hi) = (
            [a[0].min(b[0]), a[1].min(b[1]), 0.],
            [a[0].max(b[0]), a[1].max(b[1]), 0.],
        );
        if a[0] == b[0] && a[1] != b[1] {
            lo[0] -= half;
            hi[0] += half;
        } else if a[1] == b[1] && a[0] != b[0] {
            lo[1] -= half;
            hi[1] += half;
        } else {
            return Err(bad("non-cardinal wall"));
        }
        let levels = w["levels_mm"]
            .as_array()
            .ok_or_else(|| bad("wall levels absent"))?;
        let ids = w["body_ids"]
            .as_array()
            .ok_or_else(|| bad("wall IDs absent"))?;
        if ids.len() != levels.len() || half <= 0. || height <= 0. {
            return Err(bad("wall level or extent mismatch"));
        }
        for (id, level) in ids.iter().zip(levels) {
            let id = id.as_str().ok_or_else(|| bad("wall ID"))?;
            lo[2] = base + number(level)?;
            hi[2] = lo[2] + height;
            if want.insert(id.to_owned(), (lo, hi)).is_some() {
                return Err(bad("duplicate baked wall ID"));
            }
        }
    }
    if want.is_empty() {
        return Err(bad("no planned walls"));
    }
    fs::create_dir(out).map_err(|_| bad("new isolated wall destination required"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("isolated wall path"))?;
    json_new(&dir.join("agent-candidate.json"), candidate)?;
    json_new(&dir.join("agent-binding.json"), binding)?;
    json_new(&dir.join("editable.blueprint.json"), &candidate["graph"])?;
    let batch = dir.join("level-bake.json");
    json_new(&batch, plan)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native pin changed"));
    }
    let next = dir.join("master.checkpoint.json");
    let receipt = execute_stage_kind(native, &dir, &batch, None, &next, 0, true)?;
    let expected_outputs = plan["outputs"]
        .as_array()
        .ok_or_else(|| bad("level outputs"))?
        .iter()
        .map(|p| json!({"node":p["node"],"port":"list","body_ids":p["body_ids"]}))
        .collect::<Vec<_>>();
    if receipt["ok"] != true
        || receipt["outputs"] != json!(expected_outputs)
        || receipt["schema"] != "tomo.cli.level-bake-receipt/1"
        || receipt["base_revision"] != 0
        || receipt["revision"] != 1
        || receipt["created_body_count"] != want.len()
        || receipt["associative_graph_persisted"] != false
    {
        return Err(bad("native level bake receipt mismatch"));
    }
    let (sha, ids, actual) = archive(&next, 1)?;
    if ids.len() != want.len()
        || want.iter().any(|(k, (l, h))| {
            !actual.get(k).is_some_and(|(a, b)| {
                (0..3).all(|i| (l[i] - a[i]).abs() <= 1e-9 && (h[i] - b[i]).abs() <= 1e-9)
            })
        })
    {
        return Err(bad("baked wall bounds or identity mismatch"));
    }
    let result = json!({"schema":"tomoai.agent-isolated-draft/1","state":"native_wall_blueprint_verified","binding":binding,"checkpoint_sha256":sha,"native_receipt":receipt,"verified_wall_count":want.len(),"actual_geometry_generated":true,"live_associative_document_update_implemented":false,"project_write_authorized":false,"live_desktop_verified":false,"independent_step_readback_measured":false});
    json_new(&dir.join("agent-draft-result.json"), &result)?;
    Ok(result)
}

pub(crate) mod parametric_delta;
pub use parametric_delta::{component_refinement, component_split, recover_agent_assembly};

/// Apply only a locally rederived PDF line plan in a new isolated checkpoint.
pub(crate) fn run_local_pdf_lines(
    review: &crate::local_pdf_drawing::PdfPageReview,
    args: &Value,
    proposal: &Value,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let plan = crate::local_pdf_drawing::call(review, args)?;
    if &plan != proposal
        || plan["schema"] != "tomoai.local-pdf-reference-plan/1"
        || !out.is_absolute()
        || !native.is_absolute()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad("unbound local PDF native line plan"));
    }
    fs::create_dir(out).map_err(|_| bad("fresh isolated PDF line destination required"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("PDF line destination"))?;
    let batch = dir.join("lines.batch.json");
    let cp = dir.join("master.checkpoint.json");
    json_new(&dir.join("plan.json"), &plan)?;
    json_new(&batch, &plan["native_batch"])?;
    execute_stage(native, &dir, &batch, None, &cp, 0)?;
    let raw = read_bounded(&cp, MAX_CP)?;
    let value: Value =
        serde_json::from_slice(&raw).map_err(|_| bad("PDF native checkpoint decode"))?;
    let rows = plan["native_batch"]["commands"]
        .as_array()
        .ok_or_else(|| bad("PDF native lines absent"))?;
    let current = value["current"]
        .as_array()
        .ok_or_else(|| bad("PDF native current rows"))?;
    if value["revision"] != rows.len() || current.len() != rows.len() {
        return Err(bad("PDF native line inventory differs"));
    }
    for row in rows {
        let line = current
            .iter()
            .filter_map(|i| {
                i.as_u64()
                    .and_then(|i| value["snapshots"].as_array()?.get(i as usize))
            })
            .find(|v| v["id"] == row["id"])
            .ok_or_else(|| bad("PDF native line ID absent"))?;
        if line["kind"] != "line"
            || triple(&line["start"])? != xyz(&row["start"])?
            || triple(&line["end"])? != xyz(&row["end"])?
        {
            return Err(bad("PDF native line endpoints differ"));
        }
    }
    let raw_sha = digest(&raw);
    let mut result = json!({"schema":"tomoai.local-pdf-native-lines/1","state":"isolated_native_reference_lines_verified","source_sha256":review.source_sha256,"page":review.page,"checkpoint_sha256":raw_sha,"revision":rows.len(),"reference_lines_checkpoint":{"path":cp,"sha256":raw_sha,"revision":rows.len()},"actual_editable_line_count":rows.len(),"actual_geometry_generated":true,"scale_verified":false,"project_write_authorized":false,"three_dimensional_model":false,"append_eligible":false});
    json_new(&dir.join("reference-lines-result.json"), &result)?;
    // Add the existing verified curves as authored roots; do not recreate geometry.
    use crate::native_reference_document::{
        author_loose_reference_checkpoint, LooseReferenceRoot, ReferenceEntityKind,
    };
    let roots = rows
        .iter()
        .map(|r| LooseReferenceRoot {
            entity_id: r["id"]
                .as_str()
                .expect("locally compiled line ID")
                .to_owned(),
            kind: ReferenceEntityKind::Curve,
            layer_label: format!("PDF page {}", review.page),
            layer_rgb: None,
        })
        .collect::<Vec<_>>();
    match author_loose_reference_checkpoint(
        &cp,
        &raw_sha,
        rows.len() as u64,
        &roots,
        native,
        pin,
        &dir.join("authored"),
    ) {
        Ok(authored) => {
            result["native_checkpoint"] = authored["native_checkpoint"].clone();
            result["checkpoint_sha256"] = authored["native_checkpoint"]["sha256"].clone();
            result["revision"] = authored["native_checkpoint"]["revision"].clone();
            result["authored_reference"] = authored;
            result["append_eligible"] = json!(true);
        }
        Err(e) => {
            result["authoring_fault"] = json!(e);
        }
    }
    json_new(&dir.join("result.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod local_source_json_streaming_tests {
    use super::*;
    #[test]
    fn streamed_source_publication_and_reader_preserve_exact_bytes_and_pin() {
        let dir = std::env::temp_dir().join(format!(
            "tomoai-source-stream-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("source.json");
        let value = json!({"schema":"source","records":(0..1024).map(|i|json!({"id":i,"xy":[i as f64*0.1,-0.0000001],"layer":"native"})).collect::<Vec<_>>()});
        let bytes = serde_json::to_vec(&value).unwrap();
        let expected = digest(&bytes);
        assert_eq!(
            write_source_json(&path, &value, true).unwrap(),
            Some(expected.clone())
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let (actual, pin, n) = read_source_json(&path, Some(&expected)).unwrap();
        assert_eq!(actual, value);
        assert_eq!(pin, expected);
        assert_eq!(n, bytes.len() as u64);
        let streamed = read_source_json_with_buffer(&path, Some(&expected), false, 0).unwrap();
        assert_eq!(streamed, (actual, pin, n));
        assert!(read_source_json_with_buffer(&path, Some("wrong"), false, 0).is_err());
        assert_eq!(read_source_index_json(&path, &expected).unwrap(), value);
        assert!(read_source_json(&path, Some("wrong")).is_err());
        assert!(write_source_json(&path, &value, true).is_err());
        // Preserve strict native page index duplicate-key handling even
        // while allowing the index to describe arbitrarily many pages.
        fs::write(&path, br#"{"pages":[],"pages":[]}"#).unwrap();
        let pin = digest_file(&path, u64::MAX).unwrap();
        assert!(read_source_index_json(&path, &pin).is_err());
        fs::write(&path, b"{").unwrap();
        assert!(read_source_json(&path, None).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
