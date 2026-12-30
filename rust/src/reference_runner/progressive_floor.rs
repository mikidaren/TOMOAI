//! One registered floor at a time. Each accepted stage is authored by the native
//! kernel; accumulation is an isolated native append transaction, not JSON merge.
use super::*;
mod analytic_floor;
mod cross_level_review;
use crate::component_layout_analytic::AnalyticShape;
pub(crate) mod reuse;
use crate::agent_provider::compatible::{
    SupervisorCandidate, SupervisorDecision, SupervisorReview, SupervisorState,
};

#[derive(Clone, Debug)]
pub(crate) struct FloorScope {
    pub level_id: String,
    pub group: String,
    pub elevation_mm: i64,
    pub next_elevation_mm: Option<i64>,
    pub anchor_id: String,
    pub world_anchor_xy_mm: [i64; 2],
}
#[derive(Clone)]
pub(crate) struct FloorHead {
    pub checkpoint: PathBuf,
    pub sha: String,
    pub revision: u64,
    pub count: u64,
    pub receipt: Value,
    boxes: Vec<MaterialBounds>,
    voids: Vec<AnalyticShape>,
    accepted: bool,
    reuse_catalog: Vec<Value>,
    declared_uses: BTreeMap<String, cross_level_review::DeclaredUse>,
}
fn level_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn rows<'a>(v: &'a Value, label: &str) -> Result<&'a Vec<Value>> {
    v.as_array()
        .ok_or_else(|| bad(format!("floor stage {label} missing")))
}
fn integer3(v: &Value) -> Result<[i64; 3]> {
    let a = rows(v, "integer bounds")?;
    if a.len() != 3 {
        return Err(bad("floor bound must have three coordinates"));
    }
    let n = |i: usize| {
        a[i].as_i64()
            .ok_or_else(|| bad("floor bounds must be integer mm"))
    };
    Ok([n(0)?, n(1)?, n(2)?])
}
fn bound(v: &Value) -> Result<[[i64; 3]; 2]> {
    let lo = integer3(&v["origin_mm"])?;
    let size = integer3(&v["size_mm"])?;
    let mut hi = lo;
    for k in 0..3 {
        if size[k] <= 0 {
            return Err(bad("floor bound collapsed"));
        }
        hi[k] = lo[k]
            .checked_add(size[k])
            .ok_or_else(|| bad("floor bound overflow"))?;
    }
    Ok([lo, hi])
}
fn overlaps(a: &[[i64; 3]; 2], b: &[[i64; 3]; 2]) -> bool {
    (0..3).all(|k| a[0][k].max(b[0][k]) < a[1][k].min(b[1][k]))
}
#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct MaterialBounds {
    instance: String,
    member: String,
    bounds: [[i64; 3]; 2],
    analytic_shape: Option<Box<AnalyticShape>>,
    native_binding: Option<String>,
}
// Current verified rectangular native graph, not the original recipe that may
// have been superseded by a legitimate grouped-member removal/replacement.
fn actual_material_bounds(g: &Value, expected: u64) -> Result<Vec<MaterialBounds>> {
    actual_material_bounds_with_analytic(g, expected, &[])
}
fn actual_material_bounds_with_analytic(
    g: &Value,
    expected: u64,
    retained: &[MaterialBounds],
) -> Result<Vec<MaterialBounds>> {
    let mut result = Vec::new();
    let definitions = rows(&g["definitions"], "actual floor definitions")?;
    let objects = rows(&g["objects"], "actual floor objects")?;
    for instance in rows(&g["instances"], "actual floor instances")? {
        if instance["owner"]["kind"] != "model" {
            continue;
        }
        let def = definitions
            .iter()
            .find(|d| d["id"] == instance["definition"])
            .ok_or_else(|| bad("actual floor definition absent"))?;
        for id in rows(&def["members"], "actual floor definition members")? {
            let obj = objects
                .iter()
                .find(|o| o["id"] == *id)
                .ok_or_else(|| bad("actual floor member absent"))?;
            if retained.iter().any(|r| r.native_binding.is_some()) {
                let binding = analytic_floor::native_binding(instance, obj)?;
                if let Some(known) = retained
                    .iter()
                    .find(|r| r.native_binding.as_ref() == Some(&binding))
                {
                    result.push(known.clone());
                    continue;
                }
            }
            let raw = obj["geometry"]["entity"]["archive"]
                .as_str()
                .ok_or_else(|| bad("actual floor member archive absent"))?;
            let body: Value =
                serde_json::from_str(raw).map_err(|_| bad("actual floor member archive"))?;
            let (bounds, _) =
                crate::reference_runner::component_split::read_current_floor_rect_bounds(
                    &body, instance,
                )?;
            result.push(MaterialBounds {
                instance: instance["name"].as_str().unwrap_or("").into(),
                member: obj["name"].as_str().unwrap_or("").into(),
                bounds,
                analytic_shape: None,
                native_binding: None,
            });
        }
    }
    if result.len() as u64 != expected {
        return Err(bad("actual floor occurrence bounds incomplete"));
    }
    Ok(result)
}
fn cross_floor_conflicts(
    current: &[MaterialBounds],
    voids: &[AnalyticShape],
    old: &FloorHead,
) -> Result<Option<Value>> {
    let mut count = 0usize;
    let mut examples = Vec::new();
    let mut record = |a: Value,
                      b: Value,
                      x: AnalyticShape,
                      y: AnalyticShape,
                      kind: &str|
     -> Result<()> {
        let xb = x.nominal_bounds()?;
        let yb = y.nominal_bounds()?;
        if overlaps(&xb, &yb) && crate::component_layout_analytic::shapes_overlap(x, y)? {
            count += 1;
            if examples.len() < 64 {
                let dims = (0..3)
                    .map(|k| xb[1][k].min(yb[1][k]) - xb[0][k].max(yb[0][k]))
                    .collect::<Vec<_>>();
                examples.push(json!({"kind":kind,"current":a,"accepted":b,"positive_nominal_overlap_mm":dims,"overlap_dimensions_are_envelope_only":true,"positive_nominal_material_overlap_verified":true}));
            }
        }
        Ok(())
    };
    let shape = |r: &MaterialBounds| {
        r.analytic_shape
            .as_deref()
            .copied()
            .unwrap_or_else(|| analytic_floor::rect(r.bounds))
    };
    let describe = |r: &MaterialBounds| json!({"instance":r.instance,"member":r.member,"bounds_mm":r.bounds,"analytic_shape_kind":r.analytic_shape.as_deref().map(|s|json!(s)["kind"].clone())});
    for a in current {
        for b in &old.boxes {
            record(
                describe(a),
                describe(b),
                shape(a),
                shape(b),
                "material_overlap",
            )?;
        }
        for (i, b) in old.voids.iter().enumerate() {
            record(
                describe(a),
                json!({"protected_void_index":i,"bounds_mm":b.nominal_bounds()?}),
                shape(a),
                *b,
                "accepted_void_obstructed",
            )?;
        }
    }
    for (i, a) in voids.iter().enumerate() {
        for b in &old.boxes {
            record(
                json!({"protected_void_index":i,"bounds_mm":a.nominal_bounds()?}),
                describe(b),
                *a,
                shape(b),
                "current_void_obstructed",
            )?;
        }
    }
    Ok((count>0).then(||json!({"schema":"tomoai.cross-floor-conflict/1","state":"positive_nominal_overlap","classification":"evidence_insufficient","source_consistency_verified":false,"previous_checkpoint_sha256":old.sha,"accepted_floor_immutable":true,"conflict_count":count,"examples_omitted":count-examples.len(),"examples":examples,"measurement_verified":false,"project_write_authorized":false,"requires_confirmation_if_source_conflict_unresolved":true})))
}
fn scoped_candidate(
    scope: &FloorScope,
    candidate: &Value,
    old: Option<&FloorHead>,
) -> Result<(Vec<[[i64; 3]; 2]>, Vec<AnalyticShape>)> {
    if !level_key(&scope.level_id)
        || !level_key(&scope.group)
        || !level_key(&scope.anchor_id)
        || scope
            .next_elevation_mm
            .is_some_and(|z| z <= scope.elevation_mm)
        || !matches!(
            candidate["schema"].as_str(),
            Some("tomoai.component-layout-plan/1" | "tomoai.component-layout-analytic-plan/1")
        )
        || candidate["execution_authorized"] != false
    {
        return Err(bad("registered floor candidate required"));
    }
    let groups = rows(&candidate["document_manifest_template"]["groups"], "groups")?;
    if groups.len() != 1 || groups[0]["key"] != scope.group {
        return Err(bad("candidate must contain one registered floor group"));
    }
    let components = rows(&candidate["world_components"], "components")?;
    if components.is_empty() || components.iter().any(|r| r["group"] != scope.group) {
        return Err(bad("all floor occurrences must belong to registered group"));
    }
    let mut boxes = Vec::new();
    for r in components {
        // A floor is ownership, not a clipping cage: stairs, slab thickness,
        // columns and other parts may extend beyond its nominal level interval.
        boxes.push(if candidate["schema"] == "tomoai.component-layout-plan/1" {
            bound(&r["bounds_mm"])?
        } else {
            analytic_floor::shape(r)?.nominal_bounds()?
        });
    }
    let voids = rows(&candidate["world_protected_voids"], "protected voids")?
        .iter()
        .map(|v| {
            if candidate["schema"] == "tomoai.component-layout-plan/1" {
                Ok(analytic_floor::rect(bound(&v["bounds_mm"])?))
            } else {
                analytic_floor::shape(v)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    if let Some(old) = old {
        if !old.accepted
            || old.receipt["anchor_id"] != scope.anchor_id
            || old.receipt["world_anchor_xy_mm"] != json!(scope.world_anchor_xy_mm)
            || old.receipt["elevation_mm"]
                .as_i64()
                .is_none_or(|z| z >= scope.elevation_mm)
        {
            return Err(bad(
                "previous floor must be accepted at the same registered anchor and lower datum",
            ));
        }
    }
    Ok((boxes, voids))
}
fn read_cp(path: &Path, pin: &str) -> Result<Value> {
    let raw = read_bounded(path, MAX_CP)?;
    if digest(&raw) != pin {
        return Err(bad("floor checkpoint pin differs"));
    }
    let v: Value = serde_json::from_slice(&raw).map_err(|_| bad("floor native history JSON"))?;
    if v["schema"] != "tomo.session-history/4"
        || v["cursor"].as_u64() != Some(rows(&v["edits"], "history")?.len() as u64)
    {
        return Err(bad(
            "floor requires current cold native history without pending redo",
        ));
    }
    Ok(v)
}
/// Historical first-floor candidates predate the advisory receipt. Recompute
/// from the pinned actual checkpoint; use declared roles only if the original
/// draft candidate still matches its native draft result digest.
pub(crate) fn retained_cross_level_review(
    cp: &Path,
    pin: &str,
    stage: &Value,
    draft: &Path,
) -> Value {
    let fallback = || json!({"state":"current_group_bounds_unavailable","advisory_only":true});
    let Some(base) = stage["elevation_mm"].as_i64() else {
        return fallback();
    };
    let Ok(native) = read_cp(cp, pin) else {
        return fallback();
    };
    let Ok(g) = graph(&native) else {
        return fallback();
    };
    let candidate = (|| -> Option<Value> {
        let c: Value = serde_json::from_slice(
            &read_bounded(&draft.join("agent-candidate.json"), 8 * 1024 * 1024).ok()?,
        )
        .ok()?;
        let r: Value = serde_json::from_slice(
            &read_bounded(&draft.join("agent-draft-result.json"), 8 * 1024 * 1024).ok()?,
        )
        .ok()?;
        if r["state"] != "isolated_native_document_verified"
            || r["candidate_sha256"] != digest(&serde_json::to_vec(&c).ok()?)
        {
            return None;
        }
        Some(c)
    })();
    let uses = candidate
        .as_ref()
        .map(cross_level_review::declared_uses)
        .unwrap_or_default();
    cross_level_review::project(
        g,
        &stage["group_id"],
        base,
        stage["next_elevation_mm"].as_i64(),
        stage["floor_occurrences"].as_u64().unwrap_or(0),
        &uses,
    )
}
fn graph(v: &Value) -> Result<&Value> {
    rows(&v["edits"], "history")?
        .iter()
        .rev()
        .find_map(|e| e.get("document").filter(|d| d.is_object()))
        .ok_or_else(|| bad("floor native authored graph missing"))
}
fn active(v: &Value) -> Result<BTreeMap<String, Value>> {
    let mut indexes = BTreeMap::new();
    for e in rows(&v["edits"], "history")? {
        for r in rows(&e["records"], "history records")? {
            let id = r["id"].as_str().ok_or_else(|| bad("floor native ID"))?;
            if let Some(i) = r["after"].as_u64() {
                indexes.insert(id.to_owned(), i as usize);
            } else {
                indexes.remove(id);
            }
        }
    }
    let declared = rows(&v["current"], "current IDs")?
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("floor current ID"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if indexes.keys().cloned().collect::<BTreeSet<_>>() != declared {
        return Err(bad("floor native current history differs"));
    }
    let snapshots = rows(&v["snapshots"], "snapshots")?;
    indexes
        .into_iter()
        .map(|(id, i)| {
            Ok((
                id,
                snapshots
                    .get(i)
                    .ok_or_else(|| bad("floor native snapshot index"))?
                    .clone(),
            ))
        })
        .collect()
}
fn row_map(v: &Value, k: &str) -> Result<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    for r in rows(&v[k], k)? {
        let id = r["id"].as_str().ok_or_else(|| bad("floor graph ID"))?;
        if out.insert(id.to_owned(), r.clone()).is_some() {
            return Err(bad("duplicate floor graph row"));
        }
    }
    Ok(out)
}
pub(crate) fn verify_append(
    old: &Value,
    source: &Value,
    after: &Value,
    reuse_ids: &BTreeSet<String>,
) -> Result<()> {
    let old_edits = rows(&old["edits"], "prior edits")?;
    let edits = rows(&after["edits"], "appended edits")?;
    if after["revision"].as_u64() != old["revision"].as_u64().and_then(|n| n.checked_add(1))
        || edits.len() != old_edits.len() + 1
        || edits.get(..old_edits.len()) != Some(old_edits.as_slice())
    {
        return Err(bad(
            "native floor append must preserve history and add one transaction",
        ));
    }
    let mut live = active(old)?;
    for (id, row) in active(source)? {
        if live.insert(id, row).is_some() {
            return Err(bad("independent floor native IDs collide"));
        }
    }
    if active(after)? != live {
        return Err(bad("native append changed protected floor bodies"));
    }
    verify_append_graph_union(graph(old)?, graph(source)?, graph(after)?, reuse_ids)
}

/// The native graph union is identical for legacy and compact histories.
pub(crate) fn verify_append_graph_union(
    a: &Value,
    b: &Value,
    c: &Value,
    reuse_ids: &BTreeSet<String>,
) -> Result<()> {
    for key in ["unit_system", "metres_per_unit", "source_omissions"] {
        if a[key] != b[key] || a[key] != c[key] {
            return Err(bad("native append graph context differs"));
        }
    }
    for key in [
        "layers",
        "materials",
        "groups",
        "definitions",
        "objects",
        "instances",
    ] {
        let mut union = row_map(a, key)?;
        for (id, row) in row_map(b, key)? {
            if let Some(existing) = union.get(&id) {
                if (!matches!(key, "layers" | "materials")
                    && !reuse::reused_row(key, &row, reuse_ids))
                    || existing != &row
                {
                    return Err(bad("floor graph identity collision"));
                }
            } else {
                union.insert(id, row);
            }
        }
        if row_map(c, key)? != union {
            return Err(bad("native floor graph union differs"));
        }
    }
    Ok(())
}
fn append_native(
    native: &Path,
    native_sha: &str,
    old: &FloorHead,
    source: &Path,
    source_sha: &str,
    output: &Path,
    dir: &Path,
    reuse_ids: &BTreeSet<String>,
) -> Result<Value> {
    append_native_checkpoint(
        native,
        native_sha,
        &old.checkpoint,
        &old.sha,
        old.revision,
        source,
        source_sha,
        output,
        dir,
        reuse_ids,
    )
}
/// Adaptive native append can emit compact /7 automatically. This consumer
/// reads the legacy native graph, so request legacy only from a carrier that
/// explicitly advertises the option. Older carriers default to legacy and do
/// not accept the option. Read-only help is cached by the already checked
/// binary pin; no failed mutating command is ever used to detect capability.
fn append_help_supports_legacy(raw: &str) -> Result<bool> {
    let parsed = serde_json::from_str::<Value>(raw).ok();
    let text = parsed
        .as_ref()
        .and_then(|v| v["text"].as_str())
        .unwrap_or(raw);
    let usage = text
        .lines()
        .map(str::trim)
        .find(|line| {
            line.starts_with("tomo3d kernel append-document ")
                || line.starts_with("kernel append-document ")
        })
        .ok_or_else(|| bad("native help lacks append-document usage"))?;
    if usage.contains("--checkpoint-schema legacy|compact") {
        Ok(true)
    } else if usage.contains("--checkpoint-schema") {
        Err(bad(
            "native append checkpoint schema option is not understood",
        ))
    } else {
        Ok(false)
    }
}

fn append_legacy_carrier(native: &Path, verified_native_sha: &str) -> Result<bool> {
    static HELP_BY_PIN: std::sync::OnceLock<std::sync::Mutex<BTreeMap<String, bool>>> =
        std::sync::OnceLock::new();
    let mut known = HELP_BY_PIN
        .get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
        .lock()
        .map_err(|_| bad("native append capability unavailable"))?;
    if let Some(ready) = known.get(verified_native_sha) {
        return Ok(*ready);
    }
    let help = Command::new(native)
        .arg("help")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| bad("native append capability help unavailable"))?;
    if !help.status.success() {
        return Err(bad("native append capability help failed"));
    }
    let text = std::str::from_utf8(&help.stdout).map_err(|_| bad("native append help encoding"))?;
    let legacy = append_help_supports_legacy(text)?;
    known.insert(verified_native_sha.to_owned(), legacy);
    Ok(legacy)
}

#[cfg(test)]
mod append_carrier_help_tests {
    use super::*;
    #[test]
    #[ignore = "requires two exact pinned native carriers; read-only help, no modeling"]
    fn actual_old_and_adaptive_native_append_help() {
        for (path_var, pin_var, expected) in [
            (
                "TOMOAI_LEGACY_APPEND_NATIVE",
                "TOMOAI_LEGACY_APPEND_NATIVE_SHA",
                false,
            ),
            (
                "TOMOAI_ADAPTIVE_APPEND_NATIVE",
                "TOMOAI_ADAPTIVE_APPEND_NATIVE_SHA",
                true,
            ),
        ] {
            let native = PathBuf::from(std::env::var_os(path_var).unwrap());
            let pin = std::env::var(pin_var).unwrap();
            assert_eq!(digest_file(&native, 256 * 1024 * 1024).unwrap(), pin);
            assert_eq!(append_legacy_carrier(&native, &pin).unwrap(), expected);
            // Reuse the same capability by actual carrier SHA.
            assert_eq!(append_legacy_carrier(&native, &pin).unwrap(), expected);
        }
    }
    #[test]
    fn actual_usage_shape_distinguishes_old_and_adaptive_append() {
        let old = "tomo3d kernel append-document <target> --source <draft> --expect-revision N --expect-target-sha256 HEX --expect-source-sha256 HEX --checkpoint-out NEW.json [--reuse-definitions UUID[,UUID]]";
        let new = format!("{old} [--checkpoint-schema legacy|compact]");
        assert!(!append_help_supports_legacy(old).unwrap());
        assert!(append_help_supports_legacy(&new).unwrap());
        let json_help = json!({"command":"help","text":format!("Other usage\n  {new}\n")});
        assert!(append_help_supports_legacy(&json_help.to_string()).unwrap());
        assert!(!append_help_supports_legacy(&format!(
            "tomo3d kernel apply --checkpoint-schema legacy|compact\n{old}"
        ))
        .unwrap());
        assert!(append_help_supports_legacy(
            "tomo3d kernel apply --checkpoint-schema legacy|compact"
        )
        .is_err());
        assert!(
            append_help_supports_legacy(&format!("{old} [--checkpoint-schema compact]")).is_err()
        );
    }
}
pub(crate) fn append_native_checkpoint(
    native: &Path,
    native_sha: &str,
    old_path: &Path,
    old_sha: &str,
    old_revision: u64,
    source: &Path,
    source_sha: &str,
    output: &Path,
    dir: &Path,
    reuse_ids: &BTreeSet<String>,
) -> Result<Value> {
    append_native_checkpoint_with_codec(
        native,
        native_sha,
        old_path,
        old_sha,
        old_revision,
        source,
        source_sha,
        output,
        dir,
        reuse_ids,
        false,
    )
}
pub(crate) fn append_native_checkpoint_with_codec(
    native: &Path,
    native_sha: &str,
    old_path: &Path,
    old_sha: &str,
    old_revision: u64,
    source: &Path,
    source_sha: &str,
    output: &Path,
    dir: &Path,
    reuse_ids: &BTreeSet<String>,
    compact: bool,
) -> Result<Value> {
    if digest_file(native, 256 * 1024 * 1024)? != native_sha {
        return Err(bad("native carrier pin differs"));
    }
    let explicit_legacy = append_legacy_carrier(native, native_sha)?;
    let stdout = dir.join("append.stdout.json");
    let stderr = dir.join("append.stderr.txt");
    let file = |p: &Path| {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|_| bad("floor append output receipt"))
    };
    let mut command = Command::new(native);
    command
        .args(["kernel", "append-document"])
        .arg(old_path)
        .arg("--source")
        .arg(source)
        .arg("--expect-revision")
        .arg(old_revision.to_string())
        .arg("--expect-target-sha256")
        .arg(old_sha)
        .arg("--expect-source-sha256")
        .arg(source_sha)
        .arg("--checkpoint-out")
        .arg(output);
    if compact {
        if !explicit_legacy {
            return Err(bad("native compact append capability unavailable"));
        }
        command.args(["--checkpoint-schema", "compact"]);
    } else if explicit_legacy {
        command.args(["--checkpoint-schema", "legacy"]);
    }
    if !reuse_ids.is_empty() {
        command
            .arg("--reuse-definitions")
            .arg(reuse_ids.iter().cloned().collect::<Vec<_>>().join(","));
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::from(file(&stdout)?))
        .stderr(Stdio::from(file(&stderr)?))
        .spawn()
        .map_err(|_| bad("native floor append unavailable"))?;
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child
            .try_wait()
            .map_err(|_| bad("native floor append status"))?
        {
            break s;
        }
        if start.elapsed() > Duration::from_secs(300) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(bad("native floor append timed out; no replay"));
        }
        thread::sleep(Duration::from_millis(25));
    };
    if !status.success() {
        return Err(bad(
            "native floor append failed; retained verified previous floor; no replay",
        ));
    }
    serde_json::from_slice(&read_bounded(&stdout, 65536)?)
        .map_err(|_| bad("native floor append receipt"))
}
/// Accept only a genuine current isolated agent draft already produced by the
/// existing same-run MCP→native path. Render the actual accumulating floor graph.
pub(crate) fn stage_verified_floor(
    scope: &FloorScope,
    draft: &Path,
    old: Option<&FloorHead>,
    native: &Path,
    native_sha: &str,
    dir: &Path,
) -> Result<FloorHead> {
    stage_current_floor(scope, draft, None, old, native, native_sha, dir)
}
/// A grouped-member successor has already passed the owning dual verifier.
/// Its certified subset cannot enlarge the first-stage nominal protected bounds.
pub(crate) fn stage_current_floor(
    scope: &FloorScope,
    draft: &Path,
    successor: Option<(&Path, &str, u64, u64)>,
    old: Option<&FloorHead>,
    native: &Path,
    native_sha: &str,
    dir: &Path,
) -> Result<FloorHead> {
    if !draft.is_absolute() || !dir.is_absolute() || !native.is_absolute() || dir.exists() {
        return Err(bad("new isolated floor stage destination required"));
    }
    let candidate: Value = serde_json::from_slice(&read_bounded(
        &draft.join("agent-candidate.json"),
        8 * 1024 * 1024,
    )?)
    .map_err(|_| bad("floor candidate JSON"))?;
    let result: Value = serde_json::from_slice(&read_bounded(
        &draft.join("agent-draft-result.json"),
        8 * 1024 * 1024,
    )?)
    .map_err(|_| bad("floor native receipt JSON"))?;
    if result["state"] != "isolated_native_document_verified"
        || result["project_write_authorized"] != false
        || result["candidate_sha256"]
            != digest(&serde_json::to_vec(&candidate).map_err(|_| bad("floor candidate encoding"))?)
    {
        return Err(bad("verified bound floor draft required"));
    }
    let (initial_boxes, mut voids) = scoped_candidate(scope, &candidate, old)?;
    let analytic = candidate["schema"] == "tomoai.component-layout-analytic-plan/1";
    let declared_uses = cross_level_review::declared_uses(&candidate);
    let source = draft.join("document/master.checkpoint.json");
    let native_doc = &result["native_document"];
    let source_sha = native_doc["native_checkpoint_sha256"]
        .as_str()
        .ok_or_else(|| bad("floor native pin absent"))?
        .to_owned();
    let source_cp = read_cp(&source, &source_sha)?;
    let source_rev = source_cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("floor revision absent"))?;
    let source_count = result["actual_occurrence_bounds_checked"]
        .as_u64()
        .ok_or_else(|| bad("native floor occurrence count"))?;
    if native_doc["native_graph_verified"] != true
        || native_doc["native_revision"] != source_rev
        || source_count != initial_boxes.len() as u64
    {
        return Err(bad("native floor proof differs"));
    }
    let (source, source_sha, source_cp, source_rev, source_count) =
        if let Some((path, pin, rev, count)) = successor {
            let cp = read_cp(path, pin)?;
            if cp["revision"] != rev || rev <= source_rev || count == 0 {
                return Err(bad("floor grouped successor pin/revision differs"));
            }
            let base_edits = rows(&source_cp["edits"], "initial floor history")?;
            if rows(&cp["edits"], "floor successor history")?.get(..base_edits.len())
                != Some(base_edits.as_slice())
            {
                return Err(bad("floor successor lost original native history"));
            }
            (path.to_path_buf(), pin.to_owned(), cp, rev, count)
        } else {
            (source, source_sha, source_cp, source_rev, source_count)
        };
    let g = graph(&source_cp)?;
    let groups = rows(&g["groups"], "native groups")?;
    if groups.len() != 1 || groups[0]["name"] != scope.group {
        return Err(bad("actual native registered floor group differs"));
    }
    let mut regenerated_stair = None;
    let mut boxes = if analytic {
        if let Some((path, pin, _, _)) = successor {
            let dir = path
                .parent()
                .ok_or_else(|| bad("stair successor directory"))?;
            if path.file_name().and_then(|s| s.to_str()) != Some("successor.checkpoint.json") {
                return Err(bad("stair successor path"));
            }
            let (r,world)=crate::reference_runner::component_split::stair_family_revision::cold_world_components(draft,dir,pin)?;
            regenerated_stair = Some(
                json!({"state":r["state"],"prototype":r["prototype"],"before_parameters":r["before_parameters"],"after_parameters":r["after_parameters"],"source_checkpoint_sha256":r["source_checkpoint_sha256"],"successor_checkpoint_sha256":r["successor_checkpoint_sha256"],"source_revision":r["source_revision"],"successor_revision":r["successor_revision"],"native_history_undo_steps":r["native_history_undo_steps"],"unrelated_native_graph_preserved":true,"classification":"adjustable_assumption","user_confirmation_notice":"Selected stair parameters changed after independent review; verify any discrepancy with the source drawing before approval.","confirmation_required":true,"source_consistency_verified":false}),
            );
            analytic_floor::bind_verified_world(&world, g, source_count)?
        } else {
            analytic_floor::verified_materials(
                draft,
                &candidate,
                &result,
                &source_cp,
                g,
                source_count,
            )?
        }
    } else {
        actual_material_bounds(g, source_count)?
    };
    let mut room_families = candidate["room_enclosure_families"]["families"].clone();
    let mut room_parameter_revision = Value::Null;
    if !analytic && room_families.is_array() {
        if let Some((path, pin, _, _)) = successor {
            let r: Value = serde_json::from_slice(&read_bounded(
                &path
                    .parent()
                    .ok_or_else(|| bad("room successor directory"))?
                    .join("result.json"),
                8 * 1024 * 1024,
            )?)
            .map_err(|_| bad("room successor receipt"))?;
            if r["schema"] == "tomoai.grouped-member-revision-result/1"
                && r["successor_checkpoint_sha256"] == pin
                && r["room_families_after"].is_array()
            {
                room_families = r["room_families_after"].clone();
                room_parameter_revision = r["room_parameter_transition"].clone();
                for v in r["world_proof"]["updated_room_entry_world"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let b = bound(v)?;
                    voids.push(AnalyticShape::RectPrism {
                        origin_mm: b[0],
                        size_mm: std::array::from_fn(|k| b[1][k] - b[0][k]),
                    });
                }
            }
        }
    }
    let cross_level_occurrences = boxes
        .iter()
        .filter(|q| {
            q.bounds[0][2] < scope.elevation_mm
                || scope.next_elevation_mm.is_some_and(|z| q.bounds[1][2] > z)
        })
        .count();
    let reuse_ids = reuse::selected(&result, old)?;
    let mut reuse_catalog = old.map(|h| h.reuse_catalog.clone()).unwrap_or_default();
    if successor.is_none() && !analytic {
        for mut row in reuse::catalog_rows(draft, &candidate, &result, g)? {
            row["source_level_id"] = json!(scope.level_id);
            row["source_elevation_mm"] = json!(scope.elevation_mm);
            if let Some(prior) = reuse_catalog
                .iter_mut()
                .find(|r| r["definition_id"] == row["definition_id"])
            {
                // Exact native sharing has already been validated; retain the
                // most recent accepted placement metadata for the next floor.
                *prior = row;
            } else {
                reuse_catalog.push(row);
            }
        }
    }
    fs::create_dir(dir).map_err(|_| bad("new floor stage directory"))?;
    if let Some(conflict) = match old {
        Some(head) => cross_floor_conflicts(&boxes, &voids, head)?,
        None => None,
    } {
        json_new(&dir.join("cross-floor-conflict.json"), &conflict)?;
        return Err(bad(
            "positive nominal cross-floor material overlap or protected void obstruction",
        ));
    }
    let current_analytic_material_count =
        boxes.iter().filter(|r| r.analytic_shape.is_some()).count();
    let analytic_level_members = if analytic {
        Some(boxes.iter().take(16).map(|r|json!({"instance":r.instance,"member":r.member,"bounds_mm":r.bounds,"crosses_nominal_floor_interval":r.bounds[0][2]<scope.elevation_mm||scope.next_elevation_mm.is_some_and(|z|r.bounds[1][2]>z)})).collect::<Vec<_>>())
    } else {
        None
    };
    let cross_level_review;
    let (checkpoint, sha, revision, count, append_receipt) = if let Some(old) = old {
        let prev = read_cp(&old.checkpoint, &old.sha)?;
        let output = dir.join("accumulated.checkpoint.json");
        let receipt = append_native(
            native,
            native_sha,
            old,
            &source,
            &source_sha,
            &output,
            dir,
            &reuse_ids,
        )?;
        let pin = digest_file(&output, MAX_CP as u64)?;
        let after = read_cp(&output, &pin)?;
        verify_append(&prev, &source_cp, &after, &reuse_ids)?;
        if receipt["schema"] != "tomo.cli.document-append-receipt/1"
            || receipt["ok"] != true
            || receipt["base_revision"] != old.revision
            || receipt["revision"] != old.revision + 1
            || receipt["target_sha256"] != old.sha
            || receipt["source_sha256"] != source_sha
            || receipt["source_revision"] != source_rev
            || receipt["checkpoint_sha256"] != pin
            || (!reuse_ids.is_empty() && receipt["reused_definitions"] != json!(reuse_ids))
        {
            return Err(bad("native append receipt differs from cold checkpoints"));
        }
        if digest_file(&old.checkpoint, MAX_CP as u64)? != old.sha
            || digest_file(&source, MAX_CP as u64)? != source_sha
        {
            return Err(bad("floor input bytes changed"));
        }
        cross_level_review = graph(&after)
            .map(|g| {
                cross_level_review::project(
                    g,
                    &groups[0]["id"],
                    scope.elevation_mm,
                    scope.next_elevation_mm,
                    source_count,
                    &declared_uses,
                )
            })
            .unwrap_or_else(
                |_| json!({"state":"current_group_bounds_unavailable","advisory_only":true}),
            );
        boxes.extend(old.boxes.clone());
        voids.extend(old.voids.clone());
        (
            output,
            pin,
            old.revision + 1,
            old.count + source_count,
            receipt,
        )
    } else {
        cross_level_review = cross_level_review::project(
            g,
            &groups[0]["id"],
            scope.elevation_mm,
            scope.next_elevation_mm,
            source_count,
            &declared_uses,
        );
        (
            source.clone(),
            source_sha.clone(),
            source_rev,
            source_count,
            Value::Null,
        )
    };
    let mut derived_variants =
        result["binding"]["source_evidence"]["floor_derived_variants"].clone();
    if let Some(derived) = derived_variants
        .get_mut("derived")
        .and_then(Value::as_array_mut)
    {
        let current_defs = row_map(g, "definitions")?;
        for d in derived {
            let id = d["derived_definition_id"]
                .as_str()
                .ok_or_else(|| bad("derived definition id unavailable"))?;
            // The real current source graph, not the model's requested name.
            d["native_target_definition_present"] = json!(current_defs.contains_key(id));
            d["previous_floor_geometry_and_graph_preserved"] = json!(old.is_some());
        }
    }
    let preview = crate::native_preview_capture::capture_local_preview(
        &checkpoint,
        &sha,
        native,
        native_sha,
        &dir.join("preview"),
        revision,
        count,
        true,
    )?;
    let receipt = json!({"schema":"tomoai.progressive-floor-stage/1","level_id":scope.level_id,"group":scope.group,"group_id":groups[0]["id"],"elevation_mm":scope.elevation_mm,"next_elevation_mm":scope.next_elevation_mm,"anchor_id":scope.anchor_id,"world_anchor_xy_mm":scope.world_anchor_xy_mm,"source_floor_checkpoint_sha256":source_sha,"previous_checkpoint_sha256":old.map(|h|h.sha.clone()),"native_checkpoint_sha256":sha,"native_revision":revision,"native_occurrences":count,"floor_occurrences":source_count,"nominal_cross_level_occurrences":cross_level_occurrences,"current_floor_cross_level_review":cross_level_review,"analytic_current_floor":analytic.then(||json!({"verified_occurrence_count":current_analytic_material_count,"member_examples":analytic_level_members,"member_examples_omitted":current_analytic_material_count.saturating_sub(16),"nominal_only":true,"local_revision_supported":successor.is_none()&&candidate["stair_plate_families"]["families"].is_array()})),"grouped_successor_verified":successor.is_some()&&!analytic,"stair_family_regeneration":regenerated_stair,"level_interval_is_ownership_not_clipping":true,"same_history_append_verified":old.is_some(),"previous_floor_geometry_and_graph_preserved":old.is_some(),"nominal_cross_floor_overlap_checked":old.is_some(),"survey_verified":false,"structural_verified":false,"project_write_authorized":false,"native_append_receipt":append_receipt,"reused_definition_ids":reuse_ids,"wall_endpoint_junctions":result["binding"]["source_evidence"]["wall_endpoint_junctions"],"room_enclosure_families":room_families,"room_parameter_revision":room_parameter_revision,"derived_definition_variants":derived_variants,"cross_floor_definition_reuse_verified":!reuse_ids.is_empty(),"preview":preview});
    json_new(&dir.join("stage.json"), &receipt)?;
    Ok(FloorHead {
        checkpoint,
        sha,
        revision,
        count,
        receipt,
        boxes,
        voids,
        accepted: false,
        reuse_catalog,
        declared_uses,
    })
}
impl FloorHead {
    pub(crate) fn validate_accepted_prefix(&self, accepted: &[Value]) -> Result<()> {
        let cp = read_cp(&self.checkpoint, &self.sha)?;
        let g = graph(&cp)?;
        let groups = rows(&g["groups"], "accepted native groups")?;
        if groups.len() != accepted.len()
            || accepted.iter().any(|f| {
                !groups
                    .iter()
                    .any(|g| g["id"] == f["group_id"] && g["name"] == f["group"])
            })
        {
            return Err(bad(
                "accepted native floor groups differ from retained prefix",
            ));
        }
        Ok(())
    }
    pub(crate) fn pause_snapshot(&self, stage_dir: &Path) -> Result<Value> {
        if !self.accepted {
            return Err(bad("pause requires independent accepted native floor"));
        }
        let stage = stage_dir.join("stage.json");
        let review = stage_dir.join("accepted-review.json");
        let preview = stage_dir.join("preview/preview.png");
        let preview_pin = digest_file(&preview, 16 * 1024 * 1024)?;
        let r: Value = serde_json::from_slice(&read_bounded(&review, 8 * 1024 * 1024)?)
            .map_err(|_| bad("accepted floor review"))?;
        if r["state"] != "reviewed"
            || r["decision"] != "accept"
            || r["checkpoint_sha256"] != self.sha
            || r["preview_sha256"] != preview_pin
        {
            return Err(bad("accepted floor review binding"));
        }
        Ok(
            json!({"schema":"tomoai.professional-accepted-head/1","checkpoint":self.checkpoint,"checkpoint_sha256":self.sha,"native_revision":self.revision,"native_occurrences":self.count,"stage_path":stage,"stage_sha256":digest_file(&stage,8*1024*1024)?,"review_path":review,"review_sha256":digest_file(&review,8*1024*1024)?,"preview_path":preview,"preview_sha256":preview_pin,"stage_receipt":self.receipt,"boxes":self.boxes,"protected_voids":self.voids,"reuse_catalog":self.reuse_catalog,"declared_uses":self.declared_uses,"supervisor_accepted":true,"survey_verified":false}),
        )
    }
    pub(crate) fn restore_paused(root: &Path, s: &Value) -> Result<Self> {
        if s["schema"] != "tomoai.professional-accepted-head/1"
            || s["supervisor_accepted"] != true
            || s["survey_verified"] != false
        {
            return Err(bad("accepted head schema"));
        }
        let artifact = |field: &str, sha_field: &str, cap: u64| -> Result<(PathBuf, String)> {
            let p = PathBuf::from(
                s[field]
                    .as_str()
                    .ok_or_else(|| bad("accepted head artifact path"))?,
            );
            let sha = s[sha_field]
                .as_str()
                .ok_or_else(|| bad("accepted head artifact pin"))?
                .to_owned();
            let canonical =
                fs::canonicalize(&p).map_err(|_| bad("accepted head artifact missing"))?;
            if !canonical.starts_with(root) || digest_file(&canonical, cap)? != sha {
                return Err(bad("accepted head artifact differs"));
            }
            Ok((canonical, sha))
        };
        let (checkpoint, sha) = artifact("checkpoint", "checkpoint_sha256", MAX_CP as u64)?;
        let (stage, _) = artifact("stage_path", "stage_sha256", 8 * 1024 * 1024)?;
        let (review, _) = artifact("review_path", "review_sha256", 8 * 1024 * 1024)?;
        let (_, preview_pin) = artifact("preview_path", "preview_sha256", 16 * 1024 * 1024)?;
        let receipt: Value = serde_json::from_slice(&read_bounded(&stage, 8 * 1024 * 1024)?)
            .map_err(|_| bad("accepted floor stage"))?;
        let r: Value = serde_json::from_slice(&read_bounded(&review, 8 * 1024 * 1024)?)
            .map_err(|_| bad("accepted floor review"))?;
        let cp = read_cp(&checkpoint, &sha)?;
        let revision = s["native_revision"]
            .as_u64()
            .ok_or_else(|| bad("accepted revision"))?;
        let count = s["native_occurrences"]
            .as_u64()
            .ok_or_else(|| bad("accepted occurrences"))?;
        if receipt != s["stage_receipt"]
            || receipt["native_checkpoint_sha256"] != sha
            || receipt["native_revision"] != revision
            || receipt["native_occurrences"] != count
            || cp["revision"] != revision
            || r["state"] != "reviewed"
            || r["decision"] != "accept"
            || r["checkpoint_sha256"] != sha
            || r["preview_sha256"] != preview_pin
        {
            return Err(bad("accepted floor identity differs"));
        }
        let boxes: Vec<MaterialBounds> =
            serde_json::from_value(s["boxes"].clone()).map_err(|_| bad("accepted floor bounds"))?;
        let g = graph(&cp)?;
        let actual = actual_material_bounds_with_analytic(g, count, &boxes)?;
        let canonical = |xs: &[MaterialBounds]| -> Result<Vec<String>> {
            let mut rows = xs
                .iter()
                .map(|v| serde_json::to_string(v).map_err(|_| bad("accepted bounds encoding")))
                .collect::<Result<Vec<_>>>()?;
            rows.sort();
            Ok(rows)
        };
        if canonical(&actual)? != canonical(&boxes)? {
            return Err(bad("accepted native material bounds differ"));
        }
        let voids = serde_json::from_value(s["protected_voids"].clone())
            .map_err(|_| bad("accepted protected voids"))?;
        let reuse_catalog: Vec<Value> = serde_json::from_value(s["reuse_catalog"].clone())
            .map_err(|_| bad("accepted reuse catalog"))?;
        if reuse_catalog.iter().any(|v| {
            !g["definitions"]
                .as_array()
                .is_some_and(|r| r.iter().any(|d| d["id"] == v["definition_id"]))
        }) {
            return Err(bad("accepted reuse definition absent"));
        }
        let declared_uses = serde_json::from_value(s["declared_uses"].clone())
            .map_err(|_| bad("accepted semantic uses"))?;
        Ok(Self {
            checkpoint,
            sha,
            revision,
            count,
            receipt,
            boxes,
            voids,
            accepted: true,
            reuse_catalog,
            declared_uses,
        })
    }

