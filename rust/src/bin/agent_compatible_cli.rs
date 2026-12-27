//! Host-only CLI parsing for the optional compatible streaming provider.
//! No model-controlled path, endpoint, credentials, or write authority.
#[path = "agent_compatible_dual.rs"]
mod dual;
#[path = "agent_compatible_preview.rs"]
mod preview;
use crate::{
    agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
        DocumentedVisionCapability, MAX_LOGICAL_OUTPUT_TOKENS,
    },
    types::{ErrorCode, Fault, Result},
};
pub(crate) use dual::run_dual_with_dwg;
pub use dual::{dual_help, run_dual};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

pub const MAX_INPUT: usize = 8192;
pub(crate) const USAGE: &str = "agent-compatible-plan | agent-compatible-build | agent-compatible-refine | agent-compatible-split --provider openai|deepseek|gemini|openrouter|opencode|opencode-go|local --model ID --curl ABS --curl-sha256 SHA [--timeout-seconds 1..480 (OpenCode DeepSeek up to 1800)] [--time-budget-seconds 1..10800 (fresh plan/build, distinct from per-request timeout)] [--max-output-tokens N (logical ceiling 1..500000; actual request clamped to provider/model and remaining budget)] [--max-task-tokens N (fresh build, 1..2000000)] [--context-compaction-tokens N (fresh build, estimated text target)] [--max-context-bytes N (fresh build text context, 65536..1048576)] [--non-streaming (explicit complete JSON text planning; public image/visual review remains SSE; never automatic replay)] [--local-port PORT (local only)] [--expected-model ID] [--allow-public-text] [--allow-local-reference-image-vision --local-reference-image ABS SHA (repeat 1..6, fresh isolated build, no public research)] [--compare-local-reference-run ABS --compare-local-reference-sha256 SHA (initial isolated draft + original image identity)] [--compare-current-capture ABS --compare-current-capture-sha256 SHA (verified current successor visual comparison, with ordered --previous-split)] [--allow-public-image-vision (up to three distinct acquired public images, requires public research and documented model)] [--allow-public-draft-review (send fresh isolated public concept PNG and actually observed public reference images)] [--public-browser-cli ABS --public-browser-sha256 SHA (optional pinned agent-browser CLI, not Chrome/Edge/Firefox; ordinary public image search/screenshot)] [--cancel-file ABS] [--allow-public-research --research-root ABS [--pdf-text-tool ABS --pdf-text-tool-sha256 SHA]] [--allow-researched-assumption-draft (build+research only)] [--reuse-public-reference-run ABS (fresh public concept, same prior explicitly named subject)]; build also requires --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft [--allow-local-render --preview-out ABS_NEW]; refine also requires --draft ABS --allow-public-component-controls (public/synthetic generated concept only, sends compact geometry parameters, no images/files); split continuation optionally repeats --previous-split ABS in history order; --allow-storey-core-revision allows explicit additive storey/core edit (split only; flat initial draft or recovered profile triple, --previous-profile-edit ABS may repeat for post-profile edits); --allow-material-groups allows isolated material changes to selected current profile facets/groups (split only, recovered profile, optional ordered previous-profile-edit; optional --visual-feedback-review ABS --visual-feedback-prepared ABS for prior advisory review); --allow-facade-pattern declares the selected pinned native carrier supports atomic multi-member replacement (split only); recovered tapered profile editing additionally uses --world-profile ABS --profile-attempt ABS --seed-manifest-sha256 SHA (all three, retain original draft/previous-split chain); raw UTF-8 prompt on stdin";

pub fn help(command: &str) -> Value {
    if command == "agent-compatible-source-review" {
        return serde_json::json!({"schema":"tomoai.compatible-agent-help/1","command":command,
            "usage":"agent-compatible-source-review --provider NAME --model ID --curl ABS --curl-sha256 SHA --native-cli ABS --native-sha256 SHA --dwg-source ABS --dwg-sha256 SHA --out NEW --allow-local-dwg-derived-text --allow-local-dwg-derived-image-vision --max-task-tokens N --time-budget-seconds N [--reference-prepare-seconds N] [--reference-set-root ABS --reference-set-sha256 SHA (explicit retained same-source set)] [--dwg-units mm|cm|m|in|ft] [--context-compaction-tokens N] [--max-output-tokens N] [--max-context-bytes N] [--timeout-seconds N] [--expected-model ID] [--local-port PORT] [--non-streaming] [--cancel-file ABS]",
            "input":"Original UTF-8 source-review goal on stdin. Only actual derived DWG text/PNG to selected model; raw file local. No geometry, no current project write. Output reference-review-result.json and actual retained reference set; unknown/partial allowed.",
            "provider_credentials":"Existing selected provider environment; never a command-line key.","actual_provider_calls":0,"actual_network_calls":0,"execution_authorized":false});
    }
    serde_json::json!({"schema":"tomoai.compatible-agent-help/1","command":command,"usage":USAGE,
        "input":"Bounded UTF-8 prompt on stdin; EOF starts the run.",
        "credentials":{"openai":"OPENAI_API_KEY","deepseek":"DEEPSEEK_API_KEY","gemini":"GEMINI_API_KEY","openrouter":"OPENROUTER_API_KEY","opencode":"OPENCODE_API_KEY","opencode-go":"OPENCODE_API_KEY","local":null},
        "permissions":{"allow_public_text":"Send original public goal and bounded text observations to selected service; no standalone source lookup.","allow_public_research":"Separate fixed public-source acquisition; requires text consent and dedicated local root.","pdf_text_tool":"Optional pinned local extraction; no raw asset upload.","allow_isolated_draft":"Build only; pinned native and fresh isolated destination, not current project.","allow_local_render":"Optional paired build-only CPU preview using the same pinned native; no model egress.","allow_researched_assumption_draft":"Additional explicit researched concept grant; source-bound, not surveyed or complete reconstruction.","allow_storey_core_revision":"Explicit additive isolated concept edit of offered existing floor/core controls, not project write or verified original interiors. Profile mode retains predecessor history and the exact native station map."},
        "no_credential_or_text_consent":"With valid configuration: local ask only; no provider request.",
        "local_only_command":"tomoai ask","cancellation":"Request stop via new cancel file. Already-started work or billing may remain unknown.",
        "retry":"HTTP status and optional numeric Retry-After are reported. No automatic retry or fallback.",
        "actual_provider_calls":0,"actual_network_calls":0,"execution_authorized":false})
}
fn invalid(message: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn invalid_pin() -> Fault {
    invalid("exact lowercase SHA-256 required")
}
fn required<'a>(values: &'a BTreeMap<String, OsString>, key: &str) -> Result<&'a OsString> {
    values.get(key).ok_or_else(|| invalid(USAGE))
}
fn text<'a>(values: &'a BTreeMap<String, OsString>, key: &str) -> Result<&'a str> {
    required(values, key)?
        .to_str()
        .ok_or_else(|| invalid("UTF-8 provider argument required"))
}
fn pin<'a>(values: &'a BTreeMap<String, OsString>, key: &str) -> Result<&'a str> {
    let s = text(values, key)?;
    if s.len() != 64
        || !s
            .bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
    {
        return Err(invalid_pin());
    }
    Ok(s)
}
fn integer(s: &str) -> Result<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("unsigned decimal provider argument required"));
    }
    s.parse()
        .map_err(|_| invalid("provider numeric argument outside range"))
}
fn same_canonical_path(supplied: &Path, actual: &Path) -> bool {
    // Windows canonicalize adds the verbatim drive prefix to the same directory.
    // Accept that representation of an ordinary absolute path, not a different
    // resolved directory, and use the canonical value for all subsequent work.
    #[cfg(windows)]
    let same_path = actual == supplied
        || actual
            .to_str()
            .and_then(|x| x.strip_prefix("\\\\?\\"))
            .is_some_and(|x| supplied.to_str() == Some(x));
    #[cfg(not(windows))]
    let same_path = actual == supplied;
    same_path
}
fn fresh_path(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(invalid("absolute new local path required"));
    }
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        _ => return Err(invalid("fresh local path required")),
    }
    let parent = path
        .parent()
        .ok_or_else(|| invalid("local path parent required"))?;
    let parent_actual =
        fs::canonicalize(parent).map_err(|_| invalid("local path parent unavailable"))?;
    let same_parent = same_canonical_path(parent, &parent_actual);
    if !same_parent || !fs::metadata(parent).is_ok_and(|m| m.is_dir()) {
        return Err(invalid("canonical existing local directory required"));
    }
    Ok(parent_actual.join(
        path.file_name()
            .ok_or_else(|| invalid("local filename required"))?,
    ))
}
fn verify_native(path: &Path, expected: &str) -> Result<()> {
    const MAX: u64 = 256 * 1024 * 1024;
    if !path.is_absolute() {
        return Err(invalid("absolute native program required"));
    }
    let meta = fs::symlink_metadata(path).map_err(|_| invalid("native program unavailable"))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX {
        return Err(invalid("bounded regular native program required"));
    }
    let mut f = File::open(path).map_err(|_| invalid("native program unavailable"))?;
    let mut hasher = Sha256::new();
    let mut n = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let got = f
            .read(&mut buf)
            .map_err(|_| invalid("native program read failed"))?;
        if got == 0 {
            break;
        }
        n = n
            .checked_add(got as u64)
            .filter(|n| *n <= MAX)
            .ok_or_else(|| invalid("native program byte limit"))?;
        hasher.update(&buf[..got]);
    }
    let observed = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if n != meta.len() || observed != expected {
        return Err(Fault::new(
            ErrorCode::Stale,
            "native program pin mismatch before provider",
        ));
    }
    Ok(())
}

