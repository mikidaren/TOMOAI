//! Explicit local operator inspection of one selected, pinned 3DM asset.
//! Only existing read-only native commands are allowed. No import or write
//! authority; neither source path nor executable comes from a model.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MAX_NATIVE: usize = 256 * 1024 * 1024;
const MAX_OUT: usize = 4 * 1024 * 1024;
const MAX_ERR: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);
const COMMANDS: [&str; 3] = [
    "3dm-metadata",
    "3dm-table-coverage",
    "3dm-reference-view-summary",
];

pub struct LocalNativeHost<'a> {
    pub executable: &'a Path,
    pub executable_sha256: &'a str,
    pub new_private_scratch: &'a Path,
}
/// Nonserializable selection from exact catalog+manifest+actual asset bytes.
pub struct SelectedModelInspection<'a> {
    binding: Value,
    asset: PinnedBatch<'a>,
}

impl<'a> SelectedModelInspection<'a> {
    pub fn bind(
        catalog: &LocalCatalog,
        card_id: &str,
        manifest: PinnedBatch<'_>,
        selected_asset: PinnedBatch<'a>,
    ) -> Result<Self> {
        let binding = catalog.bind_model(card_id, manifest, selected_asset)?;
        Ok(Self {
            binding,
            asset: selected_asset,
        })
    }
    pub fn inspect(self, host: LocalNativeHost<'_>) -> Result<Value> {
        if !cfg!(target_os = "linux") {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "local native catalog inspection platform not verified",
            ));
        }
        check_pin(self.asset.bytes, self.asset.sha256, MAX_MODEL)?;
        let (exe, source) = stage(&host, self.asset)?;
        let mut rows = Vec::new();
        let mut unknown = false;
        for command in COMMANDS {
            if unknown {
                rows.push(json!({"command":command,"state":"not_attempted_after_unknown"}));
                continue;
            }
            if pin_file(&exe, MAX_NATIVE)? != host.executable_sha256
                || pin_file(&source, MAX_MODEL)? != self.asset.sha256
            {
                return Err(Fault::new(
                    ErrorCode::Stale,
                    "local staged native or source changed",
                ));
            }
            let result = run(&exe, &source, host.new_private_scratch, command);
            let row = match result {
                Capture::Exit {
                    success: true,
                    code,
                    stdout,
                    ..
                } => match project_success(command, &stdout) {
                    Ok(observed) => {
                        json!({"command":command,"state":"read_only_inspection_observed","exit_code":code,"stdout_sha256":hash(&stdout),"observations":observed})
                    }
                    Err(_) => {
                        unknown = true;
                        json!({"command":command,"state":"unadmitted_native_reply_no_replay","exit_code":code})
                    }
                },
                Capture::Exit {
                    success: false,
                    code,
                    stderr,
                    ..
                } => {
                    let class = classify_refusal(&stderr);
                    if code == Some(1) && class != "native_refusal_unclassified" {
                        json!({"command":command,"state":"native_refused","exit_code":code,"diagnostic_class":class})
                    } else {
                        unknown = true;
                        json!({"command":command,"state":"unadmitted_native_failure_no_replay","exit_code":code,"diagnostic_class":"native_refusal_unclassified"})
                    }
                }
                Capture::NotStarted => {
                    unknown = true;
                    json!({"command":command,"state":"not_started"})
                }
                Capture::Unknown => {
                    unknown = true;
                    json!({"command":command,"state":"unknown_no_replay"})
                }
            };
            rows.push(row);
        }
        if pin_file(&exe, MAX_NATIVE)? != host.executable_sha256
            || pin_file(&source, MAX_MODEL)? != self.asset.sha256
            || pin_file(host.executable, MAX_NATIVE)? != host.executable_sha256
        {
            return Err(Fault::new(
                ErrorCode::Stale,
                "local inspection staged or original executable changed",
            ));
        }
        // Legacy model declarations admit mm only. Keep native unit evidence
        // separate from the producer declaration, including disagreement.
        let native_units = rows
            .iter()
            .filter_map(|r| r["observations"].get("units"))
            .collect::<Vec<_>>();
        let unit_state = if native_units.is_empty() {
            "native_units_unknown"
        } else if native_units
            .iter()
            .any(|u| u["unit_system"] != 2 || u["metres_per_unit"] != 0.001)
        {
            "native_units_conflict_with_declared_mm"
        } else if native_units.len() == 1 {
            "single_native_unit_observation_matches_declared_mm"
        } else {
            "both_native_unit_observations_match_declared_mm"
        };
        Ok(
            json!({"schema":"tomoai.construction-local-native-inspection/2","state":if unknown{"partial_observation_unknown_no_replay"}else{"local_read_only_diagnostics_completed"},"selected_model_binding":self.binding,"selected_model_sha256":self.asset.sha256,"native_cli_sha256":host.executable_sha256,"inspections":rows,"declared_mm_observation_state":unit_state,"source_snapshot_unchanged":true,"source_coordinates_only":true,"native_import_attempted":false,"native_import_verified":false,"native_editable_model_verified":false,"geometry_verified":false,"project_coordinates_verified":false,"whole_archive_verified":false,"actual_checkpoint_generated":false,"rights_status":"unknown_local_review_only","model_egress_authorized":false,"execution_authorized":false,"project_write_authorized":false,"automatic_replay_authorized":false}),
        )
    }
}

