//! Host-only capture of a fresh local native render. A render is evidence of
//! displayed native geometry, not a semantic image match or survey.
use crate::{
    reference_input::decode,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
/// Matches the native renderer display-only occurrence budget (not geometry edit limits).
pub const MAX_NATIVE_RENDER_OCCURRENCES: u64 = 2048;
const MAX_CP: u64 = crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64;
const MAX_EXE: u64 = 256 * 1024 * 1024;
const MAX_REPORT: u64 = 16 * 1024;
const MAX_PNG: u64 = 4 * 1024 * 1024;
/// Native RGB8 lossless raster at the existing 4,194,304-pixel budget.
pub const MAX_NATIVE_PREVIEW_PNG_BYTES: u64 = 16 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativePreviewSpec {
    view: &'static str,
    width: u32,
    height: u32,
}
impl Default for NativePreviewSpec {
    fn default() -> Self {
        Self {
            view: "4view",
            width: 1200,
            height: 600,
        }
    }
}
impl NativePreviewSpec {
    pub fn new(view: &str, width: u32, height: u32) -> Result<Self> {
        // Same camera names and raster budget as native render-exact.
        let view = match view {
            "4view" => "4view",
            "front" => "front",
            "top" => "top",
            "right" => "right",
            "iso" => "iso",
            "ground" => "ground",
            _ => {
                return Err(bad(
                    "native view must be 4view, front, top, right, iso or ground",
                ))
            }
        };
        if !(8..=4096).contains(&width)
            || !(8..=4096).contains(&height)
            || u64::from(width) * u64::from(height) > 4_194_304
        {
            return Err(bad(
                "native raster dimensions 8..4096, at most 4194304 pixels",
            ));
        }
        Ok(Self {
            view,
            width,
            height,
        })
    }
    pub fn view(self) -> &'static str {
        self.view
    }
    pub fn dimensions(self) -> (u32, u32) {
        (self.width, self.height)
    }
}
/// Observe the native renderer's perspective-camera metadata. This is not a
/// calibrated correspondence to an architectural source photograph.
pub(crate) fn is_ground_camera(c: &Value) -> bool {
    let vector = |key: &str, n: usize| {
        c[key].as_array().is_some_and(|a| {
            a.len() == n && a.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))
        })
    };
    c["projection"] == "perspective"
        && c["camera_fit"] == "whole_model_ground_preset"
        && c["coordinate_frame"] == "renderer_rebased_metres"
        && c["depth_representation"] == "reciprocal_camera_depth"
        && c["focal_pixels"]
            .as_f64()
            .is_some_and(|v| v.is_finite() && v > 0.)
        && ["eye", "forward", "right", "up"]
            .iter()
            .all(|key| vector(key, 3))
        && vector("film_center", 2)
}
fn error(c: ErrorCode, s: &str) -> Fault {
    Fault::new(c, s)
}
fn bad(s: &str) -> Fault {
    error(ErrorCode::InvalidIntent, s)
}
fn unknown(s: &str) -> Fault {
    error(ErrorCode::Unknown, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn regular(p: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(p).map_err(|_| bad("local file unavailable"))?;
    if !m.is_file() || m.file_type().is_symlink() {
        return Err(bad("regular nonsymlink file required"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(bad("reparse file refused"));
        }
    }
    Ok(m)
}
pub(crate) fn bounded(p: &Path, cap: u64) -> Result<Vec<u8>> {
    let m = regular(p)?;
    if m.len() == 0 || m.len() > cap {
        return Err(bad("local file cap"));
    }
    let mut b = Vec::with_capacity(m.len() as usize);
    File::open(p)
        .map_err(|_| bad("local read"))?
        .take(cap + 1)
        .read_to_end(&mut b)
        .map_err(|_| bad("local read"))?;
    if b.len() as u64 != m.len() {
        return Err(bad("local file changed"));
    }
    Ok(b)
}
fn new(p: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(p)
        .map_err(|_| unknown("new capture file required"))
}
fn write_new(p: &Path, b: &[u8]) -> Result<()> {
    let mut f = new(p)?;
    f.write_all(b)
        .and_then(|_| f.sync_all())
        .map_err(|_| unknown("capture write unknown"))
}
fn digest_file(p: &Path, cap: u64) -> Result<String> {
    let m = regular(p)?;
    if m.len() == 0 || m.len() > cap {
        return Err(bad("native carrier cap"));
    }
    let mut f = File::open(p).map_err(|_| bad("native carrier read"))?;
    let mut h = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|_| bad("carrier read"))?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > cap {
            return Err(bad("carrier cap"));
        }
        h.update(&buf[..n]);
    }
    if count != m.len() {
        return Err(bad("carrier length changed"));
    }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
#[cfg(windows)]
fn local_windows_path(p: &Path, allow_verbatim_disk: bool) -> Result<()> {
    use std::{
        os::windows::fs::MetadataExt,
        path::{Component, Prefix},
    };
    let mut comps = p.components();
    let ok = matches!(comps.next(),Some(Component::Prefix(x)) if matches!(x.kind(),Prefix::Disk(_))||(allow_verbatim_disk&&matches!(x.kind(),Prefix::VerbatimDisk(_))));
    if !ok {
        return Err(bad("local disk path required"));
    }
    for c in comps {
        match c {
            Component::RootDir => {}
            Component::Normal(s) => {
                let s = s.to_str().ok_or_else(|| bad("nonportable path"))?;
                let name = s
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(' ')
                    .to_ascii_uppercase();
                let bad_dos = matches!(
                    name.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                ) || ["COM", "LPT"].iter().any(|p| {
                    name.strip_prefix(*p).is_some_and(|n| {
                        matches!(
                            n,
                            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                        )
                    })
                });
                if bad_dos
                    || s.contains([':', '*', '?', '"', '<', '>', '|'])
                    || s.ends_with(['.', ' '])
                    || s.chars().any(char::is_control)
                {
                    return Err(bad("ambiguous local path"));
                }
            }
            _ => return Err(bad("noncanonical path components")),
        }
    }
    for a in p.ancestors() {
        match fs::symlink_metadata(a) {
            Ok(m) => {
                if m.file_attributes() & 0x400 != 0 {
                    return Err(bad("reparse ancestor refused"));
                }
            }
            Err(e) if a == p && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(bad("local path ancestor unavailable")),
        }
    }
    Ok(())
}
pub(crate) fn canonical_file(p: &Path) -> Result<PathBuf> {
    if !p.is_absolute() {
        return Err(bad("absolute local input required"));
    }
    #[cfg(windows)]
    local_windows_path(p, true)?;
    regular(p)?;
    let canonical = p.canonicalize().map_err(|_| bad("local canonical file"))?;
    #[cfg(windows)]
    local_windows_path(&canonical, true)?;
    Ok(canonical)
}
fn fresh_dir(p: &Path) -> Result<PathBuf> {
    if !p.is_absolute() {
        return Err(bad("absolute output required"));
    }
    #[cfg(windows)]
    local_windows_path(p, true)?;
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| bad("portable output leaf required"))?;
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains([':', '\\'])
        || name.ends_with(['.', ' '])
        || name.chars().any(char::is_control)
    {
        return Err(bad("unsafe output leaf"));
    }
    let parent = p.parent().ok_or_else(|| bad("output parent absent"))?;
    let m = fs::symlink_metadata(parent).map_err(|_| bad("output parent unavailable"))?;
    if !m.is_dir() || m.file_type().is_symlink() {
        return Err(bad("output parent must be local regular directory"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(bad("output reparse directory refused"));
        }
    }
    let target = parent
        .canonicalize()
        .map_err(|_| bad("output canonical parent"))?
        .join(name);
    if !matches!(fs::symlink_metadata(&target),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Err(bad("capture output already exists"));
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(&target)
        .map_err(|_| bad("cannot reserve new capture output"))?;
    Ok(target)
}
/// Only a trusted local host can supply these paths and pins. No model tool
/// can invoke it. The caller must independently authorize an isolated render.
pub fn capture_local_preview(
    checkpoint: &Path,
    checkpoint_pin: &str,
    renderer: &Path,
    renderer_pin: &str,
    out: &Path,
    revision: u64,
    expected_visible: u64,
    allow: bool,
) -> Result<Value> {
    capture_local_preview_with_spec(
        checkpoint,
        checkpoint_pin,
        renderer,
        renderer_pin,
        out,
        revision,
        expected_visible,
        NativePreviewSpec::default(),
        allow,
    )
}
/// A caller-selected native raster view; no geometry mutation or model call.
pub fn capture_local_preview_with_spec(
    checkpoint: &Path,
    checkpoint_pin: &str,
    renderer: &Path,
    renderer_pin: &str,
    out: &Path,
    revision: u64,
    expected_visible: u64,
    spec: NativePreviewSpec,
    allow: bool,
) -> Result<Value> {
    if !allow {
        return Err(error(
            ErrorCode::WriteNotAuthorized,
            "local render permission required",
        ));
    }
    if !valid_sha(checkpoint_pin)
        || !valid_sha(renderer_pin)
        || !(1..=MAX_NATIVE_RENDER_OCCURRENCES).contains(&expected_visible)
    {
        return Err(bad("capture pins or occurrence boundary"));
    }
    let cp = canonical_file(checkpoint)?;
    let exe = canonical_file(renderer)?;
    let bytes = bounded(&cp, MAX_CP)?;
    if sha(&bytes) != checkpoint_pin || digest_file(&exe, MAX_EXE)? != renderer_pin {
        return Err(error(ErrorCode::Stale, "capture input pin changed"));
    }
    let c: Value = serde_json::from_slice(&bytes).map_err(|_| bad("invalid native checkpoint"))?;
    let codec = c["schema"].as_str().unwrap_or("");
    if !matches!(codec, "tomo.session-history/4" | "tomo.session-history/7")
        || c["revision"].as_u64() != Some(revision)
    {
        return Err(bad("capture native revision or schema"));
    }
    let dir = fresh_dir(out)?;
    let cp_copy = dir.join("checkpoint.json");
    let preview = dir.join("preview.png");
    let carrier = dir.join(if cfg!(windows) {
        "renderer.exe"
    } else {
        "renderer"
    });
    write_new(&cp_copy, &bytes)?;
    let mut src = File::open(&exe)
        .map_err(|_| unknown("native source open"))?
        .take(MAX_EXE + 1);
    let mut dst = new(&carrier)?;
    let copied =
        std::io::copy(&mut src, &mut dst).map_err(|_| unknown("renderer staging error"))?;
    dst.sync_all()
        .map_err(|_| unknown("renderer staging sync"))?;
    drop(dst);
    if copied > MAX_EXE || digest_file(&carrier, MAX_EXE)? != renderer_pin {
        return Err(unknown("staged renderer pin mismatch"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&carrier, fs::Permissions::from_mode(0o500))
            .map_err(|_| unknown("renderer stage permissions"))?;
    }
    let context_pin = if codec == "tomo.session-history/7" {
        let projection = dir.join("checkpoint-context.json");
        crate::reference_runner::native_checkpoint_context::read_current_context(
            &carrier,
            renderer_pin,
            &cp_copy,
            checkpoint_pin,
            revision,
            codec,
            &projection,
        )?;
        Some(digest_file(&projection, MAX_CP)?)
    } else {
        None
    };
    let width = spec.width.to_string();
    let height = spec.height.to_string();
    let png_limit = if spec == NativePreviewSpec::default() {
        MAX_PNG
    } else {
        MAX_NATIVE_PREVIEW_PNG_BYTES
    };
    let mut args = vec![
        "render-exact",
        "checkpoint.json",
        "--out",
        "preview.png",
        "--input-format",
        "checkpoint",
        "--views",
        spec.view,
        "--width",
        &width,
        "--height",
        &height,
        "--chord-m",
        "0.001",
        "--bg",
        "light",
        "--assembly-view",
    ];
    if spec.view == "ground" {
        args.extend(["--style", "shaded"]);
    }
    let argv = serde_json::to_vec(&args).map_err(|_| unknown("render argv"))?;
    let started = json!({"schema":"tomoai.native-preview-started/1","checkpoint_sha256":checkpoint_pin,"renderer_sha256":renderer_pin,"revision":revision,"occurrence_count":expected_visible,"invocation_argv":args,"invocation_argv_sha256":sha(&argv),"actual_carrier_started":false});
    let started_bytes = serde_json::to_vec(&started).map_err(|_| unknown("render reservation"))?;
    write_new(&dir.join("started.json"), &started_bytes)?;
    if canonical_file(checkpoint)? != cp
        || canonical_file(renderer)? != exe
        || digest_file(&exe, MAX_EXE)? != renderer_pin
        || sha(&bounded(&cp, MAX_CP)?) != checkpoint_pin
    {
        return Err(unknown("capture input changed before spawn"));
    }
    let stdout = dir.join("report.json");
    let stderr = dir.join("stderr.txt");
    let mut command = Command::new(&carrier);
    command
        .args(args)
        .current_dir(&dir)
        .env_clear()
        .env("HOME", &dir)
        .env("TMPDIR", &dir)
        .env("TEMP", &dir)
        .env("TMP", &dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(new(&stdout)?))
        .stderr(Stdio::from(new(&stderr)?));
    #[cfg(windows)]
    for key in ["SystemRoot", "WINDIR"] {
        if let Some(v) = std::env::var_os(key) {
            command.env(key, v);
        }
    }
    let t = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|_| unknown("render carrier not started"))?;
    if write_new(
        &dir.join("spawned.json"),
        b"{\"actual_carrier_started\":true}",
    )
    .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(unknown("render carrier started; receipt unknown"));
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(unknown("render status unavailable; no replay"));
            }
        }
        let oversized = [&stdout, &stderr]
            .iter()
            .any(|p| fs::metadata(p).map_or(true, |m| m.len() > MAX_REPORT));
        let png_oversize = fs::metadata(&preview).is_ok_and(|m| m.len() > png_limit);
        if oversized || png_oversize || t.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(unknown("render limit; no replay"));
        }
        thread::sleep(Duration::from_millis(25));
    };
    let process_elapsed_ms = t.elapsed().as_millis();
    if !status.success()
        || fs::metadata(&stderr)
            .map_err(|_| unknown("render stderr missing"))?
            .len()
            != 0
    {
        return Err(unknown("render refused or stderr present; no replay"));
    }
    let report = bounded(&stdout, MAX_REPORT)?;
    let r = strict_json_bounded(&report, MAX_REPORT as usize)
        .map_err(|_| unknown("invalid renderer report"))?;
    let png = bounded(&preview, png_limit)?;
    let (w, h, _) = decode(&png)?;
    if r["ok"] != true
        || r["command"] != "render-exact"
        || r["out"] != "preview.png"
        || r["profile"] != "bounded_native_document_translation_assembly"
        || r["views"] != spec.view
        || (spec.view == "ground"
            && (r["display_style"] != "shaded" || !is_ground_camera(&r["camera"])))
        || r["gpu"] != false
        || w != spec.width as usize
        || h != spec.height as usize
        || r["width"] != w
        || r["height"] != h
        || r["bytes"] != png.len()
        || r["body_count"] != expected_visible
        || r["assembly"]["occurrence_body_count"] != expected_visible
        || r["assembly"]["authored_material_body_count"] != expected_visible
        || r["assembly"]["hidden_body_count"] != 0
        || r["assembly"]["model_body_count"] != 0
        || !r["assembly"]["model_instance_count"]
            .as_u64()
            .is_some_and(|n| (1..=MAX_NATIVE_RENDER_OCCURRENCES).contains(&n))
        || r["chord_tolerance_m"].as_f64() != Some(0.001)
    {
        return Err(unknown("renderer output disagrees with host expectation"));
    }
    if canonical_file(checkpoint)? != cp
        || canonical_file(renderer)? != exe
        || sha(&bounded(&cp, MAX_CP)?) != checkpoint_pin
        || sha(&bounded(&cp_copy, MAX_CP)?) != checkpoint_pin
        || digest_file(&exe, MAX_EXE)? != renderer_pin
        || digest_file(&carrier, MAX_EXE)? != renderer_pin
    {
        return Err(unknown("render input changed after process"));
    }
    let mut c = json!({"schema":"tomoai.native-preview/1","checkpoint_sha256":checkpoint_pin,"renderer_sha256":renderer_pin,"revision":revision,"occurrence_count":expected_visible,"report_sha256":sha(&report),"png_sha256":sha(&png),"png_bytes":png.len(),"width":w,"height":h,"started_sha256":sha(&started_bytes),"invocation_argv_sha256":sha(&argv),"actual_carrier_started":true,"native_render_elapsed_ms":process_elapsed_ms,"execution_authorized":false,"per_view_camera_verified":false,"semantic_visual_match_verified":false,"model_egress_authorized":false,"project_write_authorized":false});
    if let Some(pin) = context_pin {
        c["native_checkpoint_schema"] = json!(codec);
        c["native_checkpoint_context_sha256"] = json!(pin);
    }
    if spec != NativePreviewSpec::default() {
        c["view"] = json!(spec.view);
    }
    if spec.view == "ground" {
        c["camera"] = r["camera"].clone();
        c["display_style"] = r["display_style"].clone();
    }
    // Retain immutable source, copied checkpoint, invocation and outputs; remove only this owned executable copy after successful hash/exit.
    fs::remove_file(&carrier).map_err(|_| unknown("staged renderer cleanup failed"))?;
    let pending = dir.join("complete.pending");
    write_new(
        &pending,
        &serde_json::to_vec(&c).map_err(|_| unknown("capture serialization"))?,
    )?;
    fs::hard_link(&pending, dir.join("complete.json"))
        .map_err(|_| unknown("capture completion publication failed; no replay"))?;
    fs::remove_file(&pending)
        .map_err(|_| unknown("capture completion cleanup uncertain; inspect receipt"))?;
    Ok(c)
}
