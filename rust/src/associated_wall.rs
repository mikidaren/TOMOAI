//! Bounded offline wall association, not a desktop/GUI or a project write.
//! A successor is one no-clobber artifact: native history and Blueprint state
//! are in the same bytes. The caller supplies a trusted predecessor claim.
use crate::{
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const SCHEMA: &str = "tomoai.associated-wall/1";
const CP_CAP: usize = 64 * 1024 * 1024;
const ARCHIVE_CAP: usize = 2 * CP_CAP + 1024 * 1024;
const MAX_EVENTS: usize = 64;
const NATIVE_WALL: &str = "tomo.cli.wall-thickness/1";
const TOL: f64 = 1e-9;
static SEQ: AtomicU64 = AtomicU64::new(0);
type Hashes = BTreeMap<String, String>;

fn fault(msg: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, msg)
}
fn stale() -> Fault {
    Fault::new(
        ErrorCode::Stale,
        "wrong document, incarnation, or predecessor bytes",
    )
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn good_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn good_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':' | b'.'))
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s != "00000000-0000-0000-0000-000000000000"
        && s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
            }
        })
}
fn array(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(|| fault("named row array missing"))
}
fn id(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| good_id(s))
        .ok_or_else(|| fault("invalid owner/geometry identifier"))
}
fn ints<const N: usize>(v: &Value) -> Result<[i64; N]> {
    let rows = array(v)?;
    if rows.len() != N {
        return Err(fault("integer vector arity"));
    }
    let mut out = [0; N];
    for (a, b) in out.iter_mut().zip(rows) {
        *a = mm(b)?;
    }
    Ok(out)
}
fn mm(v: &Value) -> Result<i64> {
    v.as_i64()
        .filter(|x| x.unsigned_abs() <= 1_000_000)
        .ok_or_else(|| fault("bounded integer mm required"))
}
fn m(x: i64) -> f64 {
    (x as f64) / 1000.
}
fn xyz(v: &Value) -> Result<[f64; 3]> {
    let get = |k| {
        v[k].as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| fault("nonfinite point"))
    };
    Ok([get("x")?, get("y")?, get("z")?])
}