struct BuildArgs {
    native: PathBuf,
    native_pin: String,
    output: PathBuf,
}
struct ResearchArgs {
    root: PathBuf,
    pdf: Option<(PathBuf, String)>,
}
struct TaperedProfileArgs {
    attempt: PathBuf,
    recovered: PathBuf,
    manifest_sha: String,
}
struct SourceReviewArgs {
    drawing: PathBuf,
    pin: String,
    units: Option<String>,
    prepare_seconds: u64,
    retained_reference_set: Option<(PathBuf, String)>,
}
struct Parsed {
    provider: CompatibleProvider,
    model: String,
    expected_model: Option<String>,
    curl: PathBuf,
    curl_pin: String,
    timeout: u64,
    task_time_budget_seconds: Option<u64>,
    max_output_tokens: Option<u64>,
    max_context_bytes: Option<usize>,
    max_task_tokens: Option<u64>,
    context_compaction_tokens: Option<u64>,
    non_streaming: bool,
    local_reference_images: Vec<(PathBuf, String)>,
    local_reference_comparison: Option<(PathBuf, String)>,
    local_current_capture: Option<(PathBuf, String)>,
    allow_text: bool,
    allow_public_image_vision: bool,
    allow_public_draft_review: bool,
    browser: Option<(PathBuf, String)>,
    cancel_file: Option<PathBuf>,
    build: Option<BuildArgs>,
    source_review: Option<SourceReviewArgs>,
    research: Option<ResearchArgs>,
    researched_grant: bool,
    reuse_public_reference: Option<PathBuf>,
    preview_out: Option<PathBuf>,
    refinement_draft: Option<PathBuf>,
    split: bool,
    allow_facade_pattern: bool,
    allow_grouped_member_revision: bool,
    allow_storey_core_revision: bool,
    allow_material_groups: bool,
    visual_feedback: Option<(PathBuf, PathBuf)>,
    tapered_profile: Option<TaperedProfileArgs>,
    previous_splits: Vec<PathBuf>,
    previous_profile_edits: Vec<PathBuf>,
}
fn parse(args: &[OsString]) -> Result<Parsed> {
    let source_review =
        args.first().and_then(|s| s.to_str()) == Some("agent-compatible-source-review");
    let split = args.first().and_then(|s| s.to_str()) == Some("agent-compatible-split");
    let refinement =
        split || args.first().and_then(|s| s.to_str()) == Some("agent-compatible-refine");
    let build = match args.first().and_then(|s| s.to_str()) {
        Some("agent-compatible-plan") => false,
        Some(
            "agent-compatible-build"
            | "agent-compatible-refine"
            | "agent-compatible-split"
            | "agent-compatible-source-review",
        ) => true,
        _ => return Err(invalid(USAGE)),
    };
    // Explicit named options, no duplicates, no positional key/URL, no arbitrary headers.
    let mut values = BTreeMap::<String, OsString>::new();
    let mut switches = BTreeSet::<String>::new();
    let mut previous_splits = Vec::new();
    let mut local_reference_images = Vec::new();
    let mut previous_profile_edits = Vec::new();
    let mut it = args.iter().skip(1);
    while let Some(flag) = it.next() {
        let flag = flag.to_str().ok_or_else(|| invalid(USAGE))?;
        match flag {
            "--local-reference-image" => {
                let path = PathBuf::from(it.next().ok_or_else(|| invalid(USAGE))?);
                let sha = it
                    .next()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| invalid("local image SHA required"))?;
                if !path.is_absolute()
                    || local_reference_images.len() >= 6
                    || sha.len() != 64
                    || !sha
                        .bytes()
                        .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
                {
                    return Err(invalid(
                        "one to six absolute SHA-pinned local reference image files required",
                    ));
                }
                local_reference_images.push((path, sha.to_owned()));
            }
            "--previous-profile-edit" => {
                let supplied = PathBuf::from(it.next().ok_or_else(|| invalid(USAGE))?);
                if !split || !supplied.is_absolute() || previous_profile_edits.len() >= 8 {
                    return Err(invalid(
                        "bounded ordered profile edit continuation required",
                    ));
                }
                let path = fs::canonicalize(&supplied)
                    .map_err(|_| invalid("previous profile edit unavailable"))?;
                if !same_canonical_path(&supplied, &path)
                    || !fs::symlink_metadata(&supplied).is_ok_and(|m| m.is_dir())
                    || previous_profile_edits.contains(&path)
                {
                    return Err(invalid(
                        "canonical distinct profile edit directory required",
                    ));
                }
                previous_profile_edits.push(path);
            }
            "--previous-split" => {
                let p = PathBuf::from(it.next().ok_or_else(|| invalid(USAGE))?);
                if !split
                    || !p.is_absolute()
                    || previous_splits.len()
                        >= crate::reference_runner::component_split::MAX_COMPONENT_PREDECESSORS
                {
                    return Err(invalid(
                        "previous-split only for bounded ordered isolated split chain",
                    ));
                }
                previous_splits.push(
                    fs::canonicalize(&p)
                        .map_err(|_| invalid("previous split directory unavailable"))?,
                );
            }
            "--allow-local-dwg-derived-text"
            | "--allow-local-dwg-derived-image-vision"
            | "--allow-local-reference-image-vision"
            | "--non-streaming"
            | "--allow-public-text"
            | "--allow-public-image-vision"
            | "--allow-public-draft-review"
            | "--allow-isolated-draft"
            | "--allow-public-research"
            | "--allow-researched-assumption-draft"
            | "--allow-local-render"
            | "--allow-public-component-controls"
            | "--allow-grouped-member-revision"
            | "--allow-facade-pattern"
            | "--allow-storey-core-revision"
            | "--allow-material-groups" => {
                if !switches.insert(flag.to_owned()) {
                    return Err(invalid("duplicate compatible provider argument"));
                }
            }
            "--reference-set-root"
            | "--reference-set-sha256"
            | "--dwg-source"
            | "--dwg-sha256"
            | "--dwg-units"
            | "--reference-prepare-seconds"
            | "--provider"
            | "--model"
            | "--expected-model"
            | "--curl"
            | "--curl-sha256"
            | "--timeout-seconds"
            | "--time-budget-seconds"
            | "--max-output-tokens"
            | "--max-context-bytes"
            | "--compare-local-reference-run"
            | "--compare-local-reference-sha256"
            | "--compare-current-capture"
            | "--compare-current-capture-sha256"
            | "--max-task-tokens"
            | "--context-compaction-tokens"
            | "--local-port"
            | "--cancel-file"
            | "--native-cli"
            | "--native-sha256"
            | "--out"
            | "--research-root"
            | "--pdf-text-tool"
            | "--pdf-text-tool-sha256"
            | "--public-browser-cli"
            | "--public-browser-sha256"
            | "--preview-out"
            | "--draft"
            | "--world-profile"
            | "--profile-attempt"
            | "--seed-manifest-sha256"
            | "--visual-feedback-review"
            | "--visual-feedback-prepared"
            | "--reuse-public-reference-run" => {
                let v = it.next().ok_or_else(|| invalid(USAGE))?;
                if v.to_str().is_some_and(|s| s.starts_with("--")) {
                    return Err(invalid(USAGE));
                }
                if values.insert(flag.to_owned(), v.clone()).is_some() {
                    return Err(invalid("duplicate compatible provider argument"));
                }
            }
            _ => return Err(invalid(USAGE)),
        }
    }
    let source_values = [
        "--reference-set-root",
        "--reference-set-sha256",
        "--dwg-source",
        "--dwg-sha256",
        "--dwg-units",
        "--reference-prepare-seconds",
    ];
    let source_switches = [
        "--allow-local-dwg-derived-text",
        "--allow-local-dwg-derived-image-vision",
    ];
    if source_review {
        if !source_switches.iter().all(|v| switches.contains(*v))
            || switches.iter().any(|v| {
                !matches!(
                    v.as_str(),
                    "--allow-local-dwg-derived-text"
                        | "--allow-local-dwg-derived-image-vision"
                        | "--non-streaming"
                )
            })
            || values.keys().any(|v| {
                !matches!(
                    v.as_str(),
                    "--provider"
                        | "--model"
                        | "--expected-model"
                        | "--curl"
                        | "--curl-sha256"
                        | "--timeout-seconds"
                        | "--time-budget-seconds"
                        | "--max-output-tokens"
                        | "--max-context-bytes"
                        | "--max-task-tokens"
                        | "--context-compaction-tokens"
                        | "--local-port"
                        | "--cancel-file"
                        | "--native-cli"
                        | "--native-sha256"
                        | "--out"
                        | "--reference-set-root"
                        | "--reference-set-sha256"
                        | "--dwg-source"
                        | "--dwg-sha256"
                        | "--dwg-units"
                        | "--reference-prepare-seconds"
                )
            })
            || !local_reference_images.is_empty()
            || !previous_splits.is_empty()
            || !previous_profile_edits.is_empty()
        {
            return Err(invalid("source-only DWG review requires explicit derived text/image grants, no draft/public research or extra source"));
        }
    } else if source_values.iter().any(|v| values.contains_key(*v))
        || source_switches.iter().any(|v| switches.contains(*v))
    {
        return Err(invalid(
            "DWG source-review arguments belong only to source-review command",
        ));
    }
    let provider = match text(&values, "--provider")? {
        "openai" => CompatibleProvider::OpenAi,
        "deepseek" => CompatibleProvider::DeepSeek,
        "gemini" => CompatibleProvider::Gemini,
        "openrouter" => CompatibleProvider::OpenRouter,
        "opencode" => CompatibleProvider::OpenCode,
        "opencode-go" => CompatibleProvider::OpenCodeGo,
        "local" => {
            let n = integer(text(&values, "--local-port")?)?;
            let port = u16::try_from(n)
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| invalid("local port must be 1..65535"))?;
            CompatibleProvider::Local { port }
        }
        _ => return Err(invalid("unknown compatible provider")),
    };
    if !matches!(provider, CompatibleProvider::Local { .. }) && values.contains_key("--local-port")
    {
        return Err(invalid(
            "local port is only valid for explicit local provider",
        ));
    }
    let large_deepseek = matches!(
        provider,
        CompatibleProvider::OpenCodeGo | CompatibleProvider::OpenCode
    ) && text(&values, "--model")? == "deepseek-v4.1-flash";
    let timeout = values
        .get("--timeout-seconds")
        .map(|s| {
            integer(
                s.to_str()
                    .ok_or_else(|| invalid("invalid timeout encoding"))?,
            )
        })
        .transpose()?
        .unwrap_or(if large_deepseek { 1200 } else { 35 });
    if !(1..=if large_deepseek { 1800 } else { 480 }).contains(&timeout) {
        return Err(invalid(
            "provider timeout must be 1..480 seconds (OpenCode DeepSeek: 1..1800)",
        ));
    }
    let task_time_budget_seconds = values
        .get("--time-budget-seconds")
        .map(|s| {
            let n = integer(
                s.to_str()
                    .ok_or_else(|| invalid("invalid task wall budget"))?,
            )?;
            if refinement || !(1..=10800).contains(&n) {
                return Err(invalid(
                    "task wall budget only for fresh plan/build, 1..10800 seconds",
                ));
            }
            Ok(n)
        })
        .transpose()?;
    let image_split = split && switches.contains("--allow-local-reference-image-vision");
    let max_output_tokens = values
        .get("--max-output-tokens")
        .map(|s| {
            integer(
                s.to_str()
                    .ok_or_else(|| invalid("invalid output token ceiling"))?,
            )
        })
        .transpose()?;
    if max_output_tokens
        .is_some_and(|n| (refinement && !image_split) || n == 0 || n > MAX_LOGICAL_OUTPUT_TOKENS)
    {
        return Err(invalid(
            "logical output token ceiling only for fresh plan/build, 1..500000; wire clamped to selected provider/model",
        ));
    }
    let max_context_bytes = values
        .get("--max-context-bytes")
        .map(|s| {
            let n = integer(
                s.to_str()
                    .ok_or_else(|| invalid("invalid text context byte ceiling"))?,
            )?;
            if !build || (refinement && !image_split) || !(65536..=1048576).contains(&n) {
                return Err(invalid(
                    "text context byte ceiling only for fresh build, 65536..1048576",
                ));
            }
            Ok(n as usize)
        })
        .transpose()?;
    let token_ceiling = |name: &str, min: u64, max: u64| -> Result<Option<u64>> {
        values
            .get(name)
            .map(|s| {
                let n = integer(s.to_str().ok_or_else(|| invalid("invalid token budget"))?)?;
                if !build || (refinement && !image_split) || !(min..=max).contains(&n) {
                    return Err(invalid(
                        "token budget only for fresh build, within configured limit",
                    ));
                }
                Ok(n)
            })
            .transpose()
    };
    let max_task_tokens = token_ceiling("--max-task-tokens", 1, 2_000_000)?;
    let context_compaction_tokens = token_ceiling("--context-compaction-tokens", 1024, 1_000_000)?;
    let expected_model = values
        .get("--expected-model")
        .map(|v| {
            v.to_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid("UTF-8 expected model required"))
        })
        .transpose()?;
    let curl = PathBuf::from(required(&values, "--curl")?);
    if !curl.is_absolute() {
        return Err(invalid("absolute compatible curl required"));
    }
    let curl_pin = pin(&values, "--curl-sha256")?.to_owned();
    let model = text(&values, "--model")?.to_owned();
    let cancel_file = values
        .get("--cancel-file")
        .map(|p| fresh_path(Path::new(p)))
        .transpose()?;
    let researched_grant = switches.contains("--allow-researched-assumption-draft");
    let review_args = if source_review {
        let total = task_time_budget_seconds
            .ok_or_else(|| invalid("explicit source review task wall budget required"))?;
        if max_task_tokens.is_none() {
            return Err(invalid("explicit source review task token budget required"));
        }
        let drawing = PathBuf::from(required(&values, "--dwg-source")?);
        if !drawing.is_absolute() {
            return Err(invalid("absolute selected DWG required"));
        }
        let units = values
            .get("--dwg-units")
            .map(|v| {
                v.to_str()
                    .ok_or_else(|| invalid("DWG units UTF-8"))
                    .map(str::to_owned)
            })
            .transpose()?;
        if units
            .as_deref()
            .is_some_and(|u| !matches!(u, "mm" | "cm" | "m" | "in" | "ft"))
        {
            return Err(invalid("nominal DWG units mm|cm|m|in|ft"));
        }
        let prepare_seconds = values
            .get("--reference-prepare-seconds")
            .map(|v| {
                integer(
                    v.to_str()
                        .ok_or_else(|| invalid("reference prep seconds"))?,
                )
            })
            .transpose()?
            .unwrap_or(total / 2);
        if prepare_seconds == 0 || prepare_seconds > total {
            return Err(invalid(
                "positive reference prepare time within task wall budget",
            ));
        }
        let retained_reference_set = match (
            values.get("--reference-set-root"),
            values.get("--reference-set-sha256"),
        ) {
            (None, None) => None,
            (Some(root), Some(_)) => {
                let root = PathBuf::from(root);
                if !root.is_absolute() {
                    return Err(invalid("absolute retained reference set root required"));
                }
                Some((root, pin(&values, "--reference-set-sha256")?.to_owned()))
            }
            _ => {
                return Err(invalid(
                    "retained reference set requires both root and manifest SHA",
                ))
            }
        };
        Some(SourceReviewArgs {
            drawing,
            pin: pin(&values, "--dwg-sha256")?.to_owned(),
            units,
            prepare_seconds,
            retained_reference_set,
        })
    } else {
        None
    };
    let build_args = if build {
        if !source_review && !switches.contains("--allow-isolated-draft") {
            return Err(Fault::new(
                ErrorCode::WriteNotAuthorized,
                "explicit isolated draft consent required",
            ));
        }
        let native = PathBuf::from(required(&values, "--native-cli")?);
        let native_pin = pin(&values, "--native-sha256")?.to_owned();
        let output = fresh_path(Path::new(required(&values, "--out")?))?;
        if cancel_file
            .as_ref()
            .is_some_and(|p| p == &output || p.starts_with(&output))
        {
            return Err(invalid("cancellation path must be separate from new draft"));
        }
        verify_native(&native, &native_pin)?;
        // The researched host rechecks this path against its canonical identity.
        // Keep ordinary Windows drive paths usable without accepting aliases.
        let native = if researched_grant {
            let actual =
                fs::canonicalize(&native).map_err(|_| invalid("native program unavailable"))?;
            if !same_canonical_path(&native, &actual) {
                return Err(invalid("canonical researched native program required"));
            }
            actual
        } else {
            native
        };
        Some(BuildArgs {
            native,
            native_pin,
            output,
        })
    } else {
        if switches.contains("--allow-isolated-draft")
            || ["--native-cli", "--native-sha256", "--out"]
                .iter()
                .any(|k| values.contains_key(*k))
        {
            return Err(invalid(
                "planning command cannot accept native output authority",
            ));
        }
        None
    };
    let research_enabled = switches.contains("--allow-public-research");
    if researched_grant
        && (!build
            || !research_enabled
            || !switches.contains("--allow-public-text")
            || !switches.contains("--allow-isolated-draft"))
    {
        return Err(invalid("explicit researched concept requires build, public text, public research and isolated draft consent"));
    }
    let has_tool = values.contains_key("--pdf-text-tool");
    let has_pin = values.contains_key("--pdf-text-tool-sha256");
    if research_enabled != values.contains_key("--research-root")
        || has_tool != has_pin
        || (has_tool && !research_enabled)
        || (research_enabled && !switches.contains("--allow-public-text"))
    {
        return Err(invalid(
            "explicit public research root and optional paired PDF tool pin required",
        ));
    }
    let research = if research_enabled {
        let supplied = PathBuf::from(required(&values, "--research-root")?);
        if !supplied.is_absolute() {
            return Err(invalid("dedicated empty canonical research root required"));
        }
        let root = fs::canonicalize(&supplied)
            .map_err(|_| invalid("dedicated empty canonical research root required"))?;
        if !same_canonical_path(&supplied, &root)
            || !fs::symlink_metadata(&supplied).is_ok_and(|m| m.is_dir())
            || !fs::read_dir(&root).is_ok_and(|mut it| it.next().is_none())
        {
            return Err(invalid("dedicated empty canonical research root required"));
        }
        if cancel_file
            .as_ref()
            .is_some_and(|p| p.starts_with(&root) || root.starts_with(p))
            || build_args
                .as_ref()
                .is_some_and(|b| b.output.starts_with(&root) || root.starts_with(&b.output))
        {
            return Err(invalid(
                "research root must be separate from output and cancellation path",
            ));
        }
        let pdf = if has_tool {
            let tool = PathBuf::from(required(&values, "--pdf-text-tool")?);
            if !tool.is_absolute() {
                return Err(invalid("absolute pinned PDF text tool required"));
            }
            Some((tool, pin(&values, "--pdf-text-tool-sha256")?.to_owned()))
        } else {
            None
        };
        Some(ResearchArgs { root, pdf })
    } else {
        None
    };
    let reuse_public_reference = if let Some(value) = values.get("--reuse-public-reference-run") {
        if !researched_grant || refinement || !research_enabled {
            return Err(invalid(
                "retained public reference only for a fresh authorized researched concept",
            ));
        }
        let supplied = PathBuf::from(value);
        if !supplied.is_absolute() {
            return Err(invalid("absolute prior public reference run required"));
        }
        let actual = fs::canonicalize(&supplied)
            .map_err(|_| invalid("prior public reference unavailable"))?;
        if !same_canonical_path(&supplied, &actual)
            || !fs::symlink_metadata(&supplied).is_ok_and(|m| m.is_dir())
        {
            return Err(invalid("canonical prior public reference run required"));
        }
        let overlaps = |other: &Path| actual.starts_with(other) || other.starts_with(&actual);
        if research.as_ref().is_some_and(|r| overlaps(&r.root))
            || build_args.as_ref().is_some_and(|b| overlaps(&b.output))
            || cancel_file.as_ref().is_some_and(|p| overlaps(p))
        {
            return Err(invalid(
                "retained source run must be separate from new outputs",
            ));
        }
        Some(actual)
    } else {
        None
    };
    let allow_public_image_vision = switches.contains("--allow-public-image-vision");
    let browser = match (
        values.contains_key("--public-browser-cli"),
        values.contains_key("--public-browser-sha256"),
    ) {
        (false, false) => None,
        (true, true) if allow_public_image_vision => Some((
            PathBuf::from(required(&values, "--public-browser-cli")?),
            pin(&values, "--public-browser-sha256")?.to_owned(),
        )),
        _ => {
            return Err(invalid(
                "public browser requires explicit vision grant and pinned executable",
            ))
        }
    };
    if allow_public_image_vision
        && (!research_enabled
            || !switches.contains("--allow-public-text")
            || !matches!(provider, CompatibleProvider::OpenCodeGo)
            || model != "deepseek-v4.1-flash")
    {
        return Err(invalid("public-image vision requires public text/research and the documented OpenCode Go deepseek-v4.1-flash route"));
    }
    let preview_grant = switches.contains("--allow-local-render");
    let preview_out = values
        .get("--preview-out")
        .map(|p| fresh_path(Path::new(p)))
        .transpose()?;
    if preview_grant != preview_out.is_some() || preview_grant && !build {
        return Err(invalid(
            "explicit paired build-only local preview authorization required",
        ));
    }
    if let Some(p) = &preview_out {
        let overlaps = |other: &Path| p.starts_with(other) || other.starts_with(p);
        if build_args.as_ref().is_some_and(|b| overlaps(&b.output))
            || research.as_ref().is_some_and(|r| overlaps(&r.root))
            || reuse_public_reference.as_ref().is_some_and(|r| overlaps(r))
            || cancel_file.as_ref().is_some_and(|c| overlaps(c))
        {
            return Err(invalid(
                "preview path must be separate from draft, research and cancellation",
            ));
        }
    }
    let local_image_grant = switches.contains("--allow-local-reference-image-vision");
    if local_image_grant != !local_reference_images.is_empty()
        || local_image_grant
            && (!build
                || (refinement && !image_split)
                || !switches.contains("--allow-public-text")
                || research_enabled
                || researched_grant
                || reuse_public_reference.is_some()
                || allow_public_image_vision
                || switches.contains("--allow-public-draft-review")
                || !(matches!(provider, CompatibleProvider::OpenCodeGo)
                    && model == "deepseek-v4.1-flash"
                    || crate::agent_provider::compatible::active_go_model(provider, &model)
                        .is_some_and(|m| m.vision())
                    || matches!(provider, CompatibleProvider::Local { .. })))
    {
        return Err(invalid("local reference image grant requires fresh isolated build, selected documented model, no public research/vision/reuse"));
    }
    let local_reference_comparison = match (
        values.get("--compare-local-reference-run"),
        values.contains_key("--compare-local-reference-sha256"),
    ) {
        (None, false) => None,
        (Some(path), true) if local_image_grant => {
            let path = PathBuf::from(path);
            if !path.is_absolute() {
                return Err(invalid("absolute prior comparison run required"));
            }
            let path = fs::canonicalize(path).map_err(|_| invalid("comparison run unavailable"))?;
            let overlaps = |other: &Path| other.starts_with(&path) || path.starts_with(other);
            if build_args.as_ref().is_some_and(|b| overlaps(&b.output))
                || preview_out.as_ref().is_some_and(|p| overlaps(p))
                || cancel_file.as_ref().is_some_and(|p| overlaps(p))
            {
                return Err(invalid(
                    "new draft, preview and cancel paths must be outside prior run",
                ));
            }
            Some((
                path,
                pin(&values, "--compare-local-reference-sha256")?.to_owned(),
            ))
        }
        _ => {
            return Err(invalid(
                "paired prior local image run comparison requires explicit local image grant",
            ))
        }
    };
    let allow_public_draft_review = switches.contains("--allow-public-draft-review");
    if allow_public_draft_review
        && (!build
            || refinement
            || !allow_public_image_vision
            || !preview_grant
            || !researched_grant)
    {
        return Err(invalid("draft visual review requires explicit public concept build, public image vision and fresh native preview"));
    }
    let refinement_draft = if refinement {
        if !switches.contains("--allow-public-component-controls")
            || !switches.contains("--allow-public-text")
            || research.is_some()
            || researched_grant
            || allow_public_image_vision
        {
            return Err(invalid("refine requires explicit public/synthetic component-control disclosure, public text, isolated output and no image/research route"));
        }
        let path = PathBuf::from(required(&values, "--draft")?);
        if !path.is_absolute() {
            return Err(invalid("absolute isolated draft required"));
        }
        let path = fs::canonicalize(&path).map_err(|_| invalid("source draft unavailable"))?;
        let overlaps = |other: &Path| path.starts_with(other) || other.starts_with(&path);
        if build_args.as_ref().is_some_and(|b| overlaps(&b.output))
            || preview_out.as_ref().is_some_and(|p| overlaps(p))
            || cancel_file.as_ref().is_some_and(|p| overlaps(p))
        {
            return Err(invalid("refinement outputs must be outside source draft"));
        }
        Some(path)
    } else {
        if switches.contains("--allow-public-component-controls") || values.contains_key("--draft")
        {
            return Err(invalid(
                "refinement-only local selection and disclosure grant",
            ));
        }
        None
    };
    for prev in previous_splits.iter().chain(&previous_profile_edits) {
        let overlaps = |other: &Path| prev.starts_with(other) || other.starts_with(prev);
        if build_args.as_ref().is_some_and(|b| overlaps(&b.output))
            || preview_out.as_ref().is_some_and(|p| overlaps(p))
            || cancel_file.as_ref().is_some_and(|p| overlaps(p))
        {
            return Err(invalid(
                "continuation outputs must be outside previous drafts",
            ));
        }
    }
    let allow_grouped_member_revision = switches.contains("--allow-grouped-member-revision");
    if allow_grouped_member_revision
        && (!split
            || !previous_profile_edits.is_empty()
            || switches.contains("--allow-facade-pattern")
            || switches.contains("--allow-material-groups")
            || switches.contains("--allow-storey-core-revision")
            || values.contains_key("--world-profile"))
    {
        return Err(invalid("grouped member revision requires a flat selected draft and explicit compatible native feature"));
    }
    let local_current_capture = match (
        values.get("--compare-current-capture"),
        values.contains_key("--compare-current-capture-sha256"),
    ) {
        (None, false) => None,
        (Some(p), true) if image_split && !previous_splits.is_empty() => {
            let p = PathBuf::from(p);
            if !p.is_absolute() {
                return Err(invalid("absolute current capture required"));
            }
            let path = fs::canonicalize(p).map_err(|_| invalid("current capture unavailable"))?;
            let overlaps = |other: &Path| other.starts_with(&path) || path.starts_with(other);
            if build_args.as_ref().is_some_and(|b| overlaps(&b.output))
                || preview_out.as_ref().is_some_and(|p| overlaps(p))
                || cancel_file.as_ref().is_some_and(|p| overlaps(p))
            {
                return Err(invalid("new outputs must be outside current capture"));
            }
            Some((
                path,
                pin(&values, "--compare-current-capture-sha256")?.to_owned(),
            ))
        }
        _ => {
            return Err(invalid(
                "paired current capture only for explicit successor image split",
            ))
        }
    };
    if image_split {
        let prior = local_reference_comparison.as_ref().ok_or_else(|| {
            invalid("same prior local image run comparison required for isolated image edit")
        })?;
        let selected = refinement_draft
            .as_ref()
            .ok_or_else(|| invalid("selected draft required"))?;
        if fs::canonicalize(prior.0.join("native")).ok().as_ref() != Some(selected)
            || !allow_grouped_member_revision
            || (previous_splits.is_empty() != local_current_capture.is_none())
            || !previous_profile_edits.is_empty()
        {
            return Err(invalid(
                "image split requires exact initial draft and a pinned current capture for successor edits",
            ));
        }
    }
    let allow_facade_pattern = switches.contains("--allow-facade-pattern");
    if allow_facade_pattern && !split {
        return Err(invalid(
            "facade-pattern compatibility declaration only for split",
        ));
    }
    let profile_flags = [
        "--world-profile",
        "--profile-attempt",
        "--seed-manifest-sha256",
    ];
    let profile_n = profile_flags
        .iter()
        .filter(|k| values.contains_key(**k))
        .count();
    let allow_storey_core_revision = switches.contains("--allow-storey-core-revision");
    let allow_material_groups = switches.contains("--allow-material-groups");
    if allow_material_groups
        && (!split || profile_n != 3 || allow_facade_pattern || allow_storey_core_revision)
    {
        return Err(invalid(
            "material group edit requires exclusive recovered profile scope",
        ));
    }
    if allow_storey_core_revision
        && (!split || allow_facade_pattern || (profile_n == 0 && !previous_splits.is_empty()))
    {
        return Err(invalid(
            "storey revision requires initial flat split or recovered profile scope",
        ));
    }
    if !previous_profile_edits.is_empty()
        && (!(allow_storey_core_revision || allow_material_groups) || profile_n != 3)
    {
        return Err(invalid(
            "post-profile edits require an admitted recovered profile edit mode",
        ));
    }
    let feedback_review = values.contains_key("--visual-feedback-review");
    let feedback_prepared = values.contains_key("--visual-feedback-prepared");
    let visual_feedback = if feedback_review || feedback_prepared {
        if !allow_material_groups || !feedback_review || !feedback_prepared {
            return Err(invalid(
                "paired visual feedback files only for selected material edit",
            ));
        }
        let verified_file = |key: &str| -> Result<PathBuf> {
            let supplied = PathBuf::from(required(&values, key)?);
            if !supplied.is_absolute() {
                return Err(invalid("absolute visual feedback receipt required"));
            }
            let actual = fs::canonicalize(&supplied)
                .map_err(|_| invalid("visual feedback receipt unavailable"))?;
            if !same_canonical_path(&supplied, &actual)
                || !fs::symlink_metadata(&supplied).is_ok_and(|m| m.is_file())
            {
                return Err(invalid("canonical visual feedback receipt required"));
            }
            Ok(actual)
        };
        Some((
            verified_file("--visual-feedback-review")?,
            verified_file("--visual-feedback-prepared")?,
        ))
    } else {
        None
    };
    let tapered_profile = if profile_n == 0 {
        None
    } else {
        if profile_n != 3
            || !split
            || !(allow_facade_pattern || allow_storey_core_revision || allow_material_groups)
        {
            return Err(invalid("recovered profile edit needs all three provenance arguments and explicit selected edit capability"));
        }
        let canonical = |key: &str| -> Result<PathBuf> {
            let supplied = PathBuf::from(required(&values, key)?);
            if !supplied.is_absolute() {
                return Err(invalid("absolute retained profile directory required"));
            }
            let actual = fs::canonicalize(&supplied)
                .map_err(|_| invalid("retained profile directory unavailable"))?;
            if !same_canonical_path(&supplied, &actual)
                || !fs::symlink_metadata(&supplied).is_ok_and(|m| m.is_dir())
            {
                return Err(invalid("canonical retained profile directory required"));
            }
            Ok(actual)
        };
        let attempt = canonical("--profile-attempt")?;
        let recovered = canonical("--world-profile")?;
        for path in [&attempt, &recovered] {
            let overlaps = |other: &Path| path.starts_with(other) || other.starts_with(path);
            if build_args.as_ref().is_some_and(|b| overlaps(&b.output))
                || preview_out.as_ref().is_some_and(|p| overlaps(p))
                || cancel_file.as_ref().is_some_and(|p| overlaps(p))
            {
                return Err(invalid(
                    "profile edit outputs must be outside retained profile directories",
                ));
            }
        }
        if attempt.starts_with(&recovered) || recovered.starts_with(&attempt) {
            return Err(invalid(
                "retained attempt and recovered profile must be separate directories",
            ));
        }
        Some(TaperedProfileArgs {
            attempt,
            recovered,
            manifest_sha: pin(&values, "--seed-manifest-sha256")?.to_owned(),
        })
    };
    Ok(Parsed {
        provider,
        model,
        expected_model,
        curl,
        curl_pin,
        timeout,
        task_time_budget_seconds,
        max_output_tokens,
        max_context_bytes,
        max_task_tokens,
        context_compaction_tokens,
        non_streaming: switches.contains("--non-streaming"),
        local_reference_images,
        local_reference_comparison,
        local_current_capture,
        allow_text: source_review || switches.contains("--allow-public-text"),
        allow_public_image_vision,
        allow_public_draft_review,
        browser,
        cancel_file,
        build: build_args,
        source_review: review_args,
        research,
        researched_grant,
        reuse_public_reference,
        preview_out,
        refinement_draft,
        split,
        allow_facade_pattern,
        allow_grouped_member_revision,
        allow_storey_core_revision,
        allow_material_groups,
        visual_feedback,
        tapered_profile,
        previous_splits,
        previous_profile_edits,
    })
}

