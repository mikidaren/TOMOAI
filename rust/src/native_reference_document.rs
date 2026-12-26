//! Attach existing loose native references to an isolated authored document.
//! No geometry regeneration, no target project write and no claim of source
//! drawing hierarchy completeness. PDF and DWG share this host-only carrier.
use crate::{
    agent_cad_binding::native_stdout,
    reference_runner::{digest_file, MAX_NATIVE_CHECKPOINT_BYTES},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceEntityKind {
    Curve,
    Body,
    Point,
}
impl ReferenceEntityKind {
    fn name(self) -> &'static str {
        match self {
            Self::Curve => "curve",
            Self::Body => "body",
            Self::Point => "point",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LooseReferenceRoot {
    pub entity_id: String,
    pub kind: ReferenceEntityKind,
    pub layer_label: String,
    /// Source RGB when verified, otherwise new neutral derived layer.
    pub layer_rgb: Option<[u8; 3]>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn write(path: &Path, v: &Value) -> Result<()> {
    let b = serde_json::to_vec(v).map_err(|_| bad("reference document receipt encoding"))?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(&b))
        .map_err(|_| bad("cannot write fresh reference document artifact"))
}
fn native(native: &Path, cwd: &Path, args: &[&OsStr]) -> Result<Value> {
    let b = native_stdout(native, cwd, args, 8 * 1024 * 1024)?;
    crate::request::strict_json_bounded(&b, 8 * 1024 * 1024)
        .map_err(|_| bad("invalid native reference document receipt"))
}
fn checkpoint(p: &Path) -> Result<Value> {
    if fs::metadata(p)
        .map_err(|_| bad("reference checkpoint metadata unavailable"))?
        .len()
        > MAX_NATIVE_CHECKPOINT_BYTES as u64
    {
        return Err(bad("reference checkpoint exceeds native budget"));
    }
    let bytes = fs::read(p).map_err(|_| bad("reference checkpoint unavailable"))?;
    serde_json::from_slice(&bytes).map_err(|_| bad("invalid native reference checkpoint"))
}
fn uuid(domain: &str, key: &str) -> String {
    let mut s = Sha256::digest(format!("{domain}\0{key}").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        .into_bytes();
    s[12] = b'4';
    s[16] = b'8';
    let s = std::str::from_utf8(&s).expect("hex");
    format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..32]
    )
}
fn layer(id: &str, name: &str, parent: Option<&str>, rgb: [u8; 3]) -> Value {
    json!({"id":id,"name":name,"parent":parent,"material":null,"color":[rgb[0],rgb[1],rgb[2],0],"plot_color":[0,0,0,0],"plot_weight_mm":0.25,"visible":true,"locked":false,"expanded":true})
}
fn document_edit(kind: &str, data: Value) -> Value {
    json!({"type":"document_edit","edit":{"kind":kind,"edit":data}})
}
fn cold(
    native_path: &Path,
    cwd: &Path,
    cp: &Path,
    rev: u64,
    rows: &[LooseReferenceRoot],
    descriptors: Option<&[Value]>,
    prefix: &str,
) -> Result<()> {
    let revision = rev.to_string();
    for (i, chunk) in rows.chunks(64).enumerate() {
        let mut args = vec![
            OsStr::new("kernel"),
            OsStr::new("context"),
            cp.as_os_str(),
            OsStr::new("--expect-revision"),
            OsStr::new(&revision),
        ];
        for r in chunk {
            args.extend([OsStr::new("--entity-id"), OsStr::new(&r.entity_id)]);
        }
        let c = native(native_path, cwd, &args)?;
        let entities = c["requested_entities"]
            .as_array()
            .ok_or_else(|| bad("reference document cold rows missing"))?;
        if c["revision"] != rev
            || c["geometry_units"] != "m"
            || c["active_kernel_entity_count"] != rows.len()
            || entities.len() != chunk.len()
        {
            return Err(bad("reference document root scope differs"));
        }
        for (j, r) in chunk.iter().enumerate() {
            let actual = entities
                .iter()
                .find(|x| x["entity_id"] == r.entity_id)
                .ok_or_else(|| bad("native reference root absent"))?;
            if actual["kind"] != r.kind.name() {
                return Err(bad("native reference root kind differs"));
            }
            if let Some(d) = descriptors {
                let want = &d[i * 64 + j];
                if actual["document_object_id"] != want["id"]
                    || actual["layer_id"] != want["layer"]
                    || actual["object_mode"] != "normal"
                {
                    return Err(bad("authored reference root binding mismatch"));
                }
            } else if !actual["document_object_id"].is_null() {
                return Err(bad("source reference roots are not loose"));
            }
        }
        write(&cwd.join(format!("{prefix}-{i:03}.json")), &c)?;
    }
    Ok(())
}
/// Trusted host only. Input must contain exactly all current loose roots.
/// Author one new isolated graph, preserving every existing native geometry
/// snapshot/history allocation. The one batch uses three internal history ticks;
/// the independent target-project append owns its own one-step Undo.
pub fn author_loose_reference_checkpoint(
    source: &Path,
    source_sha256: &str,
    revision: u64,
    rows: &[LooseReferenceRoot],
    native_path: &Path,
    native_pin: &str,
    out: &Path,
) -> Result<Value> {
    let check = || -> Result<()> {
        if digest_file(source, MAX_NATIVE_CHECKPOINT_BYTES as u64)? != source_sha256
            || digest_file(native_path, 256 * 1024 * 1024)? != native_pin
        {
            return Err(Fault::new(
                ErrorCode::Stale,
                "source checkpoint or native carrier pin changed",
            ));
        }
        Ok(())
    };
    if !source.is_absolute()
        || !native_path.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || rows.is_empty()
        || rows.len() > 1024
    {
        return Err(bad(
            "explicit pinned loose native roots and new isolated output required",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut labels = BTreeMap::new();
    for r in rows {
        if r.entity_id.is_empty() || !ids.insert(&r.entity_id) || r.layer_label.is_empty() {
            return Err(bad(
                "distinct native root IDs and nonempty derived layer labels required",
            ));
        }
        if let Some(old) = labels.insert(r.layer_label.clone(), r.layer_rgb) {
            if old != r.layer_rgb {
                return Err(bad("inconsistent provenance for one derived layer"));
            }
        }
    }
    check()?;
    let before = checkpoint(source)?;
    if before["revision"] != revision
        || before["current"].as_array().map(Vec::len) != Some(rows.len())
    {
        return Err(bad("source checkpoint revision/root count mismatch"));
    }
    let domain = format!(
        "tomoai-reference-document/1:{source_sha256}:{}",
        out.to_string_lossy()
    );
    let root = uuid(&domain, "root");
    let root_layer = layer(&root, "Imported reference geometry", None, [200, 200, 200]);
    let child = labels
        .iter()
        .enumerate()
        .map(|(i, (label, rgb))| {
            let id = uuid(&domain, &format!("layer:{i}"));
            (
                label.clone(),
                layer(&id, label, Some(&root), rgb.unwrap_or([200, 200, 200])),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let descriptors=rows.iter().map(|r|json!({"id":uuid(&domain,&format!("object:{}",r.entity_id)),"name":r.entity_id,
        "owner":{"kind":"model"},"mode":"normal","layer":child[&r.layer_label]["id"],"material":null,"material_source":"layer","geometry":{"kind":"session_entity","id":r.entity_id}})).collect::<Vec<_>>();
    let layer_edits = child
        .values()
        .map(|l| json!({"kind":"create","layer":l}))
        .collect::<Vec<_>>();
    let commands = vec![
        document_edit("initialize", root_layer.clone()),
        document_edit("layer", json!(layer_edits)),
        document_edit("attach", json!(descriptors)),
    ];
    fs::create_dir(out).map_err(|_| bad("cannot create new authored reference output"))?;
    cold(
        native_path,
        out,
        source,
        revision,
        rows,
        None,
        "source-cold",
    )?;
    let batch = json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":commands});
    let batch_path = out.join("attach.batch.json");
    write(&batch_path, &batch)?;
    check()?;
    let cp = out.join("authored.checkpoint.json");
    let r = native(
        native_path,
        out,
        &[
            OsStr::new("kernel"),
            OsStr::new("apply"),
            OsStr::new("--commands"),
            batch_path.as_os_str(),
            OsStr::new("--checkpoint-in"),
            source.as_os_str(),
            OsStr::new("--checkpoint-out"),
            cp.as_os_str(),
        ],
    )?;
    let next = revision
        .checked_add(3)
        .ok_or_else(|| bad("reference document revision overflow"))?;
    if r["ok"] != true
        || r["base_revision"] != revision
        || r["revision"] != next
        || r["command_count"] != 3
    {
        return Err(bad("native graph authoring receipt differs"));
    }
    write(&out.join("attach-receipt.json"), &r)?;
    let after = checkpoint(&cp)?;
    let old_edits = before["edits"]
        .as_array()
        .ok_or_else(|| bad("source native history missing"))?;
    let new_edits = after["edits"]
        .as_array()
        .ok_or_else(|| bad("authored native history missing"))?;
    if after["revision"] != next
        || ["snapshots", "current", "allocated", "allocated_topology"]
            .iter()
            .any(|k| before[*k] != after[*k])
        || new_edits.len() != old_edits.len() + 3
        || new_edits.get(..old_edits.len()) != Some(old_edits.as_slice())
    {
        return Err(bad(
            "native geometry or predecessor history changed during root authoring",
        ));
    }
    let graph = &new_edits
        .last()
        .ok_or_else(|| bad("native authored graph missing"))?["document"];
    let actual_layers = graph["layers"]
        .as_array()
        .ok_or_else(|| bad("native authored layers missing"))?;
    let expected_layers = std::iter::once(&root_layer)
        .chain(child.values())
        .collect::<Vec<_>>();
    if graph["objects"] != json!(descriptors)
        || graph["unit_system"] != 4
        || graph["metres_per_unit"] != 1.0
        || actual_layers.len() != expected_layers.len()
        || expected_layers.iter().any(|l| !actual_layers.contains(l))
        || graph["definitions"] != json!([])
        || graph["instances"] != json!([])
        || graph["groups"] != json!([])
    {
        return Err(bad("actual authored document graph differs"));
    }
    let sha = digest_file(&cp, MAX_NATIVE_CHECKPOINT_BYTES as u64)?;
    cold(
        native_path,
        out,
        &cp,
        next,
        rows,
        Some(&descriptors),
        "authored-cold",
    )?;
    check()?;
    if digest_file(&cp, MAX_NATIVE_CHECKPOINT_BYTES as u64)? != sha {
        return Err(Fault::new(
            ErrorCode::Stale,
            "authored native checkpoint changed",
        ));
    }
    let result = json!({"schema":"tomoai.authored-native-reference/1","native_checkpoint":{"path":cp,"sha256":sha,"revision":next},"source_checkpoint_sha256":source_sha256,"source_revision":revision,"authoring_history_steps":3,"native_batch_count":1,"source_layer_bindings":child.iter().map(|(label,row)|json!({"derived_label":label,"layer_id":row["id"]})).collect::<Vec<_>>(),"root_bindings":descriptors.iter().zip(rows).map(|(d,r)|json!({"entity_id":r.entity_id,"kind":r.kind,"object_id":d["id"],"layer_id":d["layer"],"derived_layer_label":r.layer_label})).collect::<Vec<_>>(),"native_geometry_preserved":true,"source_history_preserved":true,"source_document_reconstructed":false,"project_write_authorized":false});
    write(&out.join("authored-result.json"), &result)?;
    Ok(result)
}