    /// A reused definition in a provisional floor must not be edited through
    /// its original isolated source: that would contradict native shared IDs.
    pub(crate) fn needs_scoped_shared_revision(&self) -> bool {
        self.receipt["reused_definition_ids"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
            || self.receipt["cross_floor_reuse_before_scoped_revision_verified"] == true
    }
    /// Only a current, unaccepted floor Group whose every member is a direct
    /// root sharing the same explicitly reused definition can be selected
    /// automatically. Logical/supervisor text never grants a global edit.
    pub(crate) fn scoped_shared_group(&self) -> Result<(String, String)> {
        if self.accepted {
            return Err(bad(
                "accepted floor is not current provisional correction scope",
            ));
        }
        let cp = read_cp(&self.checkpoint, &self.sha)?;
        let g = graph(&cp)?;
        let group_id = self.receipt["group_id"]
            .as_str()
            .ok_or_else(|| bad("current registered Group ID absent"))?;
        let group = rows(&g["groups"], "groups")?
            .iter()
            .find(|v| v["id"] == group_id)
            .ok_or_else(|| bad("current registered Group absent"))?;
        let members = rows(&group["members"], "floor Group roots")?;
        let roots = members
            .iter()
            .map(|id| {
                rows(&g["instances"], "instances")?
                    .iter()
                    .find(|r| {
                        r["id"] == *id && r["owner"]["kind"] == "model" && r["mode"] == "normal"
                    })
                    .ok_or_else(|| bad("current Group contains a non-direct instance"))
            })
            .collect::<Result<Vec<_>>>()?;
        let first = roots
            .first()
            .ok_or_else(|| bad("current floor Group has no direct root"))?;
        if roots.iter().any(|r| r["definition"] != first["definition"])
            || !rows(&self.receipt["reused_definition_ids"], "reused definitions")?
                .contains(&first["definition"])
        {
            return Err(bad("choose a specific current-floor component before revising multiple or already-forked definitions"));
        }
        let outside = rows(&g["instances"], "instances")?
            .iter()
            .any(|r| r["definition"] == first["definition"] && !members.contains(&r["id"]));
        if !outside {
            return Err(bad("no earlier sharing root retained"));
        }
        Ok((
            first["id"]
                .as_str()
                .ok_or_else(|| bad("current root ID"))?
                .to_owned(),
            group_id.to_owned(),
        ))
    }
    /// Adopt a real one-history current-floor fork only after verifying the
    /// exact cumulative predecessor and unchanged earlier graph. The caller
    /// still needs a separate actual supervisor Accept on the new PNG.
    pub(crate) fn adopt_scoped_successor(
        &self,
        draft: &crate::agent_provider::compatible::ScopedBoxDraft,
        dir: &Path,
    ) -> Result<Self> {
        let (_, group_id) = self.scoped_shared_group()?;
        let c = draft
            .supervisor_candidate
            .as_ref()
            .ok_or_else(|| bad("scoped successor has no current native preview"))?;
        let proof = &draft.receipt["native_successor"];
        if draft.receipt["state"] != "isolated_native_draft_ready_for_review"
            || proof["state"] != "isolated_native_scope_verified"
            || proof["scope"] != "this_floor_instances"
            || proof["native_operation"] != "fork_selected_instances"
            || proof["source_checkpoint_sha256"] != self.sha
            || proof["base_revision"] != self.revision
            || proof["revision"] != self.revision + 1
            || proof["checkpoint_sha256"] != c.checkpoint_sha256
            || proof["project_write_authorized"] != false
            || proof["one_native_history_step"] != true
            || proof["material_subset_only"] != true
            || draft.receipt["preview"]["occurrence_count"] != self.count
        {
            return Err(bad(
                "scoped native successor does not bind current provisional floor",
            ));
        }
        let before = read_cp(&self.checkpoint, &self.sha)?;
        let after = read_cp(&c.checkpoint, &c.checkpoint_sha256)?;
        let g = graph(&before)?;
        let h = graph(&after)?;
        let prefix = rows(&before["edits"], "prior history")?;
        let edits = rows(&after["edits"], "new history")?;
        if after["revision"] != self.revision + 1
            || edits.len() != prefix.len() + 1
            || &edits[..prefix.len()] != prefix.as_slice()
            || h["groups"] != g["groups"]
        {
            return Err(bad(
                "scoped edit must retain exact prior history and Groups",
            ));
        }
        let group = rows(&g["groups"], "groups")?
            .iter()
            .find(|r| r["id"] == group_id)
            .ok_or_else(|| bad("scoped registered Group absent"))?;
        let ids = rows(&group["members"], "Group members")?
            .iter()
            .map(|r| r.as_str().ok_or_else(|| bad("scoped Group ID")))
            .collect::<Result<BTreeSet<_>>>()?;
        let affected = rows(&proof["affected_instance_ids"], "affected roots")?
            .iter()
            .map(|r| r.as_str().ok_or_else(|| bad("affected root ID")))
            .collect::<Result<BTreeSet<_>>>()?;
        if affected != ids {
            return Err(bad(
                "scoped edit affected roots differ from current floor Group",
            ));
        }
        for key in ["layers", "materials", "objects", "definitions"] {
            let a = rows(&g[key], key)?;
            let b = rows(&h[key], key)?;
            if b.len() < a.len() || &b[..a.len()] != a.as_slice() {
                return Err(bad(
                    "scoped edit changed existing definition/material/geometry rows",
                ));
            }
        }
        let old_roots = rows(&g["instances"], "old roots")?;
        let new_roots = rows(&h["instances"], "new roots")?;
        if old_roots.len() != new_roots.len() {
            return Err(bad("scoped edit changed root inventory"));
        }
        for (a, b) in old_roots.iter().zip(new_roots) {
            let mut comparable = b.clone();
            if ids.contains(a["id"].as_str().ok_or_else(|| bad("root ID"))?) {
                if a["definition"] == b["definition"] {
                    return Err(bad("selected root not forked"));
                }
                comparable["definition"] = a["definition"].clone();
            }
            if &comparable != a {
                return Err(bad("scoped edit altered earlier root or root placement"));
            }
        }
        let mut new = self.clone();
        new.checkpoint = c.checkpoint.clone();
        new.sha = c.checkpoint_sha256.clone();
        new.revision = self.revision + 1;
        new.boxes = actual_material_bounds_with_analytic(h, new.count, &self.boxes)?;
        let r = &mut new.receipt;
        r["scoped_revision_source_checkpoint_sha256"] = json!(self.sha);
        r["scoped_revision"] = proof.clone();
        r["cross_floor_reuse_before_scoped_revision_verified"] =
            r["cross_floor_definition_reuse_verified"].clone();
        r["reused_definition_ids_before_scoped_revision"] = r["reused_definition_ids"].clone();
        r["cross_floor_definition_reuse_verified"] = json!(false);
        r["reused_definition_ids"] = json!([]);
        r["native_checkpoint_sha256"] = json!(new.sha);
        r["native_revision"] = json!(new.revision);
        r["preview"] = draft.receipt["preview"].clone();
        r["nominal_material_bounds_conservative_after_reduction"] = json!(false);
        if let Some(base) = r["elevation_mm"].as_i64() {
            r["current_floor_cross_level_review"] = cross_level_review::project(
                h,
                &r["group_id"],
                base,
                r["next_elevation_mm"].as_i64(),
                r["floor_occurrences"].as_u64().unwrap_or(0),
                &new.declared_uses,
            );
        }
        // Existing definitions are unchanged and remain valid prior reuse
        // catalog entries. New fork variants are not yet offered for reuse.
        json_new(&dir.join("stage.json"), r)?;
        Ok(new)
    }
    pub(crate) fn reuse_catalog(&self) -> Value {
        if self.accepted {
            json!(self.reuse_catalog)
        } else {
            json!([])
        }
    }
    /// Only bounded architectural summary may enter independent model review;
    /// the full native append receipt (including local paths) remains on host.
    pub(crate) fn review_summary(&self) -> Value {
        json!({"level_id":self.receipt["level_id"],"group":self.receipt["group"],"group_id":self.receipt["group_id"],"elevation_mm":self.receipt["elevation_mm"],"anchor_id":self.receipt["anchor_id"],"world_anchor_xy_mm":self.receipt["world_anchor_xy_mm"],"floor_occurrences":self.receipt["floor_occurrences"],"native_occurrences":self.count,"native_revision":self.revision,"checkpoint_sha256":self.sha,"same_history_append_verified":self.receipt["same_history_append_verified"],"previous_floor_geometry_and_graph_preserved":self.receipt["previous_floor_geometry_and_graph_preserved"],"nominal_cross_level_occurrences":self.receipt["nominal_cross_level_occurrences"],"current_floor_cross_level_review":self.receipt["current_floor_cross_level_review"],"analytic_current_floor":self.receipt["analytic_current_floor"],"stair_family_regeneration":self.receipt["stair_family_regeneration"],"room_enclosure_families":self.receipt["room_enclosure_families"].as_array().map(|rows|rows.iter().map(|r|json!({"prototype":r["prototype"],"space_annotation":r["space_annotation"],"wall_thickness_mm":r["parameter_recipe"]["thickness_mm"],"entry":r["parameter_recipe"]["entry"],"entrance_clear_volume_mm":r["entrance_clear_volume_mm"]})).collect::<Vec<_>>()),"current_floor_scoped_reduction":self.receipt.get("scoped_revision").map(|r|json!({"scope":r["scope"],"choice":r["choice"],"base_revision":r["base_revision"],"revision":r["revision"],"affected_instance_count":r["affected_instance_ids"].as_array().map(Vec::len),"material_subset_only":true,"earlier_floor_and_definition_preserved":true})),"survey_verified":false})
    }
    pub(crate) fn supervisor_candidate(
        &self,
        dir: &Path,
        context: Value,
    ) -> Result<SupervisorCandidate> {
        let preview = dir.join("preview/preview.png");
        let report = dir.join("preview/complete.json");
        let preview_pin = digest_file(&preview, 16 * 1024 * 1024)?;
        let report_pin = digest_file(&report, 65536)?;
        Ok(SupervisorCandidate {
            checkpoint: self.checkpoint.clone(),
            checkpoint_sha256: self.sha.clone(),
            preview,
            preview_sha256: preview_pin,
            preview_receipt: report,
            preview_receipt_sha256: report_pin,
            document_summary: context,
        })
    }
    pub(crate) fn accept_supervisor(
        &mut self,
        review: &SupervisorReview,
        dir: &Path,
    ) -> Result<()> {
        let preview_pin = digest_file(&dir.join("preview/preview.png"), 16 * 1024 * 1024)?;
        if review.state != SupervisorState::Reviewed
            || review.decision != Some(SupervisorDecision::Accept)
            || review.checkpoint_sha256 != self.sha
            || review.preview_sha256 != preview_pin
            || review.project_write_authorized
            || review
                .provider_receipt
                .as_ref()
                .is_none_or(|r| r["usage_complete"] != true)
        {
            return Err(bad(
                "current floor requires independent accepted review before following floor",
            ));
        }
        json_new(
            &dir.join("accepted-review.json"),
            &serde_json::to_value(review).map_err(|_| bad("floor supervisor receipt encoding"))?,
        )?;
        self.accepted = true;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
    };
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    fn recipe(level: &str, z: i64) -> Value {
        let part = |key: &str, role: &str, o: [i64; 3], s: [i64; 3]| json!({"key":key,"role":role,"material":"white","rect":{"origin_mm":o,"size_mm":s},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Synthetic editable floor, nominal only"});
        let proto = format!("{level}-bay");
        let recipe = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("public-{level}"),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"white","rgb":[220,220,220]}],"prototypes":[{"key":proto,"extent_mm":[2000,1200,2000],"parts":[part("slab","floor",[0,0,0],[2000,1200,100]),part("left","wall",[0,0,100],[100,1200,1900]),part("right","wall",[1900,0,100],[100,1200,1900])],"protected_voids":[{"origin_mm":[100,0,100],"size_mm":[1800,1200,1900]}]}],"instances":[{"key":format!("{level}-west"),"prototype":proto,"group":level,"origin_mm":[0,0,z]},{"key":format!("{level}-east"),"prototype":proto,"group":level,"origin_mm":[2000,0,z]}]});
        recipe
    }
    fn candidate(level: &str, z: i64) -> Value {
        mcp_candidate(&recipe(level, z))
    }
    fn mcp_candidate(recipe: &Value) -> Value {
        let mut mcp = crate::mcp::LocalAgentMcp::default();
        let deadline = Instant::now() + Duration::from_secs(10);
        for frame in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"floor-stage-test","version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        ] {
            mcp.exchange(&serde_json::to_vec(&frame).unwrap(), deadline)
                .unwrap();
        }
        let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_component_layout","arguments":recipe}});
        let reply: Value = serde_json::from_slice(
            &mcp.exchange(&serde_json::to_vec(&call).unwrap(), deadline)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        reply["result"]["structuredContent"].clone()
    }
    fn review(head: &mut FloorHead, stage: &Path, native_curl: &Path, curl_sha: &str) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(60)))
                .unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut len = None;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = Some(v.trim().parse::<usize>().unwrap());
                }
            }
            let mut raw = vec![0; len.unwrap()];
            reader.read_exact(&mut raw).unwrap();
            let request: Value = serde_json::from_slice(&raw).unwrap();
            assert!(request["messages"][1]["content"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["image_url"]["url"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("data:image/png;base64,"))));
            let answer = json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null});
            let chunk = json!({"object":"chat.completion.chunk","id":"floor-review","model":"fixture","choices":[{"index":0,"delta":{"content":answer.to_string()},"finish_reason":"stop"}]});
            let usage = json!({"object":"chat.completion.chunk","id":"floor-review","model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
            let body = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\n{}",body.len(),body).unwrap();
        });
        let config =
            CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 120)
                .unwrap()
                .with_max_task_tokens(80000)
                .unwrap();
        let mut supervisor = CompatibleHost::new(
            config,
            native_curl.to_path_buf(),
            curl_sha.to_owned(),
            true,
            CancelToken::default(),
        )
        .unwrap();
        let c = head
            .supervisor_candidate(
                stage,
                json!({"floor_stage_scope":head.receipt,"pending_levels_not_expected":true}),
            )
            .unwrap();
        let result = supervisor
            .supervise_once(
                "Review the registered floor stage of this generic nominal editable assembly.",
                &[],
                &c,
                true,
                None,
            )
            .unwrap();
        server.join().unwrap();
        assert_eq!(result.decision, Some(SupervisorDecision::Accept));
        head.accept_supervisor(&result, stage).unwrap();
    }
    #[test]
    #[ignore = "requires explicitly pinned actual native kernel with append-document and curl"]
    fn actual_two_floor_native_append_and_review() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_ROOT").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
        let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
        let curl_sha = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
        fs::create_dir(&root).unwrap();
        let mut old = None;
        for (i, (level, z)) in [("level-one", 0), ("level-two", 2000)]
            .into_iter()
            .enumerate()
        {
            let scope = FloorScope {
                level_id: level.into(),
                group: level.into(),
                elevation_mm: z,
                next_elevation_mm: Some(z + 2000),
                anchor_id: "common-anchor".into(),
                world_anchor_xy_mm: [0, 0],
            };
            let candidate = candidate(level, z);
            let draft = root.join(format!("draft-{i}"));
            let binding =
                json!({"source_evidence":{"state":"explicit_concept"},"test_fixture":true});
            let result = run_agent_draft(&candidate, &binding, &native, &pin, &draft).unwrap();
            assert_eq!(result["actual_occurrence_bounds_checked"], 6);
            let stage = root.join(format!("floor-{i}"));
            let mut head =
                stage_verified_floor(&scope, &draft, old.as_ref(), &native, &pin, &stage).unwrap();
            assert_eq!(head.count, (i as u64 + 1) * 6);
            assert_eq!(head.receipt["same_history_append_verified"], i != 0);
            assert!(!head.accepted);
            review(&mut head, &stage, &curl, &curl_sha);
            assert!(head.accepted);
            old = Some(head);
        }
        let h = old.unwrap();
        assert_eq!(h.count, 12);
        let cp = read_cp(&h.checkpoint, &h.sha).unwrap();
        assert_eq!(
            rows(&graph(&cp).unwrap()["groups"], "groups")
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            rows(&graph(&cp).unwrap()["definitions"], "definitions")
                .unwrap()
                .len(),
            2
        );
    }
    #[test]
    #[ignore = "requires explicitly pinned native carrier with cross-floor reuse and curl"]
    fn actual_two_floor_reused_block_through_mcp() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_ROOT").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
        let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
        let curl_sha = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
        fs::create_dir(&root).unwrap();
        let mut old: Option<FloorHead> = None;
        for (i, (level, z)) in [("level-one", 0), ("level-two", 2000)]
            .into_iter()
            .enumerate()
        {
            let scope = FloorScope {
                level_id: level.into(),
                group: level.into(),
                elevation_mm: z,
                next_elevation_mm: Some(z + 2000),
                anchor_id: "common-anchor".into(),
                world_anchor_xy_mm: [0, 0],
            };
            let mut r = recipe(level, z);
            let reuse_ids = if let Some(h) = old.as_ref() {
                let catalog = h.reuse_catalog();
                assert_eq!(catalog.as_array().unwrap().len(), 1);
                let id = catalog[0]["definition_id"].as_str().unwrap().to_owned();
                let proto = catalog[0]["prototype_key"].clone();
                r["prototypes"] = json!([]);
                r["materials"] = json!([]);
                for instance in r["instances"].as_array_mut().unwrap() {
                    instance["prototype"] = proto.clone();
                }
                let proof = reuse::expand_selected_reuse(
                    &json!({"reuse_catalog":catalog}),
                    &[id.clone()],
                    &mut r,
                )
                .unwrap();
                assert_eq!(proof["definition_ids"], json!([id]));
                proof["definition_ids"].clone()
            } else {
                Value::Null
            };
            let raw = serde_json::to_vec(&r).unwrap();
            let candidate = mcp_candidate(&r);
            let draft = root.join(format!("draft-{i}"));
            let binding = json!({"arguments_sha256":digest(&raw),"source_evidence":{"state":"explicit_concept","floor_reuse_definition_ids":reuse_ids},"test_fixture":true});
            let result = crate::reference_runner::component_refinement::run_accepted_layout(
                &raw, &candidate, &binding, &native, &pin, &draft,
            )
            .unwrap();
            assert_eq!(result["actual_occurrence_bounds_checked"], 6);
            let stage = root.join(format!("floor-{i}"));
            let mut h =
                stage_verified_floor(&scope, &draft, old.as_ref(), &native, &pin, &stage).unwrap();
            assert_eq!(h.receipt["cross_floor_definition_reuse_verified"], i != 0);
            review(&mut h, &stage, &curl, &curl_sha);
            old = Some(h);
        }
        let h = old.unwrap();
        let cp = read_cp(&h.checkpoint, &h.sha).unwrap();
        let graph = graph(&cp).unwrap();
        assert_eq!(rows(&graph["definitions"], "definitions").unwrap().len(), 1);
        assert_eq!(rows(&graph["groups"], "groups").unwrap().len(), 2);
        assert_eq!(rows(&graph["instances"], "instances").unwrap().len(), 4);
        assert_eq!(h.count, 12);
        assert_eq!(h.receipt["same_history_append_verified"], true);
        assert_eq!(
            h.receipt["native_append_receipt"]["reused_definitions"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

#[cfg(test)]
mod actual_cross_floor_recovery_probe {
    use super::*;
    #[test]
    #[ignore = "actual owner-retained rectangular floor checkpoints, read-only"]
    fn actual_current_native_cross_floor_conflicts() {
        let old_path = PathBuf::from(std::env::var_os("TOMOAI_CONFLICT_PRIOR_CP").unwrap());
        let new_path = PathBuf::from(std::env::var_os("TOMOAI_CONFLICT_CURRENT_CP").unwrap());
        let old_pin = digest_file(&old_path, MAX_CP as u64).unwrap();
        let new_pin = digest_file(&new_path, MAX_CP as u64).unwrap();
        let old = read_cp(&old_path, &old_pin).unwrap();
        let new = read_cp(&new_path, &new_pin).unwrap();
        let old_count = std::env::var("TOMOAI_CONFLICT_PRIOR_COUNT")
            .unwrap()
            .parse()
            .unwrap();
        let new_count = std::env::var("TOMOAI_CONFLICT_CURRENT_COUNT")
            .unwrap()
            .parse()
            .unwrap();
        let old_boxes = actual_material_bounds(graph(&old).unwrap(), old_count).unwrap();
        let new_boxes = actual_material_bounds(graph(&new).unwrap(), new_count).unwrap();
        let head = FloorHead {
            checkpoint: old_path.clone(),
            sha: old_pin.clone(),
            revision: old["revision"].as_u64().unwrap(),
            count: old_count,
            receipt: json!({}),
            boxes: old_boxes,
            voids: vec![],
            accepted: true,
            reuse_catalog: vec![],
            declared_uses: BTreeMap::new(),
        };
        let conflict = cross_floor_conflicts(&new_boxes, &[], &head)
            .unwrap()
            .unwrap();
        assert_eq!(
            conflict["conflict_count"],
            std::env::var("TOMOAI_CONFLICT_EXPECTED")
                .unwrap()
                .parse::<u64>()
                .unwrap()
        );
        assert_eq!(conflict["classification"], "evidence_insufficient");
        assert_eq!(digest_file(&old_path, MAX_CP as u64).unwrap(), old_pin);
        assert_eq!(digest_file(&new_path, MAX_CP as u64).unwrap(), new_pin);
        let out = PathBuf::from(std::env::var_os("TOMOAI_CONFLICT_PROOF").unwrap());
        json_new(&out, &conflict).unwrap();
    }
}

#[cfg(test)]
mod actual_checkpoint_budget_probe {
    use super::*;

    // Explicit generic native source artifacts, authored independently by the
    // real kernel. This is a capacity witness, not a synthetic padded JSON.
    #[test]
    #[ignore = "requires an actual generic native checkpoint over 128 MiB and compatible carrier"]
    fn actual_large_native_checkpoint_append_budget() {
        let env_path = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
        let native = env_path("TOMOAI_LARGE_CP_NATIVE");
        let target = env_path("TOMOAI_LARGE_CP_TARGET");
        let source = env_path("TOMOAI_LARGE_CP_SOURCE");
        let out = env_path("TOMOAI_LARGE_CP_OUT");
        let pin = |name: &str| std::env::var(name).unwrap();
        let native_pin = pin("TOMOAI_LARGE_CP_NATIVE_SHA");
        let target_pin = pin("TOMOAI_LARGE_CP_TARGET_SHA");
        let source_pin = pin("TOMOAI_LARGE_CP_SOURCE_SHA");
        let legacy_cap = 128 * 1024 * 1024;
        assert!(fs::metadata(&target).unwrap().len() > legacy_cap);
        assert!(digest_file(&target, legacy_cap).is_err());
        let old = crate::reference_runner::read_checkpoint(&target, &target_pin).unwrap();
        let src = crate::reference_runner::read_checkpoint(&source, &source_pin).unwrap();
        let rev = old["revision"].as_u64().unwrap();
        fs::create_dir(&out).unwrap();
        let output = out.join("successor.checkpoint.json");
        let receipt = append_native_checkpoint(
            &native,
            &native_pin,
            &target,
            &target_pin,
            rev,
            &source,
            &source_pin,
            &output,
            &out,
            &BTreeSet::new(),
        )
        .unwrap();
        let successor_pin = digest_file(&output, MAX_CP as u64).unwrap();
        assert!(fs::metadata(&output).unwrap().len() > legacy_cap);
        assert_eq!(receipt["checkpoint_sha256"], successor_pin);
        assert_eq!(receipt["revision"], rev + 1);
        let after = crate::reference_runner::read_checkpoint(&output, &successor_pin).unwrap();
        verify_append(&old, &src, &after, &BTreeSet::new()).unwrap();
        assert_eq!(digest_file(&target, MAX_CP as u64).unwrap(), target_pin);
        assert_eq!(digest_file(&source, MAX_CP as u64).unwrap(), source_pin);
        println!("actual native checkpoint append bytes {} -> {}, revision {} -> {} (source bytes unchanged)", fs::metadata(&target).unwrap().len(), fs::metadata(&output).unwrap().len(), rev, rev+1);
    }
}
