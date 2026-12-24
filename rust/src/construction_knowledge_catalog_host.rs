//! Explicit owner-local host manifest adapter. This is deliberately separate
//! from the model/provider MCP discovery path. The caller selects and pins
//! local real files; subsequent RPC frames cannot supply paths or permissions.
use super::*;
use super::{
    declared_review::LocalDeclaredReview,
    local_mcp::{AssetSelection, LocalCatalogStdio, LocalCatalogTools, ManifestSelection},
    native_diagnostics::{LocalNativeHost, SelectedModelInspection},
};
use std::{
    fs::{self, File},
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
};

pub const HOST_SCHEMA: &str = "tomoai.construction-local-host/2";
const MAX_HOST_MANIFEST: usize = 512 * 1024;
const MAX_SELECTED_MODEL_BYTES: usize = 256 * 1024 * 1024;
const MAX_SELECTED_MANIFEST_BYTES: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalFilePin {
    path: PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelChoice {
    card_id: String,
    manifest: LocalFilePin,
    selected_asset: Option<LocalFilePin>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeChoice {
    card_id: String,
    executable: LocalFilePin,
    new_private_scratch: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostManifest {
    schema: String,
    batches: Vec<LocalFilePin>,
    visible_card_ids: Vec<String>,
    detail_selected_card_ids: Vec<String>,
    model_selections: Vec<ModelChoice>,
    native_inspection: Option<NativeChoice>,
}
struct LoadedFile {
    bytes: Vec<u8>,
    sha256: String,
}
impl LoadedFile {
    fn pin(&self) -> PinnedBatch<'_> {
        PinnedBatch {
            bytes: &self.bytes,
            sha256: &self.sha256,
        }
    }
}
struct LoadedModel {
    card_id: String,
    manifest: LoadedFile,
    asset: Option<LoadedFile>,
}

fn snapshot_local(path: &Path, max: usize) -> Result<LoadedFile> {
    if !path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
        || fs::canonicalize(path).map_err(|_| bad("pinned local catalog input unavailable"))?
            != path
    {
        return Err(bad("canonical absolute pinned local catalog file required"));
    }
    let before =
        fs::symlink_metadata(path).map_err(|_| bad("pinned local catalog input unavailable"))?;
    if !before.is_file()
        || before.file_type().is_symlink()
        || before.len() == 0
        || before.len() > max as u64
    {
        return Err(bad("pinned local catalog file type or budget"));
    }
    let f = File::open(path).map_err(|_| bad("pinned local catalog input unavailable"))?;
    let opened = f
        .metadata()
        .map_err(|_| bad("local catalog file metadata unavailable"))?;
    if !opened.is_file() || opened.len() != before.len() {
        return Err(bad("local catalog file identity differs"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened.ino() != before.ino() || opened.dev() != before.dev() {
            return Err(bad("local catalog file identity differs"));
        }
    }
    let mut bytes = Vec::new();
    f.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad("cannot read bounded local catalog file"))?;
    if bytes.len() as u64 != before.len()
        || bytes.len() > max
        || fs::canonicalize(path).map_err(|_| bad("local catalog file changed"))? != path
    {
        return Err(Fault::new(
            ErrorCode::Stale,
            "local catalog file pin differs",
        ));
    }
    let sha256 = hash(&bytes);
    Ok(LoadedFile { bytes, sha256 })
}
fn read_local(path: &Path, expected: &str, max: usize) -> Result<LoadedFile> {
    if !sha(expected) {
        return Err(bad("canonical absolute pinned local catalog file required"));
    }
    let file = snapshot_local(path, max)?;
    if file.sha256 != expected {
        return Err(Fault::new(
            ErrorCode::Stale,
            "local catalog file pin differs",
        ));
    }
    Ok(file)
}
#[path = "construction_knowledge_catalog_manifest.rs"]
pub mod manifest_builder;
fn path_type(p: &Path, ext: &str) -> bool {
    p.is_absolute()
        && p.extension()
            .and_then(|x| x.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(ext))
}
fn unique_ids(ids: &[String], max: usize, may_be_empty: bool) -> Result<BTreeSet<&str>> {
    if (!may_be_empty && ids.is_empty()) || ids.len() > max {
        return Err(cap("bounded host-selected card IDs required"));
    }
    let mut out = BTreeSet::new();
    for key in ids {
        if !id(key) || !out.insert(key.as_str()) {
            return Err(bad("invalid or duplicate host-selected card ID"));
        }
    }
    Ok(out)
}
fn config(path: &Path, expected: &str) -> Result<HostManifest> {
    let raw = read_local(path, expected, MAX_HOST_MANIFEST)?;
    let v = strict_json_bounded_depth(&raw.bytes, MAX_HOST_MANIFEST, 24)
        .map_err(|_| bad("invalid strict local catalog host manifest"))?;
    if v.get("native_inspection").is_none()
        || !v["model_selections"]
            .as_array()
            .is_some_and(|a| a.iter().all(|m| m.get("selected_asset").is_some()))
    {
        return Err(bad("explicit local optional fields required"));
    }
    let c: HostManifest = serde_json::from_value(v)
        .map_err(|_| bad("unknown or invalid local catalog host manifest field"))?;
    if c.schema != HOST_SCHEMA
        || !(1..=MAX_BATCHES).contains(&c.batches.len())
        || c.model_selections.len() > MAX_CATALOG_CARDS
    {
        return Err(bad("invalid bounded local catalog host manifest"));
    }
    let visible = unique_ids(&c.visible_card_ids, MAX_CATALOG_CARDS, false)?;
    let detail = unique_ids(&c.detail_selected_card_ids, 64, true)?;
    if !detail.is_subset(&visible) {
        return Err(bad("local detail selection outside visible scope"));
    }
    let mut batch_paths = BTreeSet::new();
    for b in &c.batches {
        if !path_type(&b.path, "jsonl") || !sha(&b.sha256) || !batch_paths.insert(&b.path) {
            return Err(bad("invalid or duplicate local volume declaration"));
        }
    }
    let mut model_ids = BTreeSet::new();
    for m in &c.model_selections {
        if !visible.contains(m.card_id.as_str())
            || !model_ids.insert(m.card_id.as_str())
            || !path_type(&m.manifest.path, "json")
            || !sha(&m.manifest.sha256)
            || m.selected_asset
                .as_ref()
                .is_some_and(|a| !path_type(&a.path, "3dm") || !sha(&a.sha256))
        {
            return Err(bad("invalid host-selected model declaration"));
        }
    }
    if let Some(n) = &c.native_inspection {
        if !visible.contains(n.card_id.as_str())
            || !c
                .model_selections
                .iter()
                .any(|m| m.card_id == n.card_id && m.selected_asset.is_some())
            || !n.executable.path.is_absolute()
            || !sha(&n.executable.sha256)
            || !n.new_private_scratch.is_absolute()
        {
            return Err(bad(
                "native inspection target lacks explicit host-selected model and local pin",
            ));
        }
    }
    Ok(c)
}
fn load_batches(c: &HostManifest) -> Result<Vec<LoadedFile>> {
    let mut total = 0usize;
    let mut out = Vec::new();
    for b in &c.batches {
        let remaining = MAX_CATALOG_BYTES
            .checked_sub(total)
            .ok_or_else(|| cap("local catalog host volume bytes"))?;
        let file = read_local(&b.path, &b.sha256, remaining.min(MAX_LIBRARY_BYTES))?;
        total += file.bytes.len();
        out.push(file);
    }
    Ok(out)
}
fn make_catalog(files: &[LoadedFile]) -> Result<LocalCatalog> {
    LocalCatalog::from_pinned_batches(&files.iter().map(LoadedFile::pin).collect::<Vec<_>>())
}
fn check_visible(c: &HostManifest, index: &LocalCatalog) -> Result<()> {
    if c.visible_card_ids
        .iter()
        .any(|v| !index.entries.contains_key(v))
    {
        return Err(bad("host-visible card ID absent from pinned catalog"));
    }
    Ok(())
}
fn load_models(c: &HostManifest, selected_id: Option<&str>) -> Result<Vec<LoadedModel>> {
    let mut manifest_bytes = 0usize;
    let mut asset_bytes = 0usize;
    let mut out = Vec::new();
    for m in c
        .model_selections
        .iter()
        .filter(|m| selected_id.is_none_or(|id| id == m.card_id))
    {
        let manifest_limit = MAX_SELECTED_MANIFEST_BYTES
            .checked_sub(manifest_bytes)
            .ok_or_else(|| cap("host model manifest aggregate bytes"))?;
        let manifest = read_local(
            &m.manifest.path,
            &m.manifest.sha256,
            MAX_MANIFEST.min(manifest_limit),
        )?;
        manifest_bytes += manifest.bytes.len();
        let asset = m
            .selected_asset
            .as_ref()
            .map(|a| {
                let remaining = MAX_SELECTED_MODEL_BYTES
                    .checked_sub(asset_bytes)
                    .ok_or_else(|| cap("host selected model aggregate bytes"))?;
                let v = read_local(&a.path, &a.sha256, MAX_MODEL.min(remaining))?;
                asset_bytes += v.bytes.len();
                Ok(v)
            })
            .transpose()?;
        out.push(LoadedModel {
            card_id: m.card_id.clone(),
            manifest,
            asset,
        });
    }
    Ok(out)
}
/// Local-only stdio. Manifest and its independent SHA come from the actual
/// owner CLI, never the subsequent RPC messages or a model-generated plan.
pub fn serve_stdio(
    host_manifest: &Path,
    pin: &str,
    input: impl BufRead,
    out: impl Write,
) -> Result<i32> {
    let c = config(host_manifest, pin)?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let models = load_models(&c, None)?;
    let manifests = models
        .iter()
        .map(|m| ManifestSelection {
            card_id: &m.card_id,
            manifest: m.manifest.pin(),
        })
        .collect::<Vec<_>>();
    let assets = models
        .iter()
        .filter_map(|m| {
            m.asset.as_ref().map(|a| AssetSelection {
                card_id: &m.card_id,
                selected_asset: a.pin(),
            })
        })
        .collect::<Vec<_>>();
    let tools = LocalCatalogTools::new(&index, &c.visible_card_ids, &manifests, &assets)?;
    LocalCatalogStdio::new(tools)
        .serve(input, out)
        .map_err(|_| Fault::new(ErrorCode::Unknown, "local catalog stdio transport failed"))
}
/// Small report of structured local migration. Does not load any model asset.
pub fn migration_summary_local(host_manifest: &Path, pin: &str) -> Result<Value> {
    let c = config(host_manifest, pin)?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let mut r = index.migration_summary();
    r["host_manifest_sha256"] = json!(pin);
    r["host_visible_card_count"] = json!(c.visible_card_ids.len());
    Ok(r)
}
/// Owner-local, independently pinned search hints. The same host manifest
/// determines visible cards; an alias hit does not select a card for detail.
pub fn search_aliases_local(
    host_manifest: &Path,
    pin: &str,
    alias_file: &Path,
    alias_pin: &str,
    query: &[String],
    limit: usize,
) -> Result<Value> {
    let c = config(host_manifest, pin)?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let search = super::alias_search::AliasSearch::from_pinned_local_file(
        &index,
        &c.visible_card_ids,
        alias_file,
        alias_pin,
    )?;
    let mut r = search.search(query, limit)?;
    r["host_manifest_sha256"] = json!(pin);
    Ok(r)
}
fn detail(
    host_manifest: &Path,
    pin: &str,
    read: impl FnOnce(&LocalDeclaredReview<'_>) -> Result<Value>,
) -> Result<Value> {
    let c = config(host_manifest, pin)?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let review = LocalDeclaredReview::new(&index, &c.detail_selected_card_ids)?;
    let mut r = read(&review)?;
    r["host_manifest_sha256"] = json!(pin);
    Ok(r)
}
pub fn review_parameter_local(
    host_manifest: &Path,
    pin: &str,
    card_id: &str,
    role: &str,
    key: &str,
) -> Result<Value> {
    detail(host_manifest, pin, |r| {
        r.review_declared_parameter(card_id, role, key)
    })
}
pub fn review_relationship_local(
    host_manifest: &Path,
    pin: &str,
    card_id: &str,
    from: &str,
    to: &str,
    kind: &str,
) -> Result<Value> {
    detail(host_manifest, pin, |r| {
        r.review_declared_relationship(card_id, from, to, kind)
    })
}
pub fn review_application_local(host_manifest: &Path, pin: &str, card_id: &str) -> Result<Value> {
    detail(host_manifest, pin, |r| {
        r.review_declared_application(card_id)
    })
}
/// Explicit independent local process request. This API is intentionally not
/// offered by local stdio or the ordinary agent. Only native_inspection.card_id
/// is admitted; no alternate executable or destination from a tool response.
pub fn inspect_selected_native_local(
    host_manifest: &Path,
    pin: &str,
    card_id: &str,
) -> Result<Value> {
    let c = config(host_manifest, pin)?;
    let n = c
        .native_inspection
        .as_ref()
        .filter(|n| n.card_id == card_id)
        .ok_or_else(|| {
            Fault::new(
                ErrorCode::WriteNotAuthorized,
                "native inspection card is not explicitly selected by local operator manifest",
            )
        })?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let models = load_models(&c, Some(card_id))?;
    let [m] = models.as_slice() else {
        return Err(bad("one selected local model required"));
    };
    let asset = m
        .asset
        .as_ref()
        .ok_or_else(|| bad("selected local model bytes absent"))?;
    let inspection = SelectedModelInspection::bind(&index, card_id, m.manifest.pin(), asset.pin())?;
    let mut result = inspection.inspect(LocalNativeHost {
        executable: &n.executable.path,
        executable_sha256: &n.executable.sha256,
        new_private_scratch: &n.new_private_scratch,
    })?;
    result["host_manifest_sha256"] = json!(pin);
    Ok(result)
}

fn local_read_scope(r: &mut Value, pin: &str) {
    r["host_manifest_sha256"] = json!(pin);
    r["rights_status"] = json!("unknown_local_review_only");
    r["public_redistribution_authorized"] = json!(false);
    r["model_egress_authorized"] = json!(false);
    r["execution_authorized"] = json!(false);
}
pub fn search_exact_tags_local(
    host_manifest: &Path,
    pin: &str,
    tags: &[String],
    limit: usize,
) -> Result<Value> {
    super::local_mcp::validate_exact_tag_query(tags, limit)?;
    let c = config(host_manifest, pin)?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let tools = LocalCatalogTools::new(&index, &c.visible_card_ids, &[], &[])?;
    let args = serde_json::to_vec(&json!({"tags":tags,"limit":limit}))
        .map_err(|_| bad("local tag input encoding"))?;
    let mut r = tools.call(super::local_mcp::SEARCH_TOOL, &args)?;
    for hit in r["matches"]
        .as_array_mut()
        .ok_or_else(|| bad("invalid local tag result"))?
    {
        let key = hit["card_id"]
            .as_str()
            .ok_or_else(|| bad("invalid local tag match"))?;
        let e = index
            .entries
            .get(key)
            .ok_or_else(|| bad("local tag match unavailable"))?;
        hit["card_title"] = json!(e.card.title);
        hit["declared_source_book_title"] = json!(e.card.source.book_title);
        hit["declared_printed_page"] = json!(e.card.source.printed_page);
        hit["raw_record_sha256"] = json!(e.row_sha256);
        hit["batch_sha256"] = json!(e.batch_sha256);
        hit["detail_selection_authorized"] = json!(false);
    }
    r["schema"] = json!("tomoai.construction-local-tag-search-summary/1");
    r["detail_selection_authorized"] = json!(false);
    local_read_scope(&mut r, pin);
    Ok(r)
}
pub fn locate_model_local(host_manifest: &Path, pin: &str, card_id: &str) -> Result<Value> {
    let c = config(host_manifest, pin)?;
    let m = c
        .model_selections
        .iter()
        .find(|m| m.card_id == card_id)
        .ok_or_else(|| {
            Fault::new(
                ErrorCode::WriteNotAuthorized,
                "local model manifest not selected for card",
            )
        })?;
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let manifest = read_local(&m.manifest.path, &m.manifest.sha256, MAX_MANIFEST)?;
    let mut r = index.locate_declared_model(card_id, manifest.pin())?;
    local_read_scope(&mut r, pin);
    Ok(r)
}
pub fn bind_model_local(host_manifest: &Path, pin: &str, card_id: &str) -> Result<Value> {
    let c = config(host_manifest, pin)?;
    if !c
        .model_selections
        .iter()
        .any(|m| m.card_id == card_id && m.selected_asset.is_some())
    {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "local model bytes not selected for card",
        ));
    }
    let files = load_batches(&c)?;
    let index = make_catalog(&files)?;
    check_visible(&c, &index)?;
    let models = load_models(&c, Some(card_id))?;
    let [m] = models.as_slice() else {
        return Err(bad("one selected local model required"));
    };
    let asset = m
        .asset
        .as_ref()
        .ok_or_else(|| bad("selected local model bytes absent"))?;
    let mut r = index.bind_model(card_id, m.manifest.pin(), asset.pin())?;
    local_read_scope(&mut r, pin);
    Ok(r)
}