/// Local sentinel cancellation is optional. The caller creates the named file;
/// this process never writes it. Any unexpected metadata error stops inference,
/// rather than silently ignoring a possible cancellation. Native execution
/// already in progress is not promised to be cancellable by this mechanism.
fn watch_cancel(
    path: PathBuf,
    token: CancelToken,
    done: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        if done.load(Ordering::Acquire) {
            return;
        }
        if !matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==ErrorKind::NotFound) {
            token.cancel();
            return;
        }
        thread::sleep(Duration::from_millis(25));
    })
}

pub fn run(args: &[OsString], raw: &[u8]) -> Result<Value> {
    run_controlled(args, raw, CancelToken::default(), None)
}
struct DualBudget {
    total: u64,
    output: Option<u64>,
    context: Option<usize>,
    wall_seconds: u64,
}
pub(crate) struct DualCadSource {
    pub drawing: PathBuf,
    pub pin: String,
    pub units: Option<String>,
    pub images: Vec<(PathBuf, String)>,
    pub context: Value,
    pub schedule_only: bool,
    pub reference_set: Option<(PathBuf, String)>,
    pub schedule_resume: Option<crate::source_schedule_resume::SourceScheduleResume>,
    pub registration_only: bool,
    pub floor_scope: Option<Value>,
    pub overview_cache: Option<(PathBuf, String)>,
    pub cache_receipt: Option<Value>,
}
fn run_controlled(
    args: &[OsString],
    raw: &[u8],
    token: CancelToken,
    budget: Option<DualBudget>,
) -> Result<Value> {
    run_controlled_with_cad(args, raw, token, budget, None)
}
fn run_controlled_with_cad(
    args: &[OsString],
    raw: &[u8],
    token: CancelToken,
    budget: Option<DualBudget>,
    mut cad: Option<&mut DualCadSource>,
) -> Result<Value> {
    let text = std::str::from_utf8(raw).map_err(|_| invalid("UTF-8 prompt required"))?;
    if raw.len() > MAX_INPUT
        || text.trim().is_empty()
        || text.encode_utf16().count() > 2048
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(invalid("bounded original prompt required"));
    }
    let p = parse(args)?;
    // No permission, no credential read. The selected-service constructor is
    // the only ambient env lookup; no key is ever passed on the command line.
    let mut config = if p.allow_text {
        CompatibleConfig::from_selected_env(p.provider, &p.model, p.timeout)?
    } else {
        CompatibleConfig::new(p.provider, &p.model, None, p.timeout)?
    };
    if let Some(exact) = p.expected_model.as_deref() {
        config = config.with_expected_model(exact)?;
    }
    if let Some(limit) = p.task_time_budget_seconds {
        config = config.with_task_time_budget_seconds(limit)?;
    }
    if let Some(limit) = p.max_output_tokens {
        config = config.with_max_output_tokens(limit)?;
    }
    if let Some(limit) = p.max_context_bytes {
        config = config.with_max_context_bytes(limit)?;
    }
    if let Some(limit) = p.max_task_tokens {
        config = config.with_max_task_tokens(limit)?;
    }
    if let Some(target) = p.context_compaction_tokens {
        config = config.with_context_compaction_tokens(target)?;
    }
    if p.non_streaming {
        config = config.with_non_streaming();
    }
    // This CLI only offers the exact public-image route whose official model
    // catalog was reviewed: OpenCode Go deepseek-v4.1-flash.
    let vision = if p.allow_public_image_vision {
        Some(DocumentedVisionCapability::review(
            &config,
            1,
            "https://opencode.ai/docs/console/api/models/",
            |provider, model, _| provider == "opencode-go" && model == "deepseek-v4.1-flash",
        )?)
    } else {
        None
    };
    if let Some(b) = budget {
        config = config
            .with_max_task_tokens(b.total)?
            .with_task_time_budget_seconds(b.wall_seconds)?
            .with_stop_after_unreported_usage();
        if let Some(output) = b.output {
            config = config.with_max_output_tokens(output.min(b.total))?;
        }
        if let Some(context) = b.context {
            config = config.with_max_context_bytes(context)?;
        }
    }
    let mut host = CompatibleHost::new(config, p.curl, p.curl_pin, p.allow_text, token.clone())?;
    if p.allow_grouped_member_revision {
        host.enable_grouped_member_revision();
    }
    if !p.local_reference_images.is_empty() {
        host.enable_local_reference_images(text, &p.local_reference_images)?;
        if let Some((run, pin)) = &p.local_reference_comparison {
            host.enable_local_reference_comparison(run, pin)?;
        }
        if let Some((capture, pin)) = &p.local_current_capture {
            host.enable_local_current_capture(capture, pin)?;
        }
    }
    if let Some(r) = p.research {
        host.enable_public_research_with_pdf(
            text,
            &r.root,
            r.pdf
                .as_ref()
                .map(|(tool, pin)| (tool.as_path(), pin.as_str())),
        )?;
    }
    if let Some(cap) = vision {
        host.enable_public_image_vision(cap)?;
        if let Some((exe, pin)) = p.browser {
            host.enable_public_browser_capture(exe, pin)?;
        }
    }
    if p.allow_public_draft_review {
        host.enable_public_draft_review()?;
    }
    if let Some(prior) = p.reuse_public_reference.as_ref() {
        host.enable_retained_public_reference(text, prior)?;
    }
    if let Some(c) = cad.as_ref().filter(|c| c.registration_only) {
        if crate::reference_runner::digest_file(&c.drawing, 8 * 1024 * 1024)? != c.pin {
            return Err(invalid(
                "local drawing changed before registration revision",
            ));
        }
        let scope = c
            .floor_scope
            .as_ref()
            .ok_or_else(|| invalid("retained registration scope absent"))?;
        return host.revise_floor_registration_once(text, scope, true);
    }
    let first_cad = cad.as_ref().is_some_and(|c| c.images.is_empty());
    let cached_initial = cad
        .as_ref()
        .is_some_and(|c| c.overview_cache.is_some() && !c.images.is_empty())
        && p.refinement_draft.is_none();
    if let Some(c) = cad.as_deref_mut().filter(|_| first_cad) {
        let b = p
            .build
            .as_ref()
            .ok_or_else(|| invalid("CAD professional native draft required"))?;
        let source_root = b
            .output
            .parent()
            .ok_or_else(|| invalid("CAD source root"))?
            .join("cad-source");
        if let Some((root, pin)) = &c.reference_set {
            host.enable_local_dwg_reference_set(root, pin, &c.pin, &b.native_pin)?;
        }
        if c.schedule_only {
            if let Some(resume) = c.schedule_resume.take() {
                return Ok(host.run_local_dwg_level_schedule_continued(
                    text,
                    &c.drawing,
                    &c.pin,
                    c.units.as_deref(),
                    &b.native,
                    &b.native_pin,
                    &source_root,
                    resume,
                ));
            }
            host.enable_prepare_dwg_reference_set(300)?;
            return Ok(host.run_local_dwg_level_schedule(
                text,
                &c.drawing,
                &c.pin,
                c.units.as_deref(),
                &b.native,
                &b.native_pin,
                &source_root,
                true,
                true,
            ));
        }
        let (context, images) = host.prepare_local_dwg_architecture(
            text,
            &c.drawing,
            &c.pin,
            c.units.as_deref(),
            &b.native,
            &b.native_pin,
            &source_root,
            true,
            true,
            true,
        )?;
        c.context = context;
        c.images = images;
    } else if let Some(c) = cad.as_deref_mut().filter(|_| cached_initial) {
        let b = p
            .build
            .as_ref()
            .ok_or_else(|| invalid("cached floor native draft required"))?;
        let root = b
            .output
            .parent()
            .ok_or_else(|| invalid("cached CAD root"))?
            .join("cad-source");
        let (path, pin) = c
            .overview_cache
            .as_ref()
            .ok_or_else(|| invalid("cached CAD overview absent"))?;
        if let Some((root, pin)) = &c.reference_set {
            host.enable_local_dwg_reference_set(root, pin, &c.pin, &b.native_pin)?;
        }
        c.cache_receipt = Some(host.bind_cached_dwg_architecture(
            text,
            &c.drawing,
            &c.pin,
            c.units.as_deref(),
            &b.native,
            &b.native_pin,
            &root,
            c.context.clone(),
            &c.images,
            path,
            pin,
        )?);
    } else if let Some(c) = cad.as_deref() {
        host.bind_dual_cad_context(c.context.clone())?;
    }
    if let Some(scope) = cad.as_ref().and_then(|c| c.floor_scope.as_ref()) {
        if p.refinement_draft.is_none() {
            host.enable_floor_stage_context(scope.clone())?;
        }
    }
    if let (Some(s), Some(b)) = (&p.source_review, &p.build) {
        if let Some((root, pin)) = &s.retained_reference_set {
            host.enable_local_dwg_reference_set(root, pin, &s.pin, &b.native_pin)?;
        }
    }
    // A cancellation created during evidence-root binding must be observed
    // synchronously before the watcher can race a provider boundary.
    if p.cancel_file.as_ref().is_some_and(|path|!matches!(fs::symlink_metadata(path),Err(e) if e.kind()==std::io::ErrorKind::NotFound)){token.cancel();}
    let done = Arc::new(AtomicBool::new(false));
    let watcher = p
        .cancel_file
        .as_ref()
        .cloned()
        .map(|path| watch_cancel(path, token.clone(), done.clone()));
    let mut result = match &p.build {
        Some(b) if p.source_review.is_some() => {
            let s = p.source_review.as_ref().expect("source review options");
            host.run_local_dwg_reference_review(
                text,
                &s.drawing,
                &s.pin,
                s.units.as_deref(),
                &b.native,
                &b.native_pin,
                &b.output,
                true,
                true,
                s.prepare_seconds,
            )
        }
        Some(b) if p.allow_material_groups => {
            let profile = p.tapered_profile.as_ref().unwrap();
            host.run_profile_material_groups_with_feedback(
                text,
                p.refinement_draft.as_ref().unwrap(),
                &p.previous_splits,
                &profile.attempt,
                &profile.recovered,
                &profile.manifest_sha,
                &p.previous_profile_edits,
                &b.native,
                &b.native_pin,
                &b.output,
                true,
                p.visual_feedback
                    .as_ref()
                    .map(|(review, prepared)| (review.as_path(), prepared.as_path())),
            )
        }
        Some(b) if p.allow_storey_core_revision && p.tapered_profile.is_some() => {
            let profile = p.tapered_profile.as_ref().unwrap();
            host.run_profile_storey_revision(
                text,
                p.refinement_draft.as_ref().unwrap(),
                &p.previous_splits,
                &profile.attempt,
                &profile.recovered,
                &profile.manifest_sha,
                &p.previous_profile_edits,
                &b.native,
                &b.native_pin,
                &b.output,
                true,
            )
        }
        Some(b) if p.allow_storey_core_revision => host.run_storey_core_revision(
            text,
            p.refinement_draft.as_ref().unwrap(),
            &b.native,
            &b.native_pin,
            &b.output,
            true,
        ),
        Some(b) if p.tapered_profile.is_some() => {
            let profile = p.tapered_profile.as_ref().unwrap();
            host.run_tapered_facade_pattern_chain(
                text,
                p.refinement_draft.as_ref().unwrap(),
                &p.previous_splits,
                &profile.attempt,
                &profile.recovered,
                &profile.manifest_sha,
                &b.native,
                &b.native_pin,
                &b.output,
                true,
            )
        }
        Some(b) if p.split && p.allow_facade_pattern => host.run_component_facade_pattern_chain(
            text,
            p.refinement_draft.as_ref().unwrap(),
            &p.previous_splits,
            &b.native,
            &b.native_pin,
            &b.output,
            true,
        ),
        Some(b) if p.split => host.run_component_split_chain(
            text,
            p.refinement_draft.as_ref().unwrap(),
            &p.previous_splits,
            &b.native,
            &b.native_pin,
            &b.output,
            true,
        ),
        Some(b) if p.refinement_draft.is_some() => host.run_component_refinement(
            text,
            p.refinement_draft.as_ref().unwrap(),
            &b.native,
            &b.native_pin,
            &b.output,
            true,
        ),
        Some(b) if p.researched_grant => {
            host.run_researched_isolated(text, &b.native, &b.native_pin, &b.output)
        }
        Some(b) => host.run_isolated(text, &b.native, &b.native_pin, &b.output),
        None => host.run(text),
    };
    if let Some(c) = cad.as_deref() {
        if first_cad || cached_initial {
            host.recheck_dual_cad_source()?;
        }
        result["cad_source_observation"] = c.context.clone();
        result["local_query_images"] =
            serde_json::json!(host.validated_dwg_visuals(&result, &c.pin));
        if cached_initial {
            result["cad_source_cache"] = c.cache_receipt.clone().unwrap_or(Value::Null);
        }
    }
    // Keep cancellation watcher active through optional actual preview comparison.
    if let (Some(b), Some(out)) = (&p.build, &p.preview_out) {
        let cancelled = token.is_cancelled() || p.cancel_file.as_ref().is_some_and(|path| !matches!(fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound));
        let value = if p.refinement_draft.is_some() {
            preview::after_refinement(&result, &b.output, &b.native, &b.native_pin, out, cancelled)
        } else {
            preview::after_build(&result, &b.output, &b.native, &b.native_pin, out, cancelled)
        };
        result["native_preview"] = value;
        if p.allow_public_draft_review {
            host.review_public_generated_preview(&mut result, &out.join("preview.png"));
        }
    }
    done.store(true, Ordering::Release);
    if let Some(w) = watcher {
        let _ = w.join();
    }
    Ok(result)
}

