//! Trusted local continuation from a completed private seed set. No seed
//! commands are replayed, no provider is called, no source document modified.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedManifest {
    schema: String,
    request_sha256: String,
    seed_files: Vec<SeedFile>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedFile {
    path: String,
    sha256: String,
}
pub(super) struct SeedPin {
    path: PathBuf,
    sha: String,
    cap: usize,
    len: usize,
}
const MAX_SEED_TOTAL: usize = 768 * 1024 * 1024;
fn sha_valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
}
pub(super) fn pin_seed(
    pins: &mut Vec<SeedPin>,
    path: PathBuf,
    cap: usize,
    sha: &str,
) -> Result<Vec<u8>> {
    regular_canonical_artifact(&path)?;
    let raw = read_bounded(&path, cap)?;
    if digest(&raw) != sha {
        return Err(bad("recovery seed SHA mismatch"));
    }
    let len = raw.len();
    let total = pins
        .iter()
        .try_fold(len, |n, p| n.checked_add(p.len))
        .ok_or_else(|| bad("recovery seed byte count"))?;
    if total > MAX_SEED_TOTAL {
        return Err(bad("recovery seed aggregate byte budget"));
    }
    pins.push(SeedPin {
        path,
        sha: sha.to_owned(),
        cap,
        len,
    });
    Ok(raw)
}
pub(super) fn verify_seed_pins(pins: &[SeedPin]) -> Result<()> {
    for p in pins {
        regular_canonical_artifact(&p.path)?;
        if digest_file(&p.path, p.cap as u64)? != p.sha {
            return Err(bad("retained seed changed during recovery"));
        }
    }
    Ok(())
}
fn read_seed(
    attempt: &Path,
    expected: &mut BTreeMap<String, String>,
    pins: &mut Vec<SeedPin>,
    rel: String,
    cap: usize,
) -> Result<Vec<u8>> {
    let sha = expected
        .remove(&rel)
        .ok_or_else(|| bad("recovery seed manifest misses expected file"))?;
    let path = rel
        .split('/')
        .fold(attempt.to_path_buf(), |p, part| p.join(part));
    pin_seed(pins, path, cap, &sha)
}
fn recover_seeds(
    p: &Prepared,
    i: usize,
    attempt: &Path,
    expected: &mut BTreeMap<String, String>,
    pins: &mut Vec<SeedPin>,
) -> Result<(BTreeMap<String, String>, Value)> {
    let prefix = format!("seed-{i:02}");
    let (archives, mut receipt) = replay_seed_set(p, |file, cap| {
        read_seed(attempt, expected, pins, format!("{prefix}/{file}"), cap)
    })?;
    receipt["retained_native_invocations"] = receipt["native_invocations"].clone();
    receipt["native_invocations"] = json!(0);
    Ok((archives, receipt))
}
pub(super) fn replay_seed_set(
    p: &Prepared,
    mut read: impl FnMut(String, usize) -> Result<Vec<u8>>,
) -> Result<(BTreeMap<String, String>, Value)> {
    let batches = planned_seed_batches(p)?;
    let mut rev = 0usize;
    let mut archives = BTreeMap::<String, String>::new();
    let mut prior: Option<Value> = None;
    let mut last_sha = String::new();
    for (j, (commands, count)) in batches.iter().enumerate() {
        let batch = read(format!("nominal-{j:03}.batch.json"), 16 * 1024 * 1024)?;
        let batch: Value = crate::request::strict_json_bounded(&batch, 16 * 1024 * 1024)
            .map_err(|_| bad("retained seed batch JSON"))?;
        if batch
            != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":commands})
        {
            return Err(bad(
                "retained seed commands differ from current typed profile",
            ));
        }
        let report = read(format!("stage-{j:03}.stdout.json"), 65536)?;
        let report: Value = crate::request::strict_json_bounded(&report, 65536)
            .map_err(|_| bad("retained seed carrier receipt JSON"))?;
        if report["ok"] != true
            || report["command"] != "kernel apply"
            || report["base_revision"] != rev
            || report["revision"] != rev + commands.len()
            || report["command_count"] != commands.len()
            || report["changed_count"] != commands.len()
            || report["body_count"] != *count
            || report["curve_count"] != 0
            || report["point_count"] != 0
        {
            return Err(bad("retained seed native receipt differs"));
        }
        let cp = read(format!("nominal-{j:03}.checkpoint.json"), MAX_CP)?;
        last_sha = digest(&cp);
        let v: Value =
            serde_json::from_slice(&cp).map_err(|_| bad("retained seed checkpoint JSON"))?;
        rev += commands.len();
        if v["schema"] != "tomo.session-history/1"
            || v["revision"] != rev
            || v["cursor"] != rev
            || rows(&v["edits"])?.len() != rev
        {
            return Err(bad("retained seed checkpoint revision/format differs"));
        }
        if let Some(old) = prior.as_ref() {
            let edits = rows(&old["edits"])?;
            let snaps = rows(&old["snapshots"])?;
            if rows(&v["edits"])?.get(..edits.len()) != Some(edits.as_slice())
                || rows(&v["snapshots"])?.get(..snaps.len()) != Some(snaps.as_slice())
            {
                return Err(bad("retained seed checkpoint prefix differs"));
            }
        }
        let now = raw_archives(&v)?;
        if now.len() != *count
            || archives.iter().any(|(id, a)| now.get(id) != Some(a))
            || p.seeds[..*count].iter().any(|s| !now.contains_key(&s.id))
        {
            return Err(bad("retained seed archive inventory changed"));
        }
        archives = now;
        prior = Some(v);
    }
    let master = read("master.checkpoint.json".into(), MAX_CP)?;
    if digest(&master) != last_sha {
        return Err(bad("retained seed master differs from last checkpoint"));
    }
    Ok((
        archives,
        json!({"checkpoint_sha256":last_sha,"native_revision":rev,"native_invocations":batches.len(),"actual_body_count":p.seeds.len(),"material_bodies":p.seeds.iter().filter(|s|s.object.is_some()).count(),"private_void_witnesses":p.seeds.iter().filter(|s|s.object.is_none()).count()}),
    ))
}
pub(crate) fn recover_world_profile(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    if !allowed
        || !attempt.is_absolute()
        || !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || digest_file(native, 256 * 1024 * 1024)? != pin
        || digest(manifest_raw) != manifest_sha
    {
        return Err(bad(
            "explicit isolated pinned world profile recovery required",
        ));
    }
    let attempt = fs::canonicalize(attempt).map_err(|_| bad("retained seed directory"))?;
    // A failed prewrite attempt only. Do not repeat a possibly started native
    // graph mutation even if its final result is missing.
    for file in [
        "result.json",
        "successor.checkpoint.json",
        "world-profile.batch.json",
        "stage-001.stdout.json",
        "stage-001.stderr.txt",
    ] {
        if attempt.join(file).exists() {
            return Err(bad(
                "recovery refuses prior started or completed graph edit",
            ));
        }
    }
    let parent = fs::canonicalize(out.parent().ok_or_else(|| bad("recovery output parent"))?)
        .map_err(|_| bad("recovery output parent"))?;
    if parent.starts_with(&attempt)
        || parent.starts_with(fs::canonicalize(draft).map_err(|_| bad("source draft"))?)
        || previous.iter().any(|p| {
            fs::canonicalize(p)
                .ok()
                .is_some_and(|x| parent.starts_with(x))
        })
    {
        return Err(bad("recovery output must not be inside source or attempt"));
    }
    let recovered = load_retained_profile(draft, previous, &attempt, manifest_raw, manifest_sha)?;
    let RetainedProfile {
        h,
        r,
        prepared,
        archives,
        receipts,
        pins,
        raw,
        recovery,
    } = recovered;
    fs::create_dir(out).map_err(|_| bad("fresh world profile recovery output required"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("recovery output path"))?;
    write_new(&dir.join("request.json"), &raw)?;
    write_new(&dir.join("seed-manifest.json"), manifest_raw)?;
    finish_profile(
        &h, &r, &prepared, &archives, &receipts, native, pin, &dir, &pins, recovery,
    )
}
pub(super) struct RetainedProfile {
    pub(super) h: Head,
    pub(super) r: Profile,
    pub(super) prepared: PreparedProfile,
    pub(super) archives: Vec<BTreeMap<String, String>>,
    pub(super) receipts: Vec<Value>,
    pub(super) pins: Vec<SeedPin>,
    pub(super) raw: Vec<u8>,
    pub(super) recovery: Value,
}
pub(super) fn load_retained_profile(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
) -> Result<RetainedProfile> {
    if !attempt.is_absolute() || digest(manifest_raw) != manifest_sha {
        return Err(bad("explicit pinned retained profile required"));
    }
    let attempt = fs::canonicalize(attempt).map_err(|_| bad("retained seed directory"))?;
    let m: SeedManifest = serde_json::from_value(
        crate::request::strict_json_bounded(manifest_raw, 128 * 1024)
            .map_err(|_| bad("typed seed manifest JSON"))?,
    )
    .map_err(|_| bad("typed seed manifest"))?;
    if m.schema != "tomoai.world-profile-seed-recovery/1"
        || m.seed_files.is_empty()
        || m.seed_files.len() > 512
        || !sha_valid(&m.request_sha256)
    {
        return Err(bad("bounded recovery manifest required"));
    }
    let mut expected = BTreeMap::new();
    for f in m.seed_files {
        if !sha_valid(&f.sha256) || expected.insert(f.path, f.sha256).is_some() {
            return Err(bad("duplicate or invalid recovery seed pin"));
        }
    }
    let h = load_chain(draft, previous)?;
    let mut pins = Vec::new();
    let raw = pin_seed(
        &mut pins,
        attempt.join("request.json"),
        32768,
        &m.request_sha256,
    )?;
    let r: Profile = serde_json::from_value(
        crate::request::strict_json_bounded(&raw, 32768)
            .map_err(|_| bad("retained profile request JSON"))?,
    )
    .map_err(|_| bad("retained typed profile request"))?;
    let prepared = prepare_profile(&h, &r)?;
    let mut archives = Vec::new();
    let mut receipts = Vec::new();
    for (i, (_, p)) in prepared.changed.iter().enumerate() {
        let (a, receipt) = recover_seeds(p, i, &attempt, &mut expected, &mut pins)?;
        archives.push(a);
        receipts.push(receipt);
    }
    if !expected.is_empty() {
        return Err(bad("unexpected recovery seed manifest entry"));
    }
    verify_all_pins(&h.pins)?;
    verify_seed_pins(&pins)?;
    let recovery = json!({"schema":"tomoai.world-profile-seed-recovery-result/1","retained_request_sha256":m.request_sha256,"manifest_sha256":manifest_sha,"retained_seed_file_count":pins.len().saturating_sub(1),"retained_bytes_checked":pins.iter().map(|p|p.len).sum::<usize>(),"native_seed_commands_replayed":false,"provider_called":false,"retained_source_geometry_rechecked":true});
    Ok(RetainedProfile {
        h,
        r,
        prepared,
        archives,
        receipts,
        pins,
        raw,
        recovery,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual retained native profile seeds, no seed replay"]
    fn actual_recover_retained_native_profile() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let prior = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_ANCHOR_PROOF").unwrap());
        let root = PathBuf::from(std::env::var_os("TOMOAI_NOMINAL_RECOVERY_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let attempt = root.join("retained");
        fs::create_dir(&attempt).unwrap();
        fs::create_dir(attempt.join("seed-00")).unwrap();
        let source = prior.join("edit");
        let request = read_bounded(&source.join("request.json"), 32768).unwrap();
        write_new(&attempt.join("request.json"), &request).unwrap();
        let mut rows = Vec::new();
        for file in [
            "nominal-000.batch.json",
            "nominal-000.checkpoint.json",
            "stage-000.stdout.json",
            "master.checkpoint.json",
        ] {
            let bytes = read_bounded(&source.join("seed-00").join(file), MAX_CP).unwrap();
            write_new(&attempt.join("seed-00").join(file), &bytes).unwrap();
            rows.push(json!({"path":format!("seed-00/{file}"),"sha256":digest(&bytes)}));
        }
        let manifest=encode(&json!({"schema":"tomoai.world-profile-seed-recovery/1","request_sha256":digest(&request),"seed_files":rows})).unwrap();
        let out = root.join("recovery");
        let mut invalid: Value = serde_json::from_slice(&manifest).unwrap();
        invalid["seed_files"][0]["sha256"] = json!("0".repeat(64));
        let bad_bytes = encode(&invalid).unwrap();
        assert!(recover_world_profile(
            &prior.join("original"),
            &[],
            &attempt,
            &bad_bytes,
            &digest(&bad_bytes),
            &native,
            &pin,
            &out,
            true
        )
        .is_err());
        assert!(!out.exists());
        let receipt = recover_world_profile(
            &prior.join("original"),
            &[],
            &attempt,
            &manifest,
            &digest(&manifest),
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(receipt["recovery"]["native_seed_commands_replayed"], false);
        assert_eq!(receipt["seed_receipts"][0]["native_invocations"], 0);
        assert_eq!(receipt["world_occurrences_checked"], 7);
        assert_eq!(
            receipt["raw_material_proof"]["raw_positive_overlap_pair_count"],
            0
        );
        assert_eq!(receipt["native_undo_steps"], 1);
        assert_eq!(
            read_bounded(&out.join("successor.checkpoint.json"), MAX_CP).unwrap(),
            read_bounded(&source.join("successor.checkpoint.json"), MAX_CP).unwrap()
        );
        assert!(!attempt.join("result.json").exists());
    }
}
