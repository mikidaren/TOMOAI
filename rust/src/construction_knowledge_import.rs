//! Trusted local append-only construction-card import. Manifest names are
//! identifiers, never opened as paths; no source or rights authentication.
use crate::{
    agent_loop::hash,
    construction_knowledge::{KnowledgeIndex, MAX_LIBRARY_BYTES},
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};

pub const IMPORT_SCHEMA: &str = "tomoai.construction-knowledge-import/1";
pub const MAX_MANIFEST_BYTES: usize = 4096;
pub const IMPORTED_LIBRARY: &str = "library.jsonl";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    previous_library_sha256: Option<String>,
    file: ManifestFile,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    name: String,
    bytes: usize,
    sha256: String,
}

/// Independent host pin, not derived from mutable manifest claims.
pub struct PreviousLibrary<'a> {
    pub bytes: &'a [u8],
    pub pinned_sha256: &'a str,
}

pub struct PreparedKnowledgeImport {
    library: Vec<u8>,
    receipt: Value,
}

fn bad(message: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn stale(message: &'static str) -> Fault {
    Fault::new(ErrorCode::Stale, message)
}
fn cap() -> Fault {
    Fault::new(
        ErrorCode::LimitExceeded,
        "construction knowledge import byte budget",
    )
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn batch_name(s: &str) -> bool {
    s.strip_suffix(".jsonl").is_some_and(|stem| {
        (1..=80).contains(&stem.len())
            && stem.as_bytes()[0].is_ascii_alphanumeric()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
    })
}

/// Admit the selected batch by its actual filename and bytes. No files are
/// accessed. No result exists unless the batch, prior library, and merged
/// library separately pass the ordinary knowledge-card parser.
pub fn prepare_import(
    manifest_bytes: &[u8],
    selected_file_name: &str,
    batch_bytes: &[u8],
    previous: Option<PreviousLibrary<'_>>,
) -> Result<PreparedKnowledgeImport> {
    if manifest_bytes.len() > MAX_MANIFEST_BYTES || batch_bytes.len() > MAX_LIBRARY_BYTES {
        return Err(cap());
    }
    let raw = strict_json_bounded_depth(manifest_bytes, MAX_MANIFEST_BYTES, 8)
        .map_err(|_| bad("strict bounded construction knowledge import manifest required"))?;
    // A missing predecessor is not the same request as an explicit initial import.
    if raw.get("previous_library_sha256").is_none() {
        return Err(bad(
            "manifest requires previous_library_sha256, including explicit null",
        ));
    }
    let manifest: Manifest = serde_json::from_value(raw)
        .map_err(|_| bad("unknown or invalid construction knowledge import manifest field"))?;
    if manifest.schema != IMPORT_SCHEMA {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "unsupported knowledge import manifest schema",
        ));
    }
    if !batch_name(selected_file_name)
        || !batch_name(&manifest.file.name)
        || !sha(&manifest.file.sha256)
        || manifest
            .previous_library_sha256
            .as_deref()
            .is_some_and(|s| !sha(s))
    {
        return Err(bad(
            "manifest requires a JSONL basename and canonical byte pins",
        ));
    }
    if selected_file_name != manifest.file.name
        || batch_bytes.len() != manifest.file.bytes
        || hash(batch_bytes) != manifest.file.sha256
    {
        return Err(stale(
            "selected knowledge batch filename, length, or byte pin mismatch",
        ));
    }

    let prior_raw = match (&previous, manifest.previous_library_sha256.as_deref()) {
        (None, None) => &[][..],
        (Some(p), Some(expected)) => {
            if p.bytes.len() > MAX_LIBRARY_BYTES {
                return Err(cap());
            }
            if p.pinned_sha256 != expected || hash(p.bytes) != expected {
                return Err(stale("previous knowledge library byte pin mismatch"));
            }
            p.bytes
        }
        _ => {
            return Err(stale(
                "previous knowledge library admission does not match manifest",
            ))
        }
    };
    let separator = !prior_raw.is_empty() && !prior_raw.ends_with(b"\n");
    let n = prior_raw.len() + usize::from(separator) + batch_bytes.len();
    if n > MAX_LIBRARY_BYTES {
        return Err(cap());
    }
    let batch = KnowledgeIndex::ingest_jsonl(batch_bytes)
        .map_err(|e| Fault::new(e.code, format!("selected batch: {}", e.message)))?;
    // Even an explicitly pinned empty predecessor is invalid; only null starts a library.
    let prior_count = if previous.is_some() {
        KnowledgeIndex::ingest_jsonl(prior_raw)
            .map_err(|e| Fault::new(e.code, format!("previous library: {}", e.message)))?
            .card_count()
    } else {
        0
    };
    let mut library = Vec::with_capacity(n);
    library.extend_from_slice(prior_raw);
    if separator {
        library.push(b'\n');
    }
    library.extend_from_slice(batch_bytes);
    let merged = KnowledgeIndex::ingest_jsonl(&library)
        .map_err(|e| Fault::new(e.code, format!("merged library: {}", e.message)))?;
    let receipt = json!({
        "schema":"tomoai.construction-knowledge-import-receipt/1",
        "manifest_sha256":hash(manifest_bytes),
        "selected_file":{"name":selected_file_name,"bytes":batch_bytes.len(),"sha256":manifest.file.sha256},
        "previous_library_sha256":manifest.previous_library_sha256,
        "new_library_sha256":hash(&library),"new_library_bytes":library.len(),
        "previous_card_count":prior_count,"batch_card_count":batch.card_count(),
        "card_count":merged.card_count(),"source_count":merged.source_count(),
        "local_only":true,"provider_calls":0,"network_calls":0,
        "source_content_verified":false,"rights_verified":false,"execution_authorized":false,
        "transmission_authorized":false,"artifact_published":false
    });
    Ok(PreparedKnowledgeImport { library, receipt })
}

