//! Trusted local-picker manifest creation, not a provider/MCP permission.
use super::*;

pub enum VisibleSelection {
    AllSelectedVolumesExplicitly,
    OnlyIds(Vec<String>),
}
pub struct SelectedModelFiles {
    pub card_id: String,
    pub manifest_path: PathBuf,
    pub asset_path: Option<PathBuf>,
}
pub struct SelectedCatalogFiles {
    pub batch_paths: Vec<PathBuf>,
    pub visible: VisibleSelection,
    pub detail_ids: Vec<String>,
    pub model_choices: Vec<SelectedModelFiles>,
}
pub struct PreparedHostManifest {
    bytes: Vec<u8>,
    sha256: String,
    counts: Value,
}
fn picker_path(p: &Path, ext: &str) -> bool {
    path_type(p, ext) && p.to_str().is_some_and(|s| !s.is_empty() && s.len() <= 4096)
}
fn pinned_path(p: &Path, f: &LoadedFile) -> Value {
    json!({"path":p,"sha256":f.sha256})
}
fn charge_manifest(total: &mut usize, v: &Value) -> Result<()> {
    let n = serde_json::to_vec(v)
        .map_err(|_| bad("local manifest row serialization"))?
        .len();
    *total = total
        .checked_add(n)
        .filter(|n| *n <= MAX_HOST_MANIFEST)
        .ok_or_else(|| cap("local host manifest budget"))?;
    Ok(())
}
pub fn prepare_manifest_from_local_selection(
    s: &SelectedCatalogFiles,
) -> Result<PreparedHostManifest> {
    if !(1..=MAX_BATCHES).contains(&s.batch_paths.len())
        || s.model_choices.len() > MAX_CATALOG_CARDS
    {
        return Err(cap("local manifest selection budget"));
    }
    if let VisibleSelection::OnlyIds(ids) = &s.visible {
        unique_ids(ids, MAX_CATALOG_CARDS, false)?;
    }
    unique_ids(&s.detail_ids, 64, true)?;
    let mut paths = BTreeSet::new();
    let mut total = 0usize;
    let mut files = Vec::new();
    let mut batch_rows = Vec::new();
    let mut encoded = 0usize;
    for p in &s.batch_paths {
        if !picker_path(p, "jsonl") || !paths.insert(p) {
            return Err(bad("invalid or duplicate selected volume"));
        }
        let remaining = MAX_CATALOG_BYTES
            .checked_sub(total)
            .ok_or_else(|| cap("local catalog total byte budget"))?;
        let f = snapshot_local(p, remaining.min(MAX_LIBRARY_BYTES))?;
        total += f.bytes.len();
        let row = pinned_path(p, &f);
        charge_manifest(&mut encoded, &row)?;
        batch_rows.push(row);
        files.push(f);
    }
    let index = make_catalog(&files)?;
    let visible = match &s.visible {
        VisibleSelection::AllSelectedVolumesExplicitly => {
            index.entries.keys().cloned().collect::<Vec<_>>()
        }
        VisibleSelection::OnlyIds(ids) => ids.clone(),
    };
    let v = unique_ids(&visible, MAX_CATALOG_CARDS, false)?;
    if v.iter().any(|id| !index.entries.contains_key(*id)) {
        return Err(bad("selected card ID absent from pinned catalog"));
    }
    let d = unique_ids(&s.detail_ids, 64, true)?;
    if !d.is_subset(&v) {
        return Err(bad("detail selection outside visible scope"));
    }
    charge_manifest(&mut encoded, &json!(visible))?;
    charge_manifest(&mut encoded, &json!(s.detail_ids))?;
    let mut seen = BTreeSet::new();
    let (mut mb, mut ab, mut bound) = (0usize, 0usize, 0usize);
    let mut models = Vec::new();
    for m in &s.model_choices {
        if !v.contains(m.card_id.as_str())
            || !seen.insert(m.card_id.as_str())
            || !picker_path(&m.manifest_path, "json")
        {
            return Err(bad("invalid or duplicate local model selection"));
        }
        let remain = MAX_SELECTED_MANIFEST_BYTES
            .checked_sub(mb)
            .ok_or_else(|| cap("selected manifest budget"))?;
        let f = snapshot_local(&m.manifest_path, MAX_MANIFEST.min(remain))?;
        mb += f.bytes.len();
        index.locate_declared_model(&m.card_id, f.pin())?;
        let asset = if let Some(p) = &m.asset_path {
            if !picker_path(p, "3dm") {
                return Err(bad("invalid selected model file"));
            }
            let remain = MAX_SELECTED_MODEL_BYTES
                .checked_sub(ab)
                .ok_or_else(|| cap("selected asset budget"))?;
            let a = snapshot_local(p, MAX_MODEL.min(remain))?;
            ab += a.bytes.len();
            index.bind_model(&m.card_id, f.pin(), a.pin())?;
            bound += 1;
            pinned_path(p, &a)
        } else {
            Value::Null
        };
        let row = json!({"card_id":m.card_id,"manifest":pinned_path(&m.manifest_path,&f),"selected_asset":asset});
        charge_manifest(&mut encoded, &row)?;
        models.push(row);
    }
    let manifest = json!({"schema":HOST_SCHEMA,"batches":batch_rows,"visible_card_ids":visible,"detail_selected_card_ids":s.detail_ids,"model_selections":models,"native_inspection":null});
    let bytes = serde_json::to_vec(&manifest).map_err(|_| bad("local manifest encoding"))?;
    if bytes.len() > MAX_HOST_MANIFEST {
        return Err(cap("local host manifest byte budget"));
    }
    let sha256 = hash(&bytes);
    Ok(PreparedHostManifest {
        bytes,
        sha256,
        counts: json!({"card_count":index.card_count(),"volume_count":files.len(),"visible_card_count":v.len(),"detail_selected_card_count":d.len(),"model_manifest_count":seen.len(),"selected_asset_bound_count":bound}),
    })
}
impl PreparedHostManifest {
    /// Explicit, fresh local destination. No auto creation of parents or replay.
    pub fn publish_new(self, p: &Path) -> Result<Value> {
        if !picker_path(p, "json")
            || p.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::CurDir
                )
            })
        {
            return Err(bad("canonical absolute new local manifest path required"));
        }
        let parent = p
            .parent()
            .ok_or_else(|| bad("local manifest output parent"))?;
        if !parent.is_dir()
            || fs::canonicalize(parent)
                .map_err(|_| bad("local manifest output parent unavailable"))?
                != parent
        {
            return Err(bad("canonical local manifest parent required"));
        }
        let mut o = fs::OpenOptions::new();
        o.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o
            .open(p)
            .map_err(|_| bad("new local manifest output unavailable"))?;
        f.write_all(&self.bytes)
            .and_then(|_| f.sync_all())
            .map_err(|_| {
                Fault::new(
                    ErrorCode::Unknown,
                    "local manifest write incomplete; do not reuse",
                )
            })?;
        Ok(
            json!({"schema":"tomoai.construction-local-manifest-created/1","manifest_path":p,"manifest_sha256":self.sha256,"counts":self.counts,"rights_status":"unknown_local_review_only","model_egress_authorized":false,"public_redistribution_authorized":false,"execution_authorized":false}),
        )
    }
}