fn regular(path: &Path, max: usize) -> Result<File> {
    if !path.is_absolute()
        || fs::canonicalize(path).map_err(|_| bad("local native input unavailable"))? != path
    {
        return Err(bad("canonical absolute local native file required"));
    }
    let m = fs::symlink_metadata(path).map_err(|_| bad("local native input unavailable"))?;
    if !m.is_file() || m.file_type().is_symlink() || m.len() == 0 || m.len() > max as u64 {
        return Err(bad("local native file type or budget"));
    }
    let f = File::open(path).map_err(|_| bad("local native input unavailable"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let actual = f
            .metadata()
            .map_err(|_| bad("local native metadata unavailable"))?;
        if actual.ino() != m.ino() || actual.dev() != m.dev() || actual.len() != m.len() {
            return Err(bad("local native file identity changed"));
        }
    }
    Ok(f)
}
fn pin_file(path: &Path, max: usize) -> Result<String> {
    use sha2::{Digest, Sha256};
    let f = regular(path, max)?;
    let size = f
        .metadata()
        .map_err(|_| bad("local native metadata unavailable"))?
        .len();
    let mut f = f.take(max as u64 + 1);
    let mut sha = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|_| bad("local native file read failed"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        sha.update(&buf[..n]);
    }
    if total != size || total > max as u64 {
        return Err(bad("local native file size changed"));
    }
    Ok(sha.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
fn stage(host: &LocalNativeHost<'_>, asset: PinnedBatch<'_>) -> Result<(PathBuf, PathBuf)> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (host, asset);
        Err(Fault::new(
            ErrorCode::Unsupported,
            "local native inspection platform not verified",
        ))
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
        let dir = host.new_private_scratch;
        if !dir.is_absolute()
            || dir.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::CurDir
                )
            })
            || !matches!(fs::symlink_metadata(dir),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
            || !sha(host.executable_sha256)
            || pin_file(host.executable, MAX_NATIVE)? != host.executable_sha256
        {
            return Err(bad(
                "fresh local inspection scratch and executable pin required",
            ));
        }
        let parent = dir
            .parent()
            .ok_or_else(|| bad("local inspection scratch parent required"))?;
        if fs::canonicalize(parent).map_err(|_| bad("local inspection parent unavailable"))?
            != parent
        {
            return Err(bad("canonical local inspection parent required"));
        }
        let uid = fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.strip_prefix("Uid:")
                        .and_then(|v| v.split_whitespace().nth(1))
                        .and_then(|v| v.parse::<u32>().ok())
                })
            })
            .ok_or_else(|| bad("local inspection process owner unavailable"))?;
        for p in parent.ancestors() {
            let m = fs::symlink_metadata(p)
                .map_err(|_| bad("local inspection scratch ancestor unavailable"))?;
            if !m.is_dir()
                || m.file_type().is_symlink()
                || (m.uid() != uid && m.uid() != 0)
                || (m.mode() & 0o022 != 0 && m.mode() & 0o1000 == 0)
            {
                return Err(bad("untrusted local inspection scratch ancestry"));
            }
        }
        fs::DirBuilder::new()
            .mode(0o700)
            .create(dir)
            .map_err(|_| bad("cannot create private local inspection scratch"))?;
        let dm =
            fs::symlink_metadata(dir).map_err(|_| bad("private inspection scratch unavailable"))?;
        if !dm.is_dir()
            || dm.file_type().is_symlink()
            || dm.uid() != uid
            || dm.mode() & 0o077 != 0
            || fs::canonicalize(dir).map_err(|_| bad("private inspection scratch unavailable"))?
                != dir
        {
            return Err(bad("private inspection scratch identity differs"));
        }
        let exe = dir.join("pinned-native");
        let source = dir.join("source.3dm");
        let mut dest = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&exe)
            .map_err(|_| bad("cannot stage local native file"))?;
        let mut src = regular(host.executable, MAX_NATIVE)?.take(MAX_NATIVE as u64 + 1);
        std::io::copy(&mut src, &mut dest).map_err(|_| bad("cannot stage local native file"))?;
        dest.sync_all()
            .map_err(|_| bad("cannot sync staged native file"))?;
        drop(dest);
        if pin_file(&exe, MAX_NATIVE)? != host.executable_sha256 {
            return Err(Fault::new(ErrorCode::Stale, "staged native CLI differs"));
        }
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o500))
            .map_err(|_| bad("cannot restrict staged native file"))?;
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&source)
            .map_err(|_| bad("cannot stage local source bytes"))?;
        f.write_all(asset.bytes)
            .and_then(|_| f.sync_all())
            .map_err(|_| bad("cannot stage local source bytes"))?;
        drop(f);
        fs::set_permissions(&source, fs::Permissions::from_mode(0o400))
            .map_err(|_| bad("cannot restrict staged source"))?;
        if pin_file(&source, MAX_MODEL)? != asset.sha256 {
            return Err(Fault::new(ErrorCode::Stale, "staged local source differs"));
        }
        Ok((exe, source))
    }
}