pub fn cold_review(args: &[OsString]) -> Result<Value> {
    let mut values = BTreeMap::<String, OsString>::new();
    let mut modes = BTreeSet::<String>::new();
    let mut previous = Vec::new();
    let mut previous_facades = Vec::new();
    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        let a = arg
            .to_str()
            .ok_or_else(|| invalid("cold review arguments"))?;
        match a{
            "--previous-split"=>{
                let p=PathBuf::from(it.next().ok_or_else(||invalid("previous split directory required"))?);
                if !p.is_absolute()||previous.len()>=crate::reference_runner::component_split::MAX_COMPONENT_PREDECESSORS{return Err(invalid("bounded ordered split chain required"));}
                previous.push(fs::canonicalize(&p).map_err(|_|invalid("previous split directory unavailable"))?);
            }
            "--previous-facade"=>{
                let p=PathBuf::from(it.next().ok_or_else(||invalid("previous facade directory required"))?);
                if !p.is_absolute()||previous_facades.len()>=8{return Err(invalid("bounded ordered facade chain required"));}
                previous_facades.push(fs::canonicalize(&p).map_err(|_|invalid("previous facade directory unavailable"))?);
            }
            "--prepare-only"|"--allow-public-draft-review"=>{if !modes.insert(a.into()){return Err(invalid("duplicate cold review mode"));}}
            "--run"|"--capture"|"--recovered-draft"|"--curl"|"--curl-sha256"|"--expected-model"|"--world-profile"|"--profile-attempt"|"--seed-manifest-sha256"=>{
                let v=it.next().ok_or_else(||invalid("cold review argument value"))?;
                if values.insert(a.into(),v.clone()).is_some(){return Err(invalid("duplicate cold review argument"));}
            }
            _=>return Err(invalid("agent-compatible-review --run ABS --capture ABS --curl ABS --curl-sha256 SHA [--expected-model ID] [--recovered-draft ABS] [--previous-split ABS ...] [--world-profile ABS --profile-attempt ABS --seed-manifest-sha256 SHA [--previous-facade ABS ...]] [--prepare-only|--allow-public-draft-review]"))
        }
    }
    if modes.len() != 1 {
        return Err(invalid(
            "explicit prepare-only or public draft image review consent required",
        ));
    }
    let execute = modes.contains("--allow-public-draft-review");
    let directory = |key: &str| -> Result<PathBuf> {
        let p = PathBuf::from(required(&values, key)?);
        if !p.is_absolute() {
            return Err(invalid(
                "absolute prior run and capture directories required",
            ));
        }
        fs::canonicalize(&p).map_err(|_| invalid("prior run or capture directory unavailable"))
    };
    let run = directory("--run")?;
    let capture = directory("--capture")?;
    let recovered = if values.contains_key("--recovered-draft") {
        Some(directory("--recovered-draft")?)
    } else {
        None
    };
    let mut config = if execute {
        CompatibleConfig::from_selected_env(
            CompatibleProvider::OpenCodeGo,
            "deepseek-v4.1-flash",
            300,
        )?
    } else {
        CompatibleConfig::new(
            CompatibleProvider::OpenCodeGo,
            "deepseek-v4.1-flash",
            None,
            300,
        )?
    };
    if let Some(model) = values.get("--expected-model").and_then(|s| s.to_str()) {
        config = config.with_expected_model(model)?;
    }
    let mut host = CompatibleHost::new(
        config,
        PathBuf::from(required(&values, "--curl")?),
        pin(&values, "--curl-sha256")?.into(),
        execute,
        CancelToken::default(),
    )?;
    let profile_fields = [
        "--world-profile",
        "--profile-attempt",
        "--seed-manifest-sha256",
    ]
    .iter()
    .filter(|k| values.contains_key(**k))
    .count();
    if profile_fields == 3 {
        return host.review_retained_public_world_profile_chain(
            &run,
            &capture,
            &previous,
            recovered.as_deref(),
            &directory("--profile-attempt")?,
            &directory("--world-profile")?,
            pin(&values, "--seed-manifest-sha256")?,
            &previous_facades,
            execute,
        );
    }
    if profile_fields != 0 || !previous_facades.is_empty() {
        return Err(invalid(
            "world-profile review requires successor, original seed attempt and manifest SHA",
        ));
    }
    host.review_retained_public_draft_with_recovery(
        &run,
        &capture,
        &previous,
        recovered.as_deref(),
        execute,
    )
}