#[derive(Debug, Clone)]
pub struct NativeWallCli {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallArchiveClaim {
    pub document_id: String,
    pub incarnation: String,
    pub epoch: u64,
    pub native_revision: u64,
    pub archive_sha256: String,
    pub model_calls: u64,
    pub live_desktop_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WallAction {
    SetThickness { control_key: String, to_mm: i64 },
    Undo,
    Redo,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    node: String,
    min: i64,
    max: i64,
    seed: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wall {
    body: String,
    control: String,
    negative_face: String,
    positive_face: String,
    doc_object: Option<String>,
    center_mm: i64,
    length_mm: i64,
    height_mm: i64,
    start_mm: [i64; 3],
    end_mm: [i64; 3],
    pose: Value,
    topology: Value,
    seed_hash: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    control: String,
    from: i64,
    to: i64,
    before: Hashes,
    after: Hashes,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    schema: String,
    document_id: String,
    incarnation: String,
    epoch: u64,
    native_pin: String,
    seed_cursor: usize,
    seed_revision: u64,
    controls: BTreeMap<String, Control>,
    walls: Vec<Wall>,
    graph: Value,
    graph_shape: String,
    native_checkpoint: String,
    events: Vec<Event>,
    applied: usize,
}

fn read(p: &Path, cap: usize) -> Result<Vec<u8>> {
    let mut f = File::open(p).map_err(|e| fault(format!("file unavailable: {e}")))?;
    let meta = f.metadata().map_err(|_| fault("file type"))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > cap as u64 {
        return Err(fault("file size/type outside bound"));
    }
    let mut b = Vec::new();
    (&mut f)
        .take(cap as u64 + 1)
        .read_to_end(&mut b)
        .map_err(|_| fault("file read failed"))?;
    if b.is_empty() || b.len() > cap {
        return Err(fault("file byte cap"));
    }
    Ok(b)
}
struct Stage(PathBuf);
impl Stage {
    fn make(dest: &Path) -> Result<Self> {
        if !dest.is_absolute() || dest.file_name().is_none() || dest.exists() {
            return Err(fault("fresh absolute output path required"));
        }
        let parent = dest
            .parent()
            .ok_or_else(|| fault("output parent"))?
            .canonicalize()
            .map_err(|_| fault("output parent must exist"))?;
        for _ in 0..16 {
            let p = parent.join(format!(
                ".tomoai-wall-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&p) {
                Ok(_) => return Ok(Self(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(fault(format!("stage directory: {e}"))),
            }
        }
        Err(fault("no unique staging directory"))
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn new_file(p: &Path, b: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|_| fault("cannot create exclusive stage file"))?;
    f.write_all(b)
        .and_then(|_| f.sync_all())
        .map_err(|_| fault("stage write failed"))
}
impl NativeWallCli {
    fn run(&self, args: &[&str]) -> Result<Value> {
        let cp = self
            .path
            .canonicalize()
            .map_err(|_| fault("native executable missing"))?;
        if !self.path.is_absolute()
            || !good_sha(&self.sha256)
            || digest(&read(&cp, 256 * 1024 * 1024)?) != self.sha256
        {
            return Err(fault("native executable pin mismatch"));
        }
        let p = Command::new(&cp)
            .args(args)
            .output()
            .map_err(|e| fault(format!("native CLI launch: {e}")))?;
        if !p.status.success() {
            let b = if p.stderr.is_empty() {
                &p.stdout
            } else {
                &p.stderr
            };
            return Err(fault(format!(
                "native CLI refused: {}",
                String::from_utf8_lossy(&b[..b.len().min(4096)])
            )));
        }
        strict_json_bounded_depth(&p.stdout, 2 * 1024 * 1024, 32)
            .map_err(|_| fault("invalid native response"))
    }
}
fn path(p: &Path) -> Result<&str> {
    p.to_str().ok_or_else(|| fault("non-UTF8 file path"))
}

struct Cp {
    revision: u64,
    cursor: usize,
    history_len: usize,
    rows: BTreeMap<String, Value>,
    document: Option<Value>,
}
fn decode_cp(s: &str) -> Result<Cp> {
    let v = strict_json_bounded_depth(s.as_bytes(), CP_CAP, 32)
        .map_err(|_| fault("invalid native checkpoint"))?;
    if !matches!(
        v["schema"].as_str(),
        Some(
            "tomo.session-history/1"
                | "tomo.session-history/2"
                | "tomo.session-history/3"
                | "tomo.session-history/4"
                | "tomo.session-history/5"
                | "tomo.session-history/6"
        )
    ) {
        return Err(fault("checkpoint schema"));
    }
    let cursor = v["cursor"]
        .as_u64()
        .and_then(|i| usize::try_from(i).ok())
        .ok_or_else(|| fault("native cursor"))?;
    let revision = v["revision"]
        .as_u64()
        .ok_or_else(|| fault("native revision"))?;
    let history = array(&v["edits"])?;
    let applied = history
        .get(..cursor)
        .ok_or_else(|| fault("native cursor outside history"))?;
    let snaps = array(&v["snapshots"])?;
    let mut rows = BTreeMap::new();
    for i in array(&v["current"])? {
        let index = i
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| fault("snapshot index"))?;
        let row = snaps.get(index).ok_or_else(|| fault("snapshot missing"))?;
        let key = if row["kind"] == "body" {
            let text = row["archive"]
                .as_str()
                .ok_or_else(|| fault("native body archive missing"))?;
            let parsed: Value =
                serde_json::from_str(text).map_err(|_| fault("native body parse"))?;
            id(&parsed["id"])?.to_owned()
        } else {
            id(&row["id"])?.to_owned()
        };
        if rows.insert(key, row.clone()).is_some() {
            return Err(fault("duplicate native root"));
        }
    }
    let document = applied
        .iter()
        .rev()
        .find_map(|r| r.get("document").cloned());
    Ok(Cp {
        revision,
        cursor,
        history_len: history.len(),
        rows,
        document,
    })
}
impl Cp {
    fn raw(&self, id: &str) -> Result<&str> {
        self.rows
            .get(id)
            .and_then(|r| r["archive"].as_str())
            .ok_or_else(|| fault("bound wall is not a live native body"))
    }
    fn body(&self, id: &str) -> Result<Value> {
        serde_json::from_str(self.raw(id)?).map_err(|_| fault("wall BRep parse"))
    }
    fn owner(&self, id0: &str) -> Result<Option<String>> {
        let Some(d) = &self.document else {
            return Ok(None);
        };
        let mut out = None;
        for obj in array(&d["objects"])? {
            if obj["owner"]["kind"] == "model"
                && obj["geometry"]["kind"] == "session_entity"
                && obj["geometry"]["id"] == id0
            {
                let uuid_ = id(&obj["id"])?;
                if !uuid(uuid_) || out.replace(uuid_.to_owned()).is_some() {
                    return Err(fault("duplicate or invalid authored owner"));
                }
            }
        }
        out.map(Some)
            .ok_or_else(|| fault("missing authored wall root"))
    }
}

fn graph_nodes(
    graph: &mut Value,
    controls: &BTreeMap<String, Control>,
    values: Option<&BTreeMap<String, i64>>,
) -> Result<()> {
    let nodes = graph["nodes"]
        .as_array_mut()
        .ok_or_else(|| fault("Blueprint node list"))?;
    let mut found = BTreeSet::new();
    for n in nodes {
        let name = id(&n["id"])?.to_owned();
        if let Some((key, c)) = controls.iter().find(|(_, c)| c.node == name) {
            if !found.insert(key.clone())
                || n["kind"] != "input.float_slider"
                || n["params"]["value"]["kind"] != "Float"
                || n["params"]["min"]["value"].as_f64() != Some(c.min as f64)
                || n["params"]["max"]["value"].as_f64() != Some(c.max as f64)
            {
                return Err(fault("unbound or altered Blueprint control"));
            }
            if let Some(vals) = values {
                if n["params"]["value"]["value"].as_f64() != Some(vals[key] as f64) {
                    return Err(fault("Blueprint/native old thickness disagree"));
                }
            }
            n["params"]["value"]["value"] = json!(0.);
        }
    }
    if found.len() != controls.len() {
        return Err(fault("missing Blueprint control node"));
    }
    Ok(())
}
fn graph_digest(
    graph: &Value,
    controls: &BTreeMap<String, Control>,
    values: Option<&BTreeMap<String, i64>>,
) -> Result<String> {
    let mut g = graph.clone();
    graph_nodes(&mut g, controls, values)?;
    Ok(digest(g.to_string().as_bytes()))
}
fn slider(graph: &mut Value, node: &str, value: i64) -> Result<()> {
    let n = graph["nodes"]
        .as_array_mut()
        .and_then(|ns| ns.iter_mut().find(|n| n["id"] == node))
        .ok_or_else(|| fault("missing bound slider"))?;
    n["params"]["value"]["value"] = json!(value as f64);
    Ok(())
}

fn topology(v: &Value) -> Result<Value> {
    if v["schema"] != "tomo.brep/2"
        || array(&v["shells"])?.len() != 1
        || v["shells"][0]["kind"] != "outer"
    {
        return Err(fault("wall is not one native outer shell"));
    }
    let mut topo = serde_json::Map::new();
    for (table, count) in [
        ("shells", 1),
        ("faces", 6),
        ("loops", 6),
        ("coedges", 24),
        ("edges", 12),
        ("vertices", 8),
    ] {
        let rows = array(&v[table])?;
        if rows.len() != count {
            return Err(fault("wall is not an unperforated rectangular sweep"));
        }
        let ids = rows
            .iter()
            .map(|r| id(&r["id"]))
            .collect::<Result<Vec<_>>>()?;
        if ids.iter().collect::<BTreeSet<_>>().len() != count {
            return Err(fault("duplicate native topology id"));
        }
        topo.insert(table.into(), json!(ids));
    }
    if array(&v["edges"])?
        .iter()
        .any(|e| e["curve"]["kind"] != "line")
        || array(&v["faces"])?
            .iter()
            .any(|f| f["surface"]["kind"] != "plane" || f["inner_loops"] != json!([]))
    {
        return Err(fault("wall analytic supports/masters not admitted"));
    }
    Ok(Value::Object(topo))
}
fn sides(v: &Value) -> Result<[String; 2]> {
    let mut out = [None, None];
    for f in array(&v["faces"])? {
        let n = xyz(&f["surface"]["frame"]["normal"])?;
        if n[0].abs() != 1. || n[1] != 0. || n[2] != 0. {
            continue;
        }
        let sign = match f["orientation"].as_str() {
            Some("forward") => 1.,
            Some("reversed") => -1.,
            _ => return Err(fault("face orientation")),
        };
        let s = usize::from(n[0] * sign > 0.);
        if out[s].replace(id(&f["id"])?.to_owned()).is_some() {
            return Err(fault("ambiguous wall side"));
        }
    }
    let [Some(lo), Some(hi)] = out else {
        return Err(fault("missing opposed local X supports"));
    };
    Ok([lo, hi])
}
fn check_wall(w: &Wall, thick: i64, v: &Value) -> Result<()> {
    if v["id"] != w.body
        || v["placement"] != w.pose
        || topology(v)? != w.topology
        || sides(v)? != [w.negative_face.clone(), w.positive_face.clone()]
        || thick <= 0
        || thick % 2 != 0
    {
        return Err(fault("wall body, pose or owned supports changed"));
    }
    let xlo = m(w.center_mm - thick / 2);
    let xhi = m(w.center_mm + thick / 2);
    let mut seen = BTreeSet::new();
    for r in array(&v["vertices"])? {
        let p = xyz(&r["position"])?;
        let mut corner = 0;
        for (i, (lo, hi)) in [(xlo, xhi), (0., m(w.height_mm)), (0., m(w.length_mm))]
            .into_iter()
            .enumerate()
        {
            if p[i] == hi {
                corner |= 1 << i;
            } else if p[i] != lo {
                return Err(fault(
                    "native support/corner no longer matches exact mm recipe",
                ));
            }
        }
        seen.insert(corner);
    }
    if seen.len() != 8 {
        return Err(fault("missing wall box corners"));
    }
    for f in array(&v["faces"])? {
        if f["id"] == w.negative_face || f["id"] == w.positive_face {
            let want = if f["id"] == w.negative_face { xlo } else { xhi };
            if xyz(&f["surface"]["frame"]["origin"])?[0] != want {
                return Err(fault("local support plane has moved off center gauge"));
            }
        }
    }
    let o = xyz(&v["placement"]["origin"])?;
    let x = xyz(&v["placement"]["x_axis"])?;
    let y = xyz(&v["placement"]["y_axis"])?;
    let z = xyz(&v["placement"]["normal"])?;
    let rail: [f64; 3] = std::array::from_fn(|i| m(w.end_mm[i] - w.start_mm[i]) / m(w.length_mm));
    if z != rail || x != [-rail[1], rail[0], 0.] || y != [0., 0., 1.] {
        return Err(fault("wall pose not the recipe cardinal orthogonal frame"));
    }
    for (along, end) in [(0., w.start_mm), (m(w.length_mm), w.end_mm)] {
        if (0..3).any(|i| (o[i] + x[i] * m(w.center_mm) + z[i] * along - m(end[i])).abs() > TOL) {
            return Err(fault("native centerline left its recipe endpoints"));
        }
    }
    Ok(())
}

// Do not treat a caller-supplied agent-looking receipt as the compiler output.
fn verify_recipe(candidate: &Value) -> Result<()> {
    let controls = array(&candidate["controls"])?;
    let bindings = array(&candidate["wall_bindings"])?;
    if !(1..=8).contains(&controls.len()) || !(1..=8).contains(&bindings.len()) {
        return Err(fault("wall recipe count outside the compiler bounds"));
    }
    let mut walls = Vec::with_capacity(bindings.len());
    for b in bindings {
        let node = id(&b["slider_node"])?;
        let key = node
            .strip_prefix("thickness-")
            .filter(|key| controls.iter().any(|v| v["key"] == *key))
            .ok_or_else(|| fault("foreign recipe slider"))?;
        walls.push(
            json!({"key":b["wall_key"],"start_mm":b["centerline_start_mm"],
            "end_mm":b["centerline_end_mm"],"base_mm":b["base_mm"],"height_mm":b["height_mm"],
            "thickness_key":key,"levels_mm":b["levels_mm"]}),
        );
    }
    let input = json!({"schema":"tomoai.parametric-wall-blueprint/1","name":candidate["graph"]["name"],
        "thickness_controls":controls,"walls":walls});
    let actual = crate::parametric_wall_blueprint::prepare(input.to_string().as_bytes())?;
    if actual != *candidate {
        return Err(fault("Blueprint does not match the bound typed recipe"));
    }
    Ok(())
}

fn selection_hashes(cp: &Cp, ids: &BTreeSet<String>) -> Result<Hashes> {
    ids.iter()
        .map(|id| Ok((id.clone(), digest(cp.raw(id)?.as_bytes()))))
        .collect()
}
fn context(native: &NativeWallCli, cp_path: &Path, cp: &Cp, walls: &[Wall]) -> Result<()> {
    let rev = cp.revision.to_string();
    let mut args = vec![
        "kernel",
        "context",
        path(cp_path)?,
        "--expect-revision",
        &rev,
    ];
    for w in walls {
        args.extend(["--entity-id", w.body.as_str()]);
    }
    let r = native.run(&args)?;
    let rows = array(&r["requested_entities"])?;
    if r["revision"].as_u64() != Some(cp.revision) || rows.len() != walls.len() {
        return Err(fault("native context binding mismatch"));
    }
    for (w, row) in walls.iter().zip(rows) {
        if row["entity_id"] != w.body
            || row["kind"] != "body"
            || row["kernel_geometry_locked"] != false
            || row["document_object_id"].as_str() != w.doc_object.as_deref()
            || (w.doc_object.is_some() && row["document_visibility"] != true)
        {
            return Err(Fault::new(
                ErrorCode::SelectionLocked,
                "wall owner hidden/locked or no longer bound",
            ));
        }
    }
    Ok(())
}
fn coverage(walls: &[Wall], s: &str) -> BTreeSet<String> {
    walls
        .iter()
        .filter(|w| w.control == s)
        .map(|w| w.body.clone())
        .collect()
}
fn state(a: &Archive) -> Result<(BTreeMap<String, i64>, Hashes)> {
    if !matches!(a.walls.len(), 1..=64)
        || a.controls.is_empty()
        || a.controls.len() > 8
        || a.events.len() > MAX_EVENTS
        || a.applied > a.events.len()
        || a.schema != SCHEMA
        || !uuid(&a.document_id)
        || !uuid(&a.incarnation)
        || a.document_id == a.incarnation
        || !good_sha(&a.native_pin)
    {
        return Err(fault("invalid association envelope"));
    }
    let mut values = a
        .controls
        .iter()
        .map(|(k, c)| (k.clone(), c.seed))
        .collect::<BTreeMap<_, _>>();
    let mut bodies = a
        .walls
        .iter()
        .map(|w| (w.body.clone(), w.seed_hash.clone()))
        .collect::<Hashes>();
    if bodies.len() != a.walls.len()
        || a.walls
            .iter()
            .any(|w| !a.controls.contains_key(&w.control) || !good_sha(&w.seed_hash))
    {
        return Err(fault("duplicate/foreign wall binding"));
    }
    let mut at = (values.clone(), bodies.clone());
    for (i, e) in a.events.iter().enumerate() {
        let c = a
            .controls
            .get(&e.control)
            .ok_or_else(|| fault("foreign wall event"))?;
        let ids = coverage(&a.walls, &e.control);
        if ids.is_empty()
            || values[&e.control] != e.from
            || e.from == e.to
            || e.to % 2 != 0
            || !(c.min..=c.max).contains(&e.to)
            || e.before.keys().cloned().collect::<BTreeSet<_>>() != ids
            || e.after.keys().cloned().collect::<BTreeSet<_>>() != ids
            || ids.iter().any(|k| {
                bodies[k] != e.before[k] || e.before[k] == e.after[k] || !good_sha(&e.after[k])
            })
        {
            return Err(fault("invalid wall history chain"));
        }
        values.insert(e.control.clone(), e.to);
        bodies.extend(e.after.clone());
        if i + 1 == a.applied {
            at = (values.clone(), bodies.clone());
        }
    }
    Ok(at)
}
fn validate(a: &Archive, cp: &Cp) -> Result<BTreeMap<String, i64>> {
    let (vals, hashes) = state(a)?;
    if a.seed_revision.checked_add(a.epoch) != Some(cp.revision)
        || a.seed_cursor.checked_add(a.applied) != Some(cp.cursor)
        || a.seed_cursor.checked_add(a.events.len()) != Some(cp.history_len)
        || graph_digest(&a.graph, &a.controls, Some(&vals))? != a.graph_shape
    {
        return Err(fault("native/Blueprint association history disagrees"));
    }
    for w in &a.walls {
        if digest(cp.raw(&w.body)?.as_bytes()) != hashes[&w.body]
            || cp.owner(&w.body)? != w.doc_object
        {
            return Err(fault("bound owner or BRep bytes disagree"));
        }
        check_wall(w, vals[&w.control], &cp.body(&w.body)?)?;
    }
    Ok(vals)
}
fn claim(a: &Archive, revision: u64, bytes: &[u8]) -> WallArchiveClaim {
    WallArchiveClaim {
        document_id: a.document_id.clone(),
        incarnation: a.incarnation.clone(),
        epoch: a.epoch,
        native_revision: revision,
        archive_sha256: digest(bytes),
        model_calls: 0,
        live_desktop_verified: false,
    }
}
fn publish(a: &Archive, cp: &Cp, stage: &Stage, dest: &Path) -> Result<WallArchiveClaim> {
    validate(a, cp)?;
    let b = serde_json::to_vec(a).map_err(|_| fault("wall envelope encoding"))?;
    if b.len() > ARCHIVE_CAP {
        return Err(fault("wall envelope byte cap"));
    }
    let temp = stage.file("publish.json");
    new_file(&temp, &b)?;
    let resolved = stage
        .0
        .parent()
        .ok_or_else(|| fault("staged output parent"))?
        .join(dest.file_name().ok_or_else(|| fault("output file name"))?);
    fs::hard_link(&temp, resolved)
        .map_err(|_| fault("no-clobber native wall archive publication failed"))?;
    Ok(claim(a, cp.revision, &b))
}

/// Admit only the declarative Blueprint and matching genuine fresh level-bake
/// archive. The digest claim must be kept by the owning host, not inferred
/// from untrusted input at the next step.
pub fn seal(
    candidate: &Value,
    bake_receipt: &Value,
    checkpoint: &str,
    document_id: &str,
    incarnation: &str,
    native: &NativeWallCli,
    destination: &Path,
) -> Result<WallArchiveClaim> {
    let plan = &candidate["native_bake_plan"];
    if candidate["schema"] != "tomoai.parametric-wall-blueprint-plan/1"
        || candidate["execution_authorized"] != false
        || candidate["actual_geometry_generated"] != false
        || plan["schema"] != "tomo.cli.level-bake/1"
        || plan["expected_revision"] != 0
        || bake_receipt["schema"] != "tomo.cli.level-bake-receipt/1"
        || bake_receipt["ok"] != true
        || bake_receipt["base_revision"] != 0
        || bake_receipt["revision"] != 1
        || bake_receipt["associative_graph_persisted"] != false
    {
        return Err(fault("explicit fresh native level-bake receipt required"));
    }
    verify_recipe(candidate)?;
    let cp = decode_cp(checkpoint)?;
    if cp.revision != 1 || cp.cursor != 1 || cp.history_len != 1 {
        return Err(fault("fresh accepted bake cursor required"));
    }
    let mut controls = BTreeMap::new();
    for row in array(&candidate["controls"])? {
        let key = id(&row["key"])?;
        let (min, max, seed) = (
            mm(&row["min_mm"])?,
            mm(&row["max_mm"])?,
            mm(&row["value_mm"])?,
        );
        if !(20..=1000).contains(&min)
            || !(20..=1000).contains(&max)
            || min >= max
            || !(min..=max).contains(&seed)
            || seed % 2 != 0
            || controls
                .insert(
                    key.to_owned(),
                    Control {
                        node: format!("thickness-{key}"),
                        min,
                        max,
                        seed,
                    },
                )
                .is_some()
        {
            return Err(fault(
                "wall controls not compatible with native thickness grid",
            ));
        }
    }
    let graph = candidate["graph"].clone();
    let vals = controls
        .iter()
        .map(|(k, c)| (k.clone(), c.seed))
        .collect::<BTreeMap<_, _>>();
    let graph_shape = graph_digest(&graph, &controls, Some(&vals))?;
    let approvals = array(&bake_receipt["outputs"])?;
    let planned = array(&plan["outputs"])?;
    let binds = array(&candidate["wall_bindings"])?;
    if approvals.len() != binds.len() || planned.len() != binds.len() {
        return Err(fault("incomplete Blueprint output binding"));
    }
    let mut walls = Vec::new();
    for ((b, p), r) in binds.iter().zip(planned).zip(approvals) {
        if b["stack_node"] != p["node"]
            || b["body_ids"] != p["body_ids"]
            || *r != json!({"node":p["node"],"port":"list","body_ids":p["body_ids"]})
        {
            return Err(fault("node/list output and native receipt disagree"));
        }
        let ctl = controls
            .iter()
            .find(|(_, v)| b["slider_node"] == v.node)
            .ok_or_else(|| fault("foreign slider"))?
            .0;
        let c = &controls[ctl];
        let key = id(&b["wall_key"])?;
        if b["wall_node"] != format!("wall-{key}")
            || b["stack_node"] != format!("stack-{key}")
            || b["thickness_mm"] != c.seed
        {
            return Err(fault("wall recipe mismatch"));
        }
        let a = ints::<2>(&b["centerline_start_mm"])?;
        let z = ints::<2>(&b["centerline_end_mm"])?;
        let (dx, dy) = (z[0] - a[0], z[1] - a[1]);
        let length = match (dx, dy) {
            (d, 0) | (0, d) if d != 0 => d.abs(),
            _ => return Err(fault("noncardinal recipe wall")),
        };
        let (height_mm, base) = (mm(&b["height_mm"])?, mm(&b["base_mm"])?);
        let levels = array(&b["levels_mm"])?;
        let ids = array(&b["body_ids"])?;
        if ids.len() != levels.len()
            || !(1..=16).contains(&ids.len())
            || walls.len() + ids.len() > 64
        {
            return Err(fault("wall output cardinality"));
        }
        for (ix, (v, level)) in ids.iter().zip(levels).enumerate() {
            let body = id(v)?.to_owned();
            if body != format!("wall-{key}-level-{ix:02}") {
                return Err(fault("unexpected baked wall identity"));
            }
            let elevation = base + mm(level)?;
            let native_body = cp.body(&body)?;
            let [negative_face, positive_face] = sides(&native_body)?;
            let w = Wall {
                body,
                control: ctl.clone(),
                negative_face,
                positive_face,
                doc_object: cp.owner(id(v)?)?,
                center_mm: c.seed / 2,
                length_mm: length,
                height_mm,
                start_mm: [a[0], a[1], elevation],
                end_mm: [z[0], z[1], elevation],
                pose: native_body["placement"].clone(),
                topology: topology(&native_body)?,
                seed_hash: digest(cp.raw(id(v)?)?.as_bytes()),
            };
            check_wall(&w, c.seed, &native_body)?;
            walls.push(w);
        }
    }
    if cp.rows.len() != walls.len()
        || bake_receipt["created_body_count"].as_u64() != Some(walls.len() as u64)
    {
        return Err(fault("fresh bake contains unbound bodies"));
    }
    let a = Archive {
        schema: SCHEMA.into(),
        document_id: document_id.into(),
        incarnation: incarnation.into(),
        epoch: 0,
        native_pin: native.sha256.clone(),
        seed_cursor: cp.cursor,
        seed_revision: cp.revision,
        controls,
        walls,
        graph,
        graph_shape,
        native_checkpoint: checkpoint.into(),
        events: vec![],
        applied: 0,
    };
    validate(&a, &cp)?;
    let stage = Stage::make(destination)?;
    let old = stage.file("old.json");
    new_file(&old, checkpoint.as_bytes())?;
    context(native, &old, &cp, &a.walls)?;
    publish(&a, &cp, &stage, destination)
}

/// Apply one confirmed file operation in an isolated logical document. The
/// exact expected claim comes from the caller's prior read/owning session.
/// Does not replace any active pointer or assert GUI / shared-host authority.
pub fn advance(
    source: &Path,
    expected: &WallArchiveClaim,
    action: WallAction,
    native: &NativeWallCli,
    destination: &Path,
) -> Result<WallArchiveClaim> {
    let previous = read(source, ARCHIVE_CAP)?;
    if digest(&previous) != expected.archive_sha256 {
        return Err(stale());
    }
    let wire = strict_json_bounded_depth(&previous, ARCHIVE_CAP, 32)
        .map_err(|_| fault("invalid wall envelope"))?;
    if !wire.is_object() {
        return Err(fault("named wall envelope required"));
    }
    let mut a: Archive =
        serde_json::from_value(wire).map_err(|_| fault("invalid wall envelope fields"))?;
    let cp = decode_cp(&a.native_checkpoint)?;
    if claim(&a, cp.revision, &previous) != *expected || native.sha256 != a.native_pin {
        return Err(stale());
    }
    let values = validate(&a, &cp)?;
    let (control, from, to, is_set) = match &action {
        WallAction::SetThickness { control_key, to_mm } => {
            let c = a
                .controls
                .get(control_key)
                .ok_or_else(|| fault("unknown bound slider"))?;
            let from = values[control_key];
            if *to_mm % 2 != 0
                || !(c.min..=c.max).contains(to_mm)
                || *to_mm == from
                || a.applied >= MAX_EVENTS
            {
                return Err(fault(
                    "wall value outside supported grid/range, unchanged or history exhausted",
                ));
            }
            (control_key.clone(), from, *to_mm, true)
        }
        WallAction::Undo => {
            let e = a
                .applied
                .checked_sub(1)
                .and_then(|i| a.events.get(i))
                .ok_or_else(|| fault("no association event to undo"))?;
            (e.control.clone(), e.to, e.from, false)
        }
        WallAction::Redo => {
            let e = a
                .events
                .get(a.applied)
                .ok_or_else(|| fault("no association event to redo"))?;
            (e.control.clone(), e.from, e.to, false)
        }
    };
    if values[&control] != from {
        return Err(fault("wall event old value mismatch"));
    }
    let rows = a
        .walls
        .iter()
        .filter(|w| w.control == control)
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return Err(fault("no native walls affected by slider"));
    }
    let ids = coverage(&a.walls, &control);
    let old_hashes = selection_hashes(&cp, &ids)?;
    let stage = Stage::make(destination)?;
    let old = stage.file("old.json");
    let next = stage.file("next.json");
    let plan = stage.file("plan.json");
    new_file(&old, a.native_checkpoint.as_bytes())?;
    context(native, &old, &cp, &a.walls)?;
    let response = if is_set {
        let edits=rows.into_iter().map(|w|json!({"body":w.body,"axis":"x","negative_face":w.negative_face,
            "positive_face":w.positive_face,"center_local_mm":w.center_mm,"from_mm":from,"to_mm":to})).collect::<Vec<_>>();
        let decoded = json!({"schema":NATIVE_WALL,"expected_revision":cp.revision,"edits":edits});
        let b = decoded.to_string();
        if b.len() > 16 * 1024 {
            return Err(fault("wall edit plan exceeds native limit"));
        }
        new_file(&plan, b.as_bytes())?;
        native.run(&[
            "kernel",
            "wall-thickness",
            path(&plan)?,
            "--checkpoint-in",
            path(&old)?,
            "--checkpoint-out",
            path(&next)?,
        ])?
    } else {
        let op = if matches!(action, WallAction::Undo) {
            "undo"
        } else {
            "redo"
        };
        let b=json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":cp.revision,"commands":[{"type":op}]}).to_string();
        new_file(&plan, b.as_bytes())?;
        native.run(&[
            "kernel",
            "apply",
            "--commands",
            path(&plan)?,
            "--checkpoint-in",
            path(&old)?,
            "--checkpoint-out",
            path(&next)?,
        ])?
    };
    let text =
        String::from_utf8(read(&next, CP_CAP)?).map_err(|_| fault("native checkpoint encoding"))?;
    let n = decode_cp(&text)?;
    let response_revision = if is_set {
        &response["reply"]["revision"]
    } else {
        &response["revision"]
    };
    if response["ok"] != true
        || response_revision.as_u64() != Some(n.revision)
        || cp.revision.checked_add(1) != Some(n.revision)
        || cp.document != n.document
        || !cp.rows.keys().eq(n.rows.keys())
        || cp
            .rows
            .iter()
            .any(|(k, v)| !ids.contains(k) && n.rows[k] != *v)
    {
        return Err(fault(
            "unexpected native revision, graph or unselected geometry change",
        ));
    }
    let new_hashes = selection_hashes(&n, &ids)?;
    if is_set {
        let change = &response["reply"]["output"]["change"];
        let updated = array(&change["upserted"])?
            .iter()
            .map(|v| id(v).map(str::to_owned))
            .collect::<Result<Vec<_>>>()?;
        if response["schema"] != "tomo.wall-thickness-cli/1"
            || response["reply"]["base_revision"].as_u64() != Some(cp.revision)
            || change["removed"] != json!([])
            || change["document_changed"] == true
            || updated.len() != ids.len()
            || updated.into_iter().collect::<BTreeSet<_>>() != ids
            || cp.cursor.checked_add(1) != Some(n.cursor)
        {
            return Err(fault("native thickness receipt has unexpected scope"));
        }
        a.events.truncate(a.applied);
        a.events.push(Event {
            control: control.clone(),
            from,
            to,
            before: old_hashes,
            after: new_hashes,
        });
        a.applied += 1;
    } else if matches!(action, WallAction::Undo) {
        let e = &a.events[a.applied - 1];
        if old_hashes != e.after
            || new_hashes != e.before
            || n.cursor.checked_add(1) != Some(cp.cursor)
        {
            return Err(fault("native Undo did not restore exact archives"));
        }
        a.applied -= 1;
    } else {
        let e = &a.events[a.applied];
        if old_hashes != e.before
            || new_hashes != e.after
            || cp.cursor.checked_add(1) != Some(n.cursor)
        {
            return Err(fault("native Redo did not restore exact archives"));
        }
        a.applied += 1;
    }
    slider(&mut a.graph, &a.controls[&control].node, to)?;
    a.native_checkpoint = text;
    a.epoch = a
        .epoch
        .checked_add(1)
        .ok_or_else(|| fault("association epoch exhausted"))?;
    publish(&a, &n, &stage, destination)
}
