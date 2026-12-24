//! Dedicated owner-local catalog entry points. Do not register these tools in
//! the ordinary model-facing MCP or let JSON-RPC select host paths.
use serde_json::{json, Value};
use std::{ffi::OsString, io, path::Path};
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
pub(super) fn matches(args: &[OsString]) -> bool {
    args.first().and_then(|s| s.to_str()).is_some_and(|cmd| {
        [MCP, SUMMARY, PARAMETER, RELATIONSHIP, APPLICATION, NATIVE].contains(&cmd)
    })
}
fn usage() -> Fault {
    Fault::new(ErrorCode::InvalidIntent,"explicit local catalog command --host-manifest ABS --host-manifest-sha256 SHA; detail requires exact --card-id ID and --role ROLE --parameter KEY or --from-role ROLE --to-role ROLE --kind KIND; native inspection requires --card-id ID")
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
        _ => Err(usage()),
    }
}
/// On the dedicated MCP command, stdout is NDJSON protocol only (startup
/// errors on stderr). All other commands return exactly one JSON response on
/// stdout, including structured errors. No command takes path data on stdin.
pub(super) fn run(args: &[OsString]) -> i32 {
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
