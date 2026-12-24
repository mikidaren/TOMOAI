//! Dedicated owner-local catalog entry points. Do not register these tools in
//! the ordinary model-facing MCP or let JSON-RPC select host paths.
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};
use tomoai_core::{
    construction_knowledge::catalog::local_host,
    types::{ErrorCode, Fault, Result},
};

const MCP: &str = "construction-knowledge-catalog-mcp";
const SUMMARY: &str = "construction-knowledge-catalog-summary-local";
const PARAMETER: &str = "construction-knowledge-catalog-parameter-local";
const RELATIONSHIP: &str = "construction-knowledge-catalog-relationship-local";
const APPLICATION: &str = "construction-knowledge-catalog-application-local";
const NATIVE: &str = "construction-knowledge-catalog-native-inspect-local";
const CREATE: &str = "construction-knowledge-catalog-create-manifest-local";
const HELP: &str = "construction-knowledge-catalog-help-local";
const TAGS: &str = "construction-knowledge-catalog-tags-local";
const LOCATE: &str = "construction-knowledge-catalog-model-locate-local";
const BIND: &str = "construction-knowledge-catalog-model-bind-local";
const ALIAS_SEARCH: &str = "construction-knowledge-catalog-alias-search-local";
pub(super) fn matches(args: &[OsString]) -> bool {
    args.first().and_then(|s| s.to_str()).is_some_and(|cmd| {
        [
            MCP,
            SUMMARY,
            PARAMETER,
            RELATIONSHIP,
            APPLICATION,
            NATIVE,
            ALIAS_SEARCH,
            TAGS,
            HELP,
            CREATE,
            LOCATE,
            BIND,
        ]
        .contains(&cmd)
    })
}
fn usage() -> Fault {
    Fault::new(ErrorCode::InvalidIntent,"explicit local catalog command --host-manifest ABS --host-manifest-sha256 SHA; detail requires exact --card-id ID and --role ROLE --parameter KEY or --from-role ROLE --to-role ROLE --kind KIND; native inspection requires --card-id ID; alias search requires --alias-hints ABS --alias-hints-sha256 SHA --limit N --tag TERM [--tag TERM ...]; exact tags --limit N --tag TERM [--tag TERM ...]; model locate/bind --card-id ID requires host-selected manifest/asset")
}
fn is_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn common(args: &[OsString]) -> Result<(&Path, &str)> {
    if args.len() < 5 || args[1] != "--host-manifest" || args[3] != "--host-manifest-sha256" {
        return Err(usage());
    }
    let path = Path::new(&args[2]);
    let pin = args[4].to_str().filter(|p| is_sha(p)).ok_or_else(usage)?;
    if !path.is_absolute() {
        return Err(usage());
    }
    Ok((path, pin))
}
fn text<'a>(args: &'a [OsString], i: usize, flag: &str) -> Result<&'a str> {
    if args.get(i).is_none_or(|s| s != flag) {
        return Err(usage());
    }
    args.get(i + 1)
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        .ok_or_else(usage)
}
fn local_picker_path(args: &[OsString], i: usize) -> Result<PathBuf> {
    let p = PathBuf::from(args.get(i).ok_or_else(usage)?.as_os_str());
    if !p.is_absolute() || p.to_str().is_none() {
        return Err(usage());
    }
    Ok(p)
}
fn create_manifest(args: &[OsString]) -> Result<Value> {
    use local_host::manifest_builder::{
        prepare_manifest_from_local_selection, SelectedCatalogFiles, SelectedModelFiles,
        VisibleSelection,
    };
    if args.len() > 34000 || args.get(1).is_none_or(|s| s != "--out") {
        return Err(usage());
    }
    let out = local_picker_path(args, 2)?;
    let mut i = 3;
    let at = |i: usize, flag: &str| args.get(i).is_some_and(|s| s == flag);
    let mut batch_paths = Vec::new();
    while at(i, "--batch") {
        if batch_paths.len() >= 256 {
            return Err(usage());
        }
        batch_paths.push(local_picker_path(args, i + 1)?);
        i += 2;
    }
    if batch_paths.is_empty() {
        return Err(usage());
    }
    let visible = if at(i, "--visible-all-selected-volumes") {
        i += 1;
        VisibleSelection::AllSelectedVolumesExplicitly
    } else {
        let mut ids = Vec::new();
        while at(i, "--visible-card") {
            if ids.len() >= 4096 {
                return Err(usage());
            }
            ids.push(text(args, i, "--visible-card")?.to_owned());
            i += 2;
        }
        if ids.is_empty() {
            return Err(usage());
        }
        VisibleSelection::OnlyIds(ids)
    };
    let mut detail_ids = Vec::new();
    while at(i, "--detail-card") {
        if detail_ids.len() >= 64 {
            return Err(usage());
        }
        detail_ids.push(text(args, i, "--detail-card")?.to_owned());
        i += 2;
    }
    let mut model_choices = Vec::new();
    while at(i, "--model-manifest") {
        if model_choices.len() >= 4096 {
            return Err(usage());
        }
        let card_id = text(args, i, "--model-manifest")?.to_owned();
        let manifest_path = local_picker_path(args, i + 2)?;
        i += 3;
        let asset_path = if at(i, "--model-asset") {
            if text(args, i, "--model-asset")? != card_id.as_str() {
                return Err(usage());
            }
            let p = local_picker_path(args, i + 2)?;
            i += 3;
            Some(p)
        } else {
            None
        };
        model_choices.push(SelectedModelFiles {
            card_id,
            manifest_path,
            asset_path,
        });
    }
    if i != args.len() {
        return Err(usage());
    }
    prepare_manifest_from_local_selection(&SelectedCatalogFiles {
        batch_paths,
        visible,
        detail_ids,
        model_choices,
    })?
    .publish_new(&out)
}
fn json_result(args: &[OsString]) -> Result<Value> {
    let (path, pin) = common(args)?;
    match args[0].to_str() {
        Some(SUMMARY) if args.len() == 5 => local_host::migration_summary_local(path, pin),
        Some(PARAMETER) if args.len() == 11 => local_host::review_parameter_local(
            path,
            pin,
            text(args, 5, "--card-id")?,
            text(args, 7, "--role")?,
            text(args, 9, "--parameter")?,
        ),
        Some(RELATIONSHIP) if args.len() == 13 => local_host::review_relationship_local(
            path,
            pin,
            text(args, 5, "--card-id")?,
            text(args, 7, "--from-role")?,
            text(args, 9, "--to-role")?,
            text(args, 11, "--kind")?,
        ),
        Some(APPLICATION) if args.len() == 7 => {
            local_host::review_application_local(path, pin, text(args, 5, "--card-id")?)
        }
        Some(NATIVE) if args.len() == 7 => {
            local_host::inspect_selected_native_local(path, pin, text(args, 5, "--card-id")?)
        }
        Some(TAGS) if (9..=23).contains(&args.len()) && args.len() % 2 == 1 => {
            let n = text(args, 5, "--limit")?;
            let limit = n
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| n.parse::<usize>().ok())
                .flatten()
                .filter(|n| (1..=32).contains(n))
                .ok_or_else(usage)?;
            let tags = (7..args.len())
                .step_by(2)
                .map(|i| text(args, i, "--tag").map(str::to_owned))
                .collect::<Result<Vec<_>>>()?;
            local_host::search_exact_tags_local(path, pin, &tags, limit)
        }
        Some(LOCATE) if args.len() == 7 => {
            local_host::locate_model_local(path, pin, text(args, 5, "--card-id")?)
        }
        Some(BIND) if args.len() == 7 => {
            local_host::bind_model_local(path, pin, text(args, 5, "--card-id")?)
        }
        Some(ALIAS_SEARCH) if (13..=27).contains(&args.len()) && args.len() % 2 == 1 => {
            if args[5] != "--alias-hints" {
                return Err(usage());
            }
            let aliases = Path::new(&args[6]);
            let alias_pin = text(args, 7, "--alias-hints-sha256")?;
            if !aliases.is_absolute() || !is_sha(alias_pin) {
                return Err(usage());
            }
            let n = text(args, 9, "--limit")?;
            let limit = n
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| n.parse::<usize>().ok())
                .flatten()
                .filter(|n| (1..=32).contains(n))
                .ok_or_else(usage)?;
            let tags = (11..args.len())
                .step_by(2)
                .map(|i| text(args, i, "--tag").map(str::to_owned))
                .collect::<Result<Vec<_>>>()?;
            local_host::search_aliases_local(path, pin, aliases, alias_pin, &tags, limit)
        }
        _ => Err(usage()),
    }
}
/// On the dedicated MCP command, stdout is NDJSON protocol only (startup
/// errors on stderr). All other commands return exactly one JSON response on
/// stdout, including structured errors. No command takes path data on stdin.
pub(super) fn run(args: &[OsString]) -> i32 {
    if args.first().and_then(|s| s.to_str()) == Some(CREATE) {
        return match create_manifest(args) {
            Ok(v) => super::emit(&v, 0),
            Err(e) => super::emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        };
    }
    if args.first().and_then(|s| s.to_str()) == Some(HELP) {
        if args.len() != 1 {
            return super::emit(
                &json!({"ok":false,"code":"invalid_intent","message":"local catalog help takes no arguments"}),
                2,
            );
        }
        return super::emit(
            &json!({"schema":"tomoai.construction-local-cli-help/1","state":"local_help_only","common":"--host-manifest ABS --host-manifest-sha256 SHA","steps":[{"command":CREATE,"arguments":"--out NEW.json --batch ABS.jsonl [--batch ABS.jsonl ...] (--visible-all-selected-volumes | --visible-card ID [--visible-card ID ...]) [--detail-card ID ...] [--model-manifest ID ABS.json [--model-asset ID ABS.3dm] ...]","purpose":"显式本机选档，自动生成SHA；不外发、不覆盖"}, {"command":TAGS,"arguments":"--limit 8 --tag TERM","purpose":"本机精确标签候选，未选卡"},{"command":PARAMETER,"arguments":"--card-id ID --role ROLE --parameter KEY","purpose":"另行确认所选卡的原声明"},{"command":LOCATE,"arguments":"--card-id ID","purpose":"独立选择模型清单，仅定位"},{"command":BIND,"arguments":"--card-id ID","purpose":"独立选择实际3DM及sha256，非几何导入"},{"command":NATIVE,"arguments":"--card-id ID","purpose":"另选固定原生验证程序，仅只读诊断"},{"command":ALIAS_SEARCH,"arguments":"--alias-hints ABS --alias-hints-sha256 SHA --limit 8 --tag TERM","purpose":"可选人工同义提示，非翻译"}],"rights_status":"unknown_local_review_only","model_egress_authorized":false,"execution_authorized":false,"public_redistribution_authorized":false}),
            0,
        );
    }

    if args.first().and_then(|s| s.to_str()) == Some(MCP) {
        let result = (|| {
            if args.len() != 5 {
                return Err(usage());
            }
            let (path, pin) = common(args)?;
            local_host::serve_stdio(path, pin, io::stdin().lock(), io::stdout().lock())
        })();
        return match result {
            Ok(0) => 0,
            Ok(code) => {
                eprintln!("Local catalog stdio framing refused; no replay.");
                code
            }
            Err(e) => {
                eprintln!("{}", json!({"ok":false,"code":e.code,"message":e.message}));
                2
            }
        };
    }
    match json_result(args) {
        Ok(v) => super::emit(&v, 0),
        Err(e) => super::emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
    }
}