impl PreparedKnowledgeImport {
    pub fn library_bytes(&self) -> &[u8] {
        &self.library
    }
    pub fn receipt(&self) -> &Value {
        &self.receipt
    }

    /// Write only under an explicitly selected new directory in a trusted local
    /// parent. Publication uses a same-directory hard link: existing entries
    /// are never replaced and partial bytes never appear under the final name.
    /// Hosts on filesystems without hard links receive a refusal, not a fallback.
    pub fn publish(mut self, output_dir: &Path) -> Result<Value> {
        let parent = output_dir
            .parent()
            .filter(|p| p.is_absolute())
            .ok_or_else(|| bad("fresh absolute output directory required"))?;
        if output_dir.file_name().is_none()
            || !fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir())
        {
            return Err(bad(
                "fresh output directory in a trusted existing local parent required",
            ));
        }
        fs::create_dir(output_dir).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                stale("knowledge import output directory already exists")
            } else {
                bad("cannot reserve fresh knowledge import directory")
            }
        })?;
        let stage = output_dir.join(".knowledge-import-stage");
        let final_path = output_dir.join(IMPORTED_LIBRARY);
        let mut staged = false;
        let result = (|| -> std::io::Result<()> {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&stage)?;
            staged = true;
            f.write_all(&self.library)?;
            f.sync_all()?;
            drop(f);
            fs::hard_link(&stage, &final_path)
        })();
        if result.is_err() {
            if staged {
                let _ = fs::remove_file(&stage);
            }
            let _ = fs::remove_dir(output_dir);
            return Err(Fault::new(
                ErrorCode::Unknown,
                "knowledge import publication failed; final artifact not created",
            ));
        }
        self.receipt["artifact_published"] = json!(true);
        self.receipt["artifact_name"] = json!(IMPORTED_LIBRARY);
        self.receipt["staging_name_removed"] = json!(fs::remove_file(&stage).is_ok());
        Ok(self.receipt)
    }
}
