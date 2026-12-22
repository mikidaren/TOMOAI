//! Explicit local file selection only. The manifest never selects any path.
use std::{ffi::OsString, fs, io::Read, path::Path};
use tomoai_core::{
    construction_knowledge::MAX_LIBRARY_BYTES,
    construction_knowledge_import::{prepare_import, PreviousLibrary, MAX_MANIFEST_BYTES},
    types::{ErrorCode, Fault, Result},
};

fn usage() -> Fault {
    Fault::new(ErrorCode::InvalidIntent,
        "construction-knowledge-import --batch ABS --out NEW_ABS [--previous ABS --previous-sha256 SHA]; manifest via stdin")
}

fn read_selected(path: &Path) -> Result<Vec<u8>> {
    let bad = || {
        Fault::new(
            ErrorCode::InvalidIntent,
            "selected knowledge file must be a bounded absolute regular local file",
        )
    };
    if !path.is_absolute()
        || !fs::symlink_metadata(path)
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_LIBRARY_BYTES as u64)
    {
        return Err(bad());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| {
            f.take((MAX_LIBRARY_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(|_| bad())?;
    if bytes.len() > MAX_LIBRARY_BYTES {
        return Err(bad());
    }
    Ok(bytes)
}

pub(super) fn run(args: &[OsString]) -> Result<serde_json::Value> {
    if !matches!(args.len(), 5 | 9)
        || args[1] != "--batch"
        || args[3] != "--out"
        || args.len() == 9 && (args[5] != "--previous" || args[7] != "--previous-sha256")
    {
        return Err(usage());
    }
    let selected = Path::new(&args[2]);
    let basename = selected
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(usage)?;
    let out = Path::new(&args[4]);
    let manifest = super::read_input(MAX_MANIFEST_BYTES)?;
    let batch = read_selected(selected)?;
    let previous = if args.len() == 9 {
        let pin = args[8].to_str().ok_or_else(usage)?;
        Some((read_selected(Path::new(&args[6]))?, pin))
    } else {
        None
    };
    let previous = previous.as_ref().map(|(bytes, pin)| PreviousLibrary {
        bytes,
        pinned_sha256: pin,
    });
    prepare_import(&manifest, basename, &batch, previous)?.publish(out)
}