enum Capture {
    NotStarted,
    Unknown,
    Exit {
        success: bool,
        code: Option<i32>,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
}
fn pipe_reader<R: Read + Send + 'static>(
    reader: R,
    limit: usize,
) -> mpsc::Receiver<Option<Vec<u8>>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut b = Vec::new();
        let ok = reader.take(limit as u64 + 1).read_to_end(&mut b).is_ok() && b.len() <= limit;
        let _ = tx.send(ok.then_some(b));
    });
    rx
}
fn run(exe: &Path, source: &Path, cwd: &Path, command: &str) -> Capture {
    if !COMMANDS.contains(&command) {
        return Capture::NotStarted;
    }
    let Ok(mut child) = Command::new(exe)
        .args(["kernel", command])
        .arg(source)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return Capture::NotStarted;
    };
    let stdout = pipe_reader(child.stdout.take().expect("piped stdout"), MAX_OUT);
    let stderr = pipe_reader(child.stderr.take().expect("piped stderr"), MAX_ERR);
    let deadline = Instant::now() + TIMEOUT;
    let mut out = None;
    let mut err = None;
    let mut status = None;
    loop {
        let take = |r: &mpsc::Receiver<Option<Vec<u8>>>, v: &mut Option<Vec<u8>>| match r.try_recv()
        {
            Ok(Some(b)) => {
                *v = Some(b);
                true
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => v.is_some(),
            Err(mpsc::TryRecvError::Empty) => true,
        };
        if !take(&stdout, &mut out) || !take(&stderr, &mut err) || Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Capture::Unknown;
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(s) => status = s,
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Capture::Unknown;
                }
            }
        }
        if status.is_some() && out.is_some() && err.is_some() {
            let s = status.unwrap();
            return Capture::Exit {
                success: s.success(),
                code: s.code(),
                stdout: out.unwrap(),
                stderr: err.unwrap(),
            };
        }
        thread::sleep(Duration::from_millis(10));
    }
}
fn classify_refusal(raw: &[u8]) -> &'static str {
    let Ok(v) = strict_json_bounded_depth(raw, MAX_ERR, 16) else {
        return "native_refusal_unclassified";
    };
    if v["ok"] != false {
        return "native_refusal_unclassified";
    }
    match v["error"].as_str(){
        Some("unsupported interchange data: native 3DM: unverified standard user string geometry owner class")=>"unsupported_standard_user_string_geometry_owner_class",
        Some("unsupported interchange data: native 3DM: unverified Extrusion profile class")=>"unsupported_extrusion_profile_class",
        Some("unsupported interchange data: native 3DM: class user data (layer record)")=>"unsupported_layer_record_user_data",
        Some("unsupported interchange data: native 3DM: unverified standard user string object attributes")=>"unsupported_standard_user_string_object_attributes",
        _=>"native_refusal_unclassified",
    }
}
fn count(v: &Value) -> Result<u64> {
    v.as_u64()
        .filter(|n| *n <= 1_000_000)
        .ok_or_else(|| bad("invalid native diagnostic count"))
}
fn array_count(v: &Value) -> Result<usize> {
    v.as_array()
        .filter(|a| a.len() <= 1_000_000)
        .map(Vec::len)
        .ok_or_else(|| bad("invalid native diagnostic array"))
}
fn unit(v: &Value) -> Result<Value> {
    let system = count(&v["unit_system"])?;
    let scale = v["metres_per_unit"]
        .as_f64()
        .filter(|x| x.is_finite() && *x > 0.)
        .ok_or_else(|| bad("invalid native unit evidence"))?;
    Ok(json!({"unit_system":system,"metres_per_unit":scale}))
}
fn project_success(command: &str, raw: &[u8]) -> Result<Value> {
    let v = strict_json_bounded_depth(raw, MAX_OUT, 32)
        .map_err(|_| bad("invalid native diagnostic reply"))?;
    if v["inspection_only"] != true
        || v.get("write_authorized").is_some_and(|x| x != false)
        || v.get("native_import_verified").is_some_and(|x| x != false)
    {
        return Err(bad("native read-only scope differs"));
    }
    match command {
        "3dm-metadata" => {
            if v["metadata_profile"] != "standard_units_text_dot" {
                return Err(bad("wrong native metadata profile"));
            }
            let r = &v["report"];
            Ok(
                json!({"archive_version":count(&r["archive_version"])?,"units":unit(&r["units"])?,"layer_count":array_count(&r["layers"])?,"object_records":count(&r["object_records"])?,"omitted_record_count":array_count(&r["omitted_records"])?,"text_dot_count":array_count(&r["text_dots"])?}),
            )
        }
        "3dm-table-coverage" => {
            let r = &v["report"];
            if v["metadata_profile"] != "table_record_coverage"
                || v["native_import_verified"] != false
                || v["write_authorized"] != false
                || r["inspection_only"] != true
            {
                return Err(bad("wrong native table inspection scope"));
            }
            let tables = r["focus_tables"]
                .as_array()
                .filter(|a| a.len() <= 256)
                .ok_or_else(|| bad("invalid native focus tables"))?;
            let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
            for t in tables {
                for record in t["records"]
                    .as_array()
                    .filter(|a| a.len() <= 10000)
                    .ok_or_else(|| bad("invalid native focus records"))?
                {
                    let key = match record["coverage"].as_str() {
                        Some(
                            s @ ("producer_version_framing"
                            | "unrepresented"
                            | "units_decoded_document_uses_unit_system_only"
                            | "opaque_user_table_identity_wrapper"
                            | "opaque_user_table_payload"),
                        ) => s,
                        Some(_) => "other_uninterpreted_coverage",
                        None => return Err(bad("invalid native coverage category")),
                    };
                    *counts.entry(key).or_default() += 1;
                }
            }
            Ok(
                json!({"archive_version":count(&r["archive_version"])?,"units":unit(&r["unit_details"])?,"focus_table_count":tables.len(),"coverage_record_counts":counts,"unexamined_table_type_count":array_count(&r["unexamined_table_types"])?}),
            )
        }
        "3dm-reference-view-summary" => {
            if v["native_import_verified"] != false
                || v["write_authorized"] != false
                || v["project_coordinates_verified"] != false
                || v["source_coordinates_only"] != true
                || v["coverage"] != "standard_object_attribute_owners_only"
            {
                return Err(bad("wrong native reference view scope"));
            }
            let keys = [
                "line",
                "closed_polyline",
                "open_polyline",
                "polynomial_nurbs_surface",
            ];
            let map = |v: &Value, keys: &[&str]| -> Result<BTreeMap<String, u64>> {
                let mut m = BTreeMap::new();
                for (k, n) in v
                    .as_object()
                    .ok_or_else(|| bad("native count map required"))?
                {
                    if !keys.contains(&k.as_str()) {
                        return Err(bad("unknown native view category"));
                    }
                    m.insert(k.clone(), count(n)?);
                }
                Ok(m)
            };
            let views = map(&v["view_counts"], &keys)?;
            let refused = map(
                &v["refused_counts"],
                &["unsupported_profile", "invalid_or_unverified"],
            )?;
            let owners = count(&v["observed_owner_count"])?;
            if views.values().chain(refused.values()).sum::<u64>() != owners {
                return Err(bad("native reference owner accounting differs"));
            }
            Ok(
                json!({"archive_version":count(&v["archive_version"])?,"observed_owner_count":owners,"view_counts":views,"refused_counts":refused,"coverage":"standard_object_attribute_owners_only"}),
            )
        }
        _ => Err(bad("unknown native diagnostic command")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_metadata_projection_omits_source_text_and_keeps_counts() {
        let v = json!({"inspection_only":true,"metadata_profile":"standard_units_text_dot","report":{"archive_version":80,"units":{"unit_system":2,"metres_per_unit":0.001},"layers":[{"name":"synthetic private layer"}],"object_records":2,"omitted_records":[{"type_code":99}],"text_dots":[{"text":"synthetic private dot"}]}});
        let o = project_success("3dm-metadata", &serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(o["layer_count"], 1);
        assert_eq!(o["text_dot_count"], 1);
        assert!(!o.to_string().contains("private"));
        let mut v = v;
        v["write_authorized"] = json!(true);
        assert!(project_success("3dm-metadata", &serde_json::to_vec(&v).unwrap()).is_err());
    }
    #[test]
    fn native_reference_owner_counts_must_reconcile_and_refusal_text_is_not_relayed() {
        let v = json!({"inspection_only":true,"native_import_verified":false,"write_authorized":false,"project_coordinates_verified":false,"source_coordinates_only":true,"coverage":"standard_object_attribute_owners_only","archive_version":80,"observed_owner_count":3,"view_counts":{"line":2},"refused_counts":{"unsupported_profile":1}});
        assert!(project_success(
            "3dm-reference-view-summary",
            &serde_json::to_vec(&v).unwrap()
        )
        .is_ok());
        let mut v = v;
        v["observed_owner_count"] = json!(4);
        assert!(project_success(
            "3dm-reference-view-summary",
            &serde_json::to_vec(&v).unwrap()
        )
        .is_err());
        assert_eq!(classify_refusal(br#"{"ok":false,"error":"unsupported interchange data: native 3DM: unverified Extrusion profile class"}"#),"unsupported_extrusion_profile_class");
        assert_eq!(
            classify_refusal(br#"{"ok":false,"error":"synthetic path or source data"}"#),
            "native_refusal_unclassified"
        );
    }
}
