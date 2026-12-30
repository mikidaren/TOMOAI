use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use tomoai_core::types::{ErrorCode, Fault, Result};

fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
const USAGE: &str = "tomoai cad2bim ARCHITECTURE_DXF STRUCTURE_DXF INSTRUCTION_MD --native TOMO3D --out NEW_DIR [--mode autonomous_complete|strict_review] [--export-native TOMO3D] [--source-time-budget-seconds N] [--axis-match-tolerance-mm N]\ntomoai cad2bim batch CASE_ROOT --native TOMO3D --out NEW_DIR [same options]";
pub fn help() -> Value {
    json!({"usage":USAGE,"default_mode":"autonomous_complete","provider_calls":0,
        "batch":"Immediate child case directories only; each must have instruction.md and architecture.dxf/structure.dxf together, flat or under input/. Sequential, independent outputs.",
        "units":"Read original instruction and source CAD declarations; unknown units are reported, never silently forced.",
        "result":"Each case has result.json with input pins, actual reconstruction state, native head, IFC path/pin and native lint result. A partial or unverified result is not a complete reconstruction.",
        "exit_codes":{"0":"A pinned IFC was written and native lint is verified or unverified (not an assertion of source completeness)","2":"Invalid request, invalid lint, exporter failure, or local execution failure","3":"No usable IFC was produced"}})
}
fn canonical_file(p: &Path) -> Result<PathBuf> {
    let p = p
        .canonicalize()
        .map_err(|_| bad("input file unavailable"))?;
    if !p.is_file() {
        return Err(bad("expected input file"));
    }
    Ok(p)
}
fn digest(p: &Path) -> Result<String> {
    let mut f = fs::File::open(p).map_err(|_| bad("file pin read"))?;
    let mut h = Sha256::new();
    let mut bytes = [0; 64 * 1024];
    loop {
        let n = f.read(&mut bytes).map_err(|_| bad("file pin read"))?;
        if n == 0 {
            break;
        }
        h.update(&bytes[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn fresh_dir(p: &Path) -> Result<PathBuf> {
    fs::create_dir(p).map_err(|_| bad("fresh existing-parent output directory required"))?;
    p.canonicalize()
        .map_err(|_| bad("output directory unavailable"))
}
fn record(p: &Path, v: &Value) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .map_err(|_| bad("fresh local receipt required"))?;
    serde_json::to_writer_pretty(&mut f, v).map_err(|_| bad("local receipt write"))?;
    f.write_all(b"\n")
        .and_then(|_| f.sync_all())
        .map_err(|_| bad("local receipt sync"))
}
struct Options {
    native: PathBuf,
    native_sha: String,
    export_native: PathBuf,
    export_sha: String,
    out: PathBuf,
    mode: String,
    source_time: u64,
    axis_tol: f64,
}
fn parse_options(args: &[OsString]) -> Result<Options> {
    let mut values = std::collections::BTreeMap::new();
    for pair in args.chunks(2) {
        if pair.len() != 2 {
            return Err(bad(USAGE));
        }
        let key = pair[0].to_str().ok_or_else(|| bad(USAGE))?;
        if !matches!(
            key,
            "--native"
                | "--export-native"
                | "--out"
                | "--mode"
                | "--source-time-budget-seconds"
                | "--axis-match-tolerance-mm"
        ) || values.insert(key, &pair[1]).is_some()
        {
            return Err(bad(USAGE));
        }
    }
    let required = |key| values.get(key).copied().ok_or_else(|| bad(USAGE));
    let native = canonical_file(Path::new(required("--native")?))?;
    let export_native = match values.get("--export-native") {
        Some(p) => canonical_file(Path::new(p))?,
        None => native.clone(),
    };
    let native_sha = digest(&native)?;
    let export_sha = if export_native == native {
        native_sha.clone()
    } else {
        digest(&export_native)?
    };
    let out = PathBuf::from(required("--out")?);
    let str_value = |key| {
        values
            .get(key)
            .map(|p| p.to_str().ok_or_else(|| bad(USAGE)))
            .transpose()
    };
    let mode = str_value("--mode")?
        .unwrap_or("autonomous_complete")
        .to_owned();
    if !matches!(mode.as_str(), "autonomous_complete" | "strict_review") {
        return Err(bad(USAGE));
    }
    let source_time = str_value("--source-time-budget-seconds")?
        .unwrap_or("600")
        .parse::<u64>()
        .map_err(|_| bad(USAGE))?;
    let axis_tol = str_value("--axis-match-tolerance-mm")?
        .unwrap_or("1")
        .parse::<f64>()
        .map_err(|_| bad(USAGE))?;
    if source_time == 0 || !axis_tol.is_finite() || axis_tol <= 0. {
        return Err(bad(USAGE));
    }
    Ok(Options {
        native,
        native_sha,
        export_native,
        export_sha,
        out,
        mode,
        source_time,
        axis_tol,
    })
}
fn source_files(paths: [PathBuf; 3]) -> Result<[PathBuf; 3]> {
    let [a, s, i] = paths;
    let a = canonical_file(&a)?;
    let s = canonical_file(&s)?;
    let i = canonical_file(&i)?;
    if a == s
        || a == i
        || s == i
        || ![&a, &s].iter().all(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case("dxf"))
        })
    {
        return Err(bad(
            "distinct architecture/structure DXFs and instruction file required",
        ));
    }
    Ok([a, s, i])
}
fn case_files(dir: &Path) -> Option<[PathBuf; 3]> {
    let input = if dir.join("input").is_dir() {
        dir.join("input")
    } else {
        dir.to_owned()
    };
    let files = [
        input.join("architecture.dxf"),
        input.join("structure.dxf"),
        dir.join("instruction.md"),
    ];
    files.iter().all(|p| p.is_file()).then_some(files)
}
fn lint_status(report: &Value, code: Option<i32>) -> &'static str {
    match (report["status"].as_str(), code) {
        (Some("invalid"), _) => "invalid",
        (Some("verified"), Some(0)) => "verified",
        (Some("unverified"), Some(2)) => "unverified",
        _ => "unavailable",
    }
}
fn lint(o: &Options, ifc: &Path, out: &Path) -> Result<Value> {
    if digest(&o.export_native)? != o.export_sha {
        return Err(bad("IFC native carrier changed"));
    }
    let result = Command::new(&o.export_native)
        .arg("lint-ifc")
        .arg(ifc)
        .arg("--json")
        .output()
        .map_err(|_| bad("native IFC lint unavailable"))?;
    let status = result.status.code();
    // Native lint deliberately uses nonzero status for unsupported/unverified
    // witnesses. Preserve its actual report and exit status rather than assert pass.
    let report:Value=serde_json::from_slice(&result.stdout)
        .unwrap_or_else(|_|json!({"state":"native_lint_report_unavailable","stderr":String::from_utf8_lossy(&result.stderr)}));
    let classification = lint_status(&report, status);
    let v = json!({"native_exit_code":status,"native_lint_status":classification,"native_lint_passed":classification=="verified",
        "report":report,"ifc_sha256":digest(ifc)?});
    record(&out.join("ifc-lint.json"), &v)?;
    Ok(v)
}
fn run_case(o: &Options, files: [PathBuf; 3], out: &Path) -> Result<(Value, i32)> {
    let paths = source_files(files)?;
    let input = fresh_dir(&out.join("source"))?;
    let input_dir = fresh_dir(&input.join("input"))?;
    let names = [
        input_dir.join("architecture.dxf"),
        input_dir.join("structure.dxf"),
        input.join("instruction.md"),
    ];
    let mut pins = Vec::new();
    for ((p, q), role) in
        paths
            .iter()
            .zip(&names)
            .zip(["architectural", "structural", "instruction"])
    {
        let sha = digest(p)?;
        fs::copy(p, q).map_err(|_| bad("isolated source copy failed"))?;
        if digest(q)? != sha || digest(p)? != sha {
            return Err(bad("input changed during isolated source copy"));
        }
        pins.push(json!({"role":role,"original_path":p,"isolated_path":q,"sha256":sha}));
    }
    let req = json!({"schema":"tomoai.dxf-reconstruct-case-request/1","case_root":input,"out":out.join("case"),
        "native":o.native,"native_sha256":o.native_sha,"export_native":o.export_native,"export_native_sha256":o.export_sha,
        "axis_match_tolerance_mm":o.axis_tol,"source_time_budget_seconds":o.source_time,"allow_isolated_draft":true,
        "source_resolution_mode":o.mode,"persist_append_series":o.mode=="autonomous_complete"});
    let raw = serde_json::to_vec(&req).map_err(|_| bad("case request encoding"))?;
    let reconstruction = tomoai_core::dxf_reconstruct_case::run_reconstructed_case_request(&raw);
    for ((p, q), proof) in paths.iter().zip(&names).zip(&pins) {
        if digest(p)? != proof["sha256"].as_str().unwrap()
            || digest(q)? != proof["sha256"].as_str().unwrap()
        {
            return Err(bad("original input changed"));
        }
    }
    let mut summary = json!({"schema":"tomoai.offline-cad2bim-result/1","source_resolution_mode":o.mode,"input_pins":pins,
        "original_inputs_unchanged":true,"provider_calls":0,"native_sha256":o.native_sha,"export_native_sha256":o.export_sha,
        "complete_reconstruction_claim":false,"source_completion_status":"source_only","ifc_export_status":"not_written","native_lint_status":"not_run","ifc":null});
    let mut exit = 3;
    match reconstruction {
        Err(e) => {
            summary["state"] = json!("reconstruction_failed");
            summary["source_completion_status"] = json!("unknown");
            summary["fault"] = json!({"code":e.code,"message":e.message});
            exit = 2;
        }
        Ok(result) => {
            summary["state"] = result["state"].clone();
            let complete = result["complete_reconstruction_claim"] == true;
            summary["complete_reconstruction_claim"] = json!(complete);
            summary["source_completion_status"] = json!(if complete {
                "complete"
            } else if result["native_head"].is_object() {
                "partial"
            } else {
                "source_only"
            });
            let attempted_failed_export = result["stages"].as_array().is_some_and(|rows| {
                rows.iter().any(|row| {
                    row["stage"].as_str().is_some_and(|s| s.starts_with("ifc"))
                        && row["state"] != "completed"
                })
            });
            if attempted_failed_export && result["ifc_export_performed"] != true {
                summary["ifc_export_status"] = json!("failed");
                exit = 2;
            }
            if result["ifc_export_performed"] == true {
                let receipt = result["ifc"]["receipt_path"]
                    .as_str()
                    .map(PathBuf::from)
                    .ok_or_else(|| bad("IFC receipt path unavailable"))?;
                let ifc = receipt
                    .parent()
                    .ok_or_else(|| bad("IFC receipt owner"))?
                    .join("model.ifc");
                let ifc_sha = digest(&ifc)?;
                if result["ifc"]["receipt"]["ifc_sha256"].as_str() != Some(ifc_sha.as_str()) {
                    return Err(bad("exported IFC pin differs"));
                }
                summary["ifc_export_status"] = json!("written");
                match lint(o, &ifc, out) {
                    Ok(l) => {
                        summary["native_lint_status"] = l["native_lint_status"].clone();
                        exit = match l["native_lint_status"].as_str() {
                            Some("verified" | "unverified") => 0,
                            _ => 2,
                        };
                        summary["ifc"] = json!({"path":ifc,"sha256":ifc_sha,"lint":l});
                    }
                    Err(e) => {
                        summary["native_lint_status"] = json!("unavailable");
                        exit = 2;
                        summary["ifc"] = json!({"path":ifc,"sha256":ifc_sha,"lint":{"state":"native_lint_failed","native_lint_status":"unavailable","native_lint_passed":false,"fault":{"code":e.code,"message":e.message}}});
                    }
                }
            }
            summary["reconstruction"] = result;
        }
    }
    summary["exit_code"] = json!(exit);
    record(&out.join("result.json"), &summary)?;
    Ok((summary, exit))
}
pub fn run(args: &[OsString]) -> Result<(Value, i32)> {
    if args.len() == 1 && args[0] == "--help" {
        return Ok((help(), 0));
    }
    if args.first().is_some_and(|x| x == "batch") {
        let root = Path::new(args.get(1).ok_or_else(|| bad(USAGE))?)
            .canonicalize()
            .map_err(|_| bad("batch root unavailable"))?;
        let o = parse_options(args.get(2..).ok_or_else(|| bad(USAGE))?)?;
        let mut cases = Vec::new();
        // Do not read sibling files or recurse into evaluator/reference directories.
        for x in fs::read_dir(&root).map_err(|_| bad("batch root read"))? {
            let x = x.map_err(|_| bad("batch entry read"))?;
            if x.file_type().map_err(|_| bad("batch entry type"))?.is_dir() {
                if let Some(files) = case_files(&x.path()) {
                    cases.push((x.file_name(), files));
                }
            }
        }
        cases.sort_by(|a, b| a.0.cmp(&b.0));
        if cases.is_empty() {
            return Err(bad("batch root contains no standard three-file cases"));
        }
        let out = fresh_dir(&o.out)?;
        let mut rows = Vec::new();
        let mut exit = 0;
        for (name, files) in cases {
            let case_out = fresh_dir(&out.join(&name))?;
            let name = name.to_string_lossy();
            eprintln!("cad2bim: {}", name);
            let row = match run_case(&o, files, &case_out) {
                Ok((s, c)) => {
                    json!({"case":name,"exit_code":c,"state":s["state"],"source_completion_status":s["source_completion_status"],"ifc_export_status":s["ifc_export_status"],"native_lint_status":s["native_lint_status"],"input_pins":s["input_pins"],"ifc":{"path":s["ifc"]["path"],"sha256":s["ifc"]["sha256"],"lint_passed":s["ifc"]["lint"]["native_lint_passed"],"lint_status":s["ifc"]["lint"]["report"]["status"]},"result_path":case_out.join("result.json")})
                }
                Err(e) => {
                    let v = json!({"case":name,"exit_code":2,"state":"local_execution_failed","fault":{"code":e.code,"message":e.message}});
                    if !case_out.join("result.json").exists() {
                        record(&case_out.join("result.json"), &v)?;
                    }
                    v
                }
            };
            let c = row["exit_code"].as_i64().unwrap_or(2) as i32;
            if c == 2 {
                exit = 2;
            } else if c == 3 && exit == 0 {
                exit = 3;
            }
            rows.push(row);
        }
        let result = json!({"schema":"tomoai.offline-cad2bim-batch/1","source_resolution_mode":o.mode,"provider_calls":0,"cases":rows,"exit_code":exit});
        record(&out.join("batch-result.json"), &result)?;
        Ok((result, exit))
    } else {
        if args.len() < 3 {
            return Err(bad(USAGE));
        }
        let files = source_files([
            PathBuf::from(&args[0]),
            PathBuf::from(&args[1]),
            PathBuf::from(&args[2]),
        ])?;
        let o = parse_options(&args[3..])?;
        let out = fresh_dir(&o.out)?;
        run_case(&o, files, &out)
    }
}

#[cfg(test)]
mod tests {
    use super::lint_status;
    use serde_json::json;
    #[test]
    fn lint_classification_does_not_equate_unverified_with_invalid_or_verified() {
        assert_eq!(
            lint_status(&json!({"status":"verified"}), Some(0)),
            "verified"
        );
        assert_eq!(
            lint_status(&json!({"status":"unverified"}), Some(2)),
            "unverified"
        );
        assert_eq!(
            lint_status(&json!({"status":"invalid"}), Some(2)),
            "invalid"
        );
        assert_eq!(lint_status(&json!({}), Some(2)), "unavailable");
        assert_eq!(
            lint_status(&json!({"status":"verified"}), Some(2)),
            "unavailable"
        );
    }
}
