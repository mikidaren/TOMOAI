use tomoai_core::agent_compatible_cli;
mod cad2bim_cli;
mod dxf_case_agent_cli;
mod knowledge_catalog_cli;
mod knowledge_import_cli;
mod professional_dwg_batch_cli;
mod professional_dwg_cli;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use tomoai_core::{
    cad_diagnostic::assess_cad_diagnostic,
    delivery_request::{bad_delivery_request, run_delivery_request},
    osm_inventory::inventory_osm,
    request::{
        bad_goal_request, bad_model_review_request, bad_move_request, bad_opening_request,
        bad_request, bad_workflow_request, run_goal_request, run_model_review_request,
        run_move_request, run_opening_request, run_request, run_workflow_request, strict_json,
        MAX_INPUT_BYTES,
    },
    source_receipt::{parse_source_receipt, verify_supplied_bytes},
    types::{ErrorCode, Fault},
};
fn read_input(limit: usize) -> std::result::Result<Vec<u8>, Fault> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "无法读取stdin"))?;
    if bytes.len() > limit {
        return Err(Fault::new(ErrorCode::LimitExceeded, "stdin超过字节预算"));
    }
    Ok(bytes)
}
fn emit<T: Serialize>(value: &T, code: i32) -> i32 {
    let mut out = io::stdout().lock();
    if serde_json::to_writer(&mut out, value).is_err() || writeln!(out).is_err() {
        1
    } else {
        code
    }
}
fn json_mode<T: Serialize>(run: impl FnOnce(Value) -> (T, i32), bad: impl FnOnce() -> T) -> i32 {
    let parsed = read_input(MAX_INPUT_BYTES)
        .ok()
        .and_then(|v| strict_json(&v).ok());
    let (value, code) = match parsed {
        Some(v) => run(v),
        None => (bad(), 2),
    };
    emit(&value, code)
}
fn raw_mode<T: Serialize>(
    limit: usize,
    run: impl FnOnce(&[u8]) -> tomoai_core::types::Result<T>,
) -> i32 {
    match read_input(limit).and_then(|v| run(&v)) {
        Ok(v) => emit(&v, 0),
        Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
    }
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().and_then(|s| s.to_str()) == Some("local-pdf-pages") {
        let result = (|| -> tomoai_core::types::Result<Value> {
            let bad = || {
                Fault::new(
                    ErrorCode::InvalidIntent,
                    "local-pdf-pages PDF_ABS SHA PDFINFO_ABS SHA",
                )
            };
            if args.len() != 5 {
                return Err(bad());
            }
            let v = |i: usize| args[i].to_str().ok_or_else(bad);
            let count = tomoai_core::local_pdf_drawing::inspect_pdf_page_count(
                std::path::Path::new(&args[1]),
                v(2)?,
                std::path::Path::new(&args[3]),
                v(4)?,
            )?;
            Ok(
                json!({"schema":"tomoai.local-pdf-page-count/1","source_sha256":v(2)?,"page_count":count,"provider_calls":0}),
            )
        })();
        std::process::exit(match result {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("local-pdf-render") {
        let result = (|| -> tomoai_core::types::Result<Value> {
            let bad = || {
                Fault::new(
                    ErrorCode::InvalidIntent,
                    "local-pdf-render PDF_ABS SHA PAGE PDFTOCAIRO_ABS SHA OUT_PNG_ABS",
                )
            };
            if args.len() != 7 {
                return Err(bad());
            }
            let v = |i: usize| args[i].to_str().ok_or_else(bad);
            tomoai_core::local_pdf_drawing::render_page(
                std::path::Path::new(&args[1]),
                v(2)?,
                v(3)?.parse().map_err(|_| bad())?,
                std::path::Path::new(&args[4]),
                v(5)?,
                std::path::Path::new(&args[6]),
            )
        })();
        std::process::exit(match result {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if matches!(
        args.first().and_then(|s| s.to_str()),
        Some("local-pdf-drawing" | "local-pdf-drawing-mcp")
    ) {
        let usage = "local-pdf-drawing PDF_ABS SHA PAGE PDFTOCAIRO_ABS SHA PDFTOTEXT_ABS SHA [SCALE_DENOMINATOR LINE_ID ...]";
        let result = (|| -> tomoai_core::types::Result<Value> {
            let bad = || Fault::new(ErrorCode::InvalidIntent, usage);
            if args.len() < 8 {
                return Err(bad());
            }
            let v = |i: usize| args[i].to_str().ok_or_else(bad);
            let page = v(3)?.parse::<u32>().map_err(|_| bad())?;
            let reviewed = tomoai_core::local_pdf_drawing::review_page(
                std::path::Path::new(&args[1]),
                v(2)?,
                page,
                std::path::Path::new(&args[4]),
                v(5)?,
                std::path::Path::new(&args[6]),
                v(7)?,
            )?;
            if args[0] == "local-pdf-drawing-mcp" {
                if args.len() != 8 {
                    return Err(bad());
                }
                std::process::exit(
                    tomoai_core::mcp::serve_local_pdf(
                        reviewed,
                        io::stdin().lock(),
                        io::stdout().lock(),
                    )
                    .unwrap_or(1),
                );
            }
            if args.len() == 8 {
                return serde_json::to_value(reviewed).map_err(|_| bad());
            }
            let scale = v(8)?.parse::<u32>().map_err(|_| bad())?;
            let ids = (9..args.len())
                .map(|i| v(i)?.parse::<usize>().map_err(|_| bad()))
                .collect::<tomoai_core::types::Result<Vec<_>>>()?;
            tomoai_core::local_pdf_drawing::prepare_lines(&reviewed, &ids, scale)
        })();
        std::process::exit(match result {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("cad2bim") {
        std::process::exit(match cad2bim_cli::run(&args[1..]) {
            Ok((result, code)) => emit(&result, code),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-dxf-case") {
        if args.len() == 2 && args[1] == "--help" {
            std::process::exit(emit(&dxf_case_agent_cli::help(), 0));
        }
        let action = args.get(1).and_then(|s| s.to_str()).unwrap_or("");
        std::process::exit(raw_mode(MAX_INPUT_BYTES, |raw| {
            if args.len() != 2 {
                return Err(Fault::new(
                    ErrorCode::InvalidIntent,
                    "one headless DXF case action required",
                ));
            }
            let value = strict_json(raw).map_err(|_| {
                Fault::new(ErrorCode::InvalidIntent, "invalid headless DXF case JSON")
            })?;
            dxf_case_agent_cli::run(action, value)
        }));
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-professional-dwg") {
        if args.len() == 2 && args[1] == "--help" {
            std::process::exit(emit(&professional_dwg_cli::help(), 0));
        }
        let action = args.get(1).and_then(|s| s.to_str()).unwrap_or("");
        if action == "batch" && args.len() == 3 && args[2] == "--help" {
            std::process::exit(emit(&professional_dwg_batch_cli::help(), 0));
        }
        std::process::exit(raw_mode(MAX_INPUT_BYTES, |raw| {
            if args.len() != 2 {
                return Err(Fault::new(
                    ErrorCode::InvalidIntent,
                    "one headless Professional DWG action required",
                ));
            }
            let value = strict_json(raw).map_err(|_| {
                Fault::new(
                    ErrorCode::InvalidIntent,
                    "invalid headless Professional DWG JSON",
                )
            })?;
            if action == "batch" {
                professional_dwg_batch_cli::run(value)
            } else if action == "prepare-cases" {
                professional_dwg_batch_cli::prepare_cases(value)
            } else {
                professional_dwg_cli::run(action, value)
            }
        }));
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-compatible-dual-build") {
        if args.len() == 2 && args[1] == "--help" {
            std::process::exit(emit(&agent_compatible_cli::dual_help(), 0));
        }
        std::process::exit(raw_mode(agent_compatible_cli::MAX_INPUT, |raw| {
            agent_compatible_cli::run_dual(&args, raw)
        }));
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-compatible-review") {
        if args.len() == 2 && args[1] == "--help" {
            std::process::exit(emit(
                &json!({"usage":"agent-compatible-review --run ABS --capture ABS [--recovered-draft ABS] --curl ABS --curl-sha256 SHA [--expected-model ID] [--previous-split ABS ...] [--world-profile ABS --profile-attempt ABS --seed-manifest-sha256 SHA [--previous-facade ABS ...]] --prepare-only OR --allow-public-draft-review","provider":"opencode-go","model":"deepseek-v4.1-flash","scope":"existing isolated generated public concept; advisory only, no project writes or automatic retry"}),
                0,
            ));
        }
        std::process::exit(match agent_compatible_cli::cold_review(&args) {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if knowledge_catalog_cli::matches(&args) {
        std::process::exit(knowledge_catalog_cli::run(&args));
    }

    if matches!(
        args.first().and_then(|s| s.to_str()),
        Some(
            "agent-compatible-plan"
                | "agent-compatible-build"
                | "agent-compatible-refine"
                | "agent-compatible-split"
                | "agent-compatible-source-review"
        )
    ) {
        if args.len() == 2 && args[1] == "--help" {
            std::process::exit(emit(
                &agent_compatible_cli::help(args[0].to_str().unwrap()),
                0,
            ));
        }
        std::process::exit(raw_mode(agent_compatible_cli::MAX_INPUT, |raw| {
            agent_compatible_cli::run(&args, raw)
        }));
    }

    if args.first().and_then(|s| s.to_str()) == Some("prepare-parametric-building") {
        let c = if args.len() == 1 {
            raw_mode(
                tomoai_core::parametric_building::MAX_INPUT,
                tomoai_core::parametric_building::prepare,
            )
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-parametric-building; recipe via stdin; planning only"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if matches!(
        args.first().and_then(|s| s.to_str()),
        Some("prepare-parametric-wall-advance-review" | "confirm-parametric-wall-advance-review")
    ) {
        let confirm = args[0] == "confirm-parametric-wall-advance-review";
        let explicit_renderer = args.get(11).and_then(|s| s.to_str()) == Some("--renderer-sha256");
        let offset = if explicit_renderer { 2 } else { 0 };
        let c = if args.len() == (if confirm { 14 } else { 11 }) + offset
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--capture"
            && args[7] == "--capture-complete-sha256"
            && args[9] == "--out"
            && (!confirm
                || args[11 + offset] == "--confirm-review-sha256"
                    && args[13 + offset] == "--allow-isolated-draft")
        {
            raw_mode(32768, |b| {
                let native = std::path::Path::new(&args[2]);
                let pin = args[4].to_str().unwrap_or("");
                let renderer_pin = if explicit_renderer {
                    args[12].to_str().unwrap_or("")
                } else {
                    pin
                };
                let capture = std::path::Path::new(&args[6]);
                let complete = args[8].to_str().unwrap_or("");
                let out = std::path::Path::new(&args[10]);
                if confirm {
                    tomoai_core::parametric_building_native::confirm_wall_advance_review_with_renderer(
                        b,
                        native,
                        pin,
                        renderer_pin,
                        capture,
                        complete,
                        out,
                        args[12+offset].to_str().unwrap_or(""),
                        true,
                    )
                } else {
                    tomoai_core::parametric_building_native::prepare_wall_advance_review_with_renderer(
                        b, native, pin, renderer_pin, capture, complete, out,
                    )
                }
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-parametric-wall-advance-review | confirm-parametric-wall-advance-review --native-cli ABS --native-sha256 SHA --capture ABS --capture-complete-sha256 SHA --out NEW [--renderer-sha256 SHA] [confirm requires --confirm-review-sha256 SHA --allow-isolated-draft]; original advance request via stdin"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("inspect-parametric-wall-controls") {
        let c = if args.len() == 5 && args[1] == "--native-cli" && args[3] == "--native-sha256" {
            raw_mode(32768, |b| {
                tomoai_core::parametric_building_native::inspect_wall_controls(
                    b,
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"inspect-parametric-wall-controls --native-cli ABS --native-sha256 SHA; pinned read-only control request via stdin"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("revise-scoped-box-local") {
        use tomoai_core::reference_runner::component_split::scoped_box::{
            inspect, run_local, Choice, EditScope,
        };
        let code = raw_mode(32768, |raw| {
            let fault = || {
                Fault::new(ErrorCode::InvalidIntent,"revise-scoped-box-local --checkpoint ABS --checkpoint-sha256 SHA --selected-root UUID --selected-group UUID|- --scope this_instance|this_floor_instances|all_shared_definition [--native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft]; stdin empty for inspect or typed Choice JSON to edit")
            };
            if !(args.len() == 11 || args.len() == 18)
                || args[1] != "--checkpoint"
                || args[3] != "--checkpoint-sha256"
                || args[5] != "--selected-root"
                || args[7] != "--selected-group"
                || args[9] != "--scope"
            {
                return Err(fault());
            }
            let scope: EditScope =
                serde_json::from_value(json!(args[10].to_str().ok_or_else(fault)?))
                    .map_err(|_| fault())?;
            let cp = std::path::Path::new(&args[2]);
            let pin = args[4].to_str().ok_or_else(fault)?;
            let root = args[6].to_str().ok_or_else(fault)?;
            let group = args[8].to_str().ok_or_else(fault)?;
            let group = (group != "-").then_some(group);
            if args.len() == 11 && raw.iter().all(|b| b.is_ascii_whitespace()) {
                return inspect(cp, pin, root, group, scope);
            }
            if args.len() != 18
                || args[11] != "--native-cli"
                || args[13] != "--native-sha256"
                || args[15] != "--out"
                || args[17] != "--allow-isolated-draft"
            {
                return Err(fault());
            }
            let value =
                tomoai_core::request::strict_json_bounded(raw, 32768).map_err(|_| fault())?;
            let choice: Choice = serde_json::from_value(value).map_err(|_| fault())?;
            run_local(
                cp,
                pin,
                root,
                group,
                scope,
                choice,
                std::path::Path::new(&args[12]),
                args[14].to_str().ok_or_else(fault)?,
                std::path::Path::new(&args[16]),
                true,
            )
        });
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("revise-storey-core-local") {
        let code = if args.len() == 10
            && args[1] == "--draft"
            && args[3] == "--native-cli"
            && args[5] == "--native-sha256"
            && args[7] == "--out"
            && args[9] == "--allow-isolated-draft"
        {
            raw_mode(32768, |raw| {
                tomoai_core::reference_runner::component_split::storey_core_revision::run_local(
                    raw,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    std::path::Path::new(&args[8]),
                    true,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"revise-storey-core-local --draft ABS --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft; explicit typed storey-core request via stdin; vertical exact box scope only"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("inspect-component-split-local") {
        let r = if args.len() >= 3
            && args[1] == "--draft"
            && (args.len() - 3) % 2 == 0
            && args[3..]
                .chunks_exact(2)
                .all(|p| p[0] == "--previous-split")
        {
            let previous = args[3..]
                .chunks_exact(2)
                .map(|p| std::path::PathBuf::from(&p[1]))
                .collect::<Vec<_>>();
            tomoai_core::reference_runner::component_split::inspect_chain(
                std::path::Path::new(&args[2]),
                &previous,
            )
        } else {
            Err(Fault::new(
                ErrorCode::InvalidIntent,
                "inspect-component-split-local --draft ABS [--previous-split ABS ...]",
            ))
        };
        std::process::exit(match r {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("recover-world-profile-local") {
        let c = if args.len() >= 14
            && args[1] == "--draft"
            && args[3] == "--attempt"
            && args[5] == "--seed-manifest-sha256"
            && args[7] == "--native-cli"
            && args[9] == "--native-sha256"
            && args[11] == "--out"
            && args[13] == "--allow-isolated-draft"
            && (args.len() - 14) % 2 == 0
            && args[14..]
                .chunks_exact(2)
                .all(|p| p[0] == "--previous-split")
        {
            let previous = args[14..]
                .chunks_exact(2)
                .map(|p| std::path::PathBuf::from(&p[1]))
                .collect::<Vec<_>>();
            raw_mode(256 * 1024, |manifest_raw| {
                tomoai_core::reference_runner::component_split::recover_world_profile(
                    std::path::Path::new(&args[2]),
                    &previous,
                    std::path::Path::new(&args[4]),
                    manifest_raw,
                    args[6].to_str().unwrap_or(""),
                    std::path::Path::new(&args[8]),
                    args[10].to_str().unwrap_or(""),
                    std::path::Path::new(&args[12]),
                    true,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"recover-world-profile-local --draft ABS --attempt ABS --seed-manifest-sha256 SHA --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft [--previous-split ABS ...]; pinned seed manifest via stdin, no model replay"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("recover-grouped-member-revision-local") {
        let c = if args.len() >= 12
            && args[1] == "--draft"
            && args[3] == "--attempt"
            && args[5] == "--native-cli"
            && args[7] == "--native-sha256"
            && args[9] == "--out"
            && args[11] == "--allow-isolated-draft"
            && (args.len() - 12) % 2 == 0
            && args[12..]
                .chunks_exact(2)
                .all(|p| p[0] == "--previous-split")
        {
            let previous = args[12..]
                .chunks_exact(2)
                .map(|p| std::path::PathBuf::from(&p[1]))
                .collect::<Vec<_>>();
            raw_mode(32768, |raw| {
                tomoai_core::reference_runner::component_split::recover_grouped_from_retained_seeds(
                    raw,
                    std::path::Path::new(&args[2]),
                    &previous,
                    std::path::Path::new(&args[6]),
                    args[8].to_str().unwrap_or(""),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[10]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"recover-grouped-member-revision-local --draft ABS --attempt ABS --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft [--previous-split ABS ...]; exact retained bound request via stdin, no model or seed replay"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("split-component-layout-local") {
        let c = if args.len() >= 10
            && args[1] == "--draft"
            && args[3] == "--native-cli"
            && args[5] == "--native-sha256"
            && args[7] == "--out"
            && args[9] == "--allow-isolated-draft"
            && (args.len() - 10) % 2 == 0
            && args[10..]
                .chunks_exact(2)
                .all(|p| p[0] == "--previous-split")
        {
            let previous = args[10..]
                .chunks_exact(2)
                .map(|p| std::path::PathBuf::from(&p[1]))
                .collect::<Vec<_>>();
            raw_mode(32768, |b| {
                tomoai_core::reference_runner::component_split::run_chain_local(
                    b,
                    std::path::Path::new(&args[2]),
                    &previous,
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    std::path::Path::new(&args[8]),
                    true,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"split-component-layout-local --draft ABS --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft [--previous-split ABS ...]; typed split request via stdin"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("inspect-component-layout-local") {
        let r = if args.len() == 7
            && args[1] == "--draft"
            && args[3] == "--receipt-sha256"
            && args[5] == "--checkpoint-sha256"
        {
            tomoai_core::reference_runner::component_refinement::inspect_local(
                std::path::Path::new(&args[2]),
                args[4].to_str().unwrap_or(""),
                args[6].to_str().unwrap_or(""),
            )
        } else {
            Err(Fault::new(ErrorCode::InvalidIntent,"inspect-component-layout-local --draft ABS --receipt-sha256 SHA --checkpoint-sha256 SHA"))
        };
        std::process::exit(match r {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("refine-component-layout-local") {
        let c = if args.len() == 10
            && args[1] == "--draft"
            && args[3] == "--native-cli"
            && args[5] == "--native-sha256"
            && args[7] == "--out"
            && args[9] == "--allow-isolated-draft"
        {
            raw_mode(16384, |b| {
                tomoai_core::reference_runner::component_refinement::run_local(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    std::path::Path::new(&args[8]),
                    true,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"refine-component-layout-local --draft ABS --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft; typed component refinement request via stdin"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("advance-parametric-wall-thickness") {
        let c = if args.len() == 8
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
            && args[7] == "--allow-isolated-draft"
        {
            raw_mode(32768, |b| {
                tomoai_core::parametric_building_native::advance_wall_thickness(
                    b,
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                    true,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"advance-parametric-wall-thickness --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft; pinned chain request via stdin"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("edit-parametric-wall-thickness") {
        let result = if args.len() == 18
            && args[1] == "--draft"
            && args[3] == "--plan-sha256"
            && args[5] == "--checkpoint-sha256"
            && args[7] == "--revision"
            && args[9] == "--thickness-mm"
            && args[11] == "--native-cli"
            && args[13] == "--native-sha256"
            && args[15] == "--out"
            && args[17] == "--allow-isolated-draft"
        {
            match (
                args[8].to_str().and_then(|s| s.parse::<u64>().ok()),
                args[10].to_str().and_then(|s| s.parse::<i64>().ok()),
            ) {
                (Some(revision), Some(mm)) => {
                    tomoai_core::parametric_building_native::edit_wall_thickness(
                        std::path::Path::new(&args[2]),
                        args[4].to_str().unwrap_or(""),
                        args[6].to_str().unwrap_or(""),
                        revision,
                        mm,
                        std::path::Path::new(&args[12]),
                        args[14].to_str().unwrap_or(""),
                        std::path::Path::new(&args[16]),
                        true,
                    )
                }
                _ => Err(tomoai_core::types::Fault::new(
                    tomoai_core::types::ErrorCode::InvalidIntent,
                    "exact revision and thickness required",
                )),
            }
        } else {
            Err(tomoai_core::types::Fault::new(tomoai_core::types::ErrorCode::WriteNotAuthorized,"edit-parametric-wall-thickness --draft ABS --plan-sha256 SHA --checkpoint-sha256 SHA --revision N --thickness-mm N --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft"))
        };
        std::process::exit(match result {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if matches!(
        args.first().and_then(|s| s.to_str()),
        Some("window-family-catalog" | "standard-family-catalog")
    ) {
        let c = if args.len() == 1 {
            emit(&tomoai_core::window_family::catalog(), 0)
        } else {
            emit(
                &json!({"ok":false,"message":"standard-family-catalog takes no arguments"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-window-family") {
        let c = if args.len() == 8
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
            && args[7] == "--allow-isolated-draft"
        {
            raw_mode(tomoai_core::component_layout::MAX_INPUT, |b| {
                tomoai_core::window_family::run_local(
                    b,
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-window-family --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft; typed component layout containing hosted_window_families via stdin; local operator only"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-parametric-building") {
        let c = if args.len() == 8
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
            && args[7] == "--allow-isolated-draft"
        {
            raw_mode(tomoai_core::parametric_building::MAX_INPUT, |b| {
                tomoai_core::parametric_building_native::run(
                    b,
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-parametric-building --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft; recipe via stdin; trusted local operator only"}),
                2,
            )
        };
        std::process::exit(c);
    }

    if args.first().and_then(|s| s.to_str()) == Some("construction-knowledge-import") {
        let code = match knowledge_import_cli::run(&args) {
            Ok(receipt) => emit(&receipt, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("construction-knowledge-mcp") {
        fn run(args: &[std::ffi::OsString]) -> tomoai_core::types::Result<i32> {
            use sha2::{Digest, Sha256};
            use tomoai_core::{
                construction_knowledge::{KnowledgeIndex, MAX_LIBRARY_BYTES},
                mcp::KnowledgeReviewMcp,
            };
            let bad = || {
                Fault::new(
                    ErrorCode::InvalidIntent,
                    "explicit pinned local JSONL required",
                )
            };
            if args.len() != 5 || args[1] != "--library" || args[3] != "--library-sha256" {
                return Err(bad());
            }
            let path = std::path::Path::new(&args[2]);
            let pin = args[4].to_str().ok_or_else(bad)?;
            if !path.is_absolute()
                || pin.len() != 64
                || !pin
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(bad());
            }
            let meta = std::fs::symlink_metadata(path).map_err(|_| bad())?;
            if !meta.is_file() || meta.len() > MAX_LIBRARY_BYTES as u64 {
                return Err(bad());
            }
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .and_then(|f| {
                    f.take((MAX_LIBRARY_BYTES + 1) as u64)
                        .read_to_end(&mut bytes)
                })
                .map_err(|_| bad())?;
            if bytes.len() > MAX_LIBRARY_BYTES {
                return Err(bad());
            }
            let hex = |b: &[u8]| {
                Sha256::digest(b)
                    .iter()
                    .map(|x| format!("{x:02x}"))
                    .collect::<String>()
            };
            if hex(&bytes) != pin {
                return Err(Fault::new(ErrorCode::Stale, "knowledge byte pin mismatch"));
            }
            let index = KnowledgeIndex::ingest_jsonl(&bytes)?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| bad())?
                .as_nanos();
            let run_sha = hex(
                format!("tomoai-local-knowledge-mcp/1:{}:{now}", std::process::id()).as_bytes(),
            );
            KnowledgeReviewMcp::new(&index, pin, &run_sha)?
                .serve(io::stdin().lock(), io::stdout().lock())
                .map_err(|_| Fault::new(ErrorCode::Unknown, "local MCP transport failed"))
        }
        match run(&args) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!(
                    "Local construction knowledge MCP startup/transport refused: {}",
                    serde_json::to_value(e.code).unwrap_or(Value::Null)
                );
                std::process::exit(2)
            }
        }
    }
    if args.first().and_then(|s| s.to_str()) == Some("construction-knowledge-review-legacy-local") {
        let pin = if args.len() == 3 && args[1] == "--sha256" {
            args[2].to_str().filter(|pin| {
                pin.len() == 64
                    && pin
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        } else {
            None
        };
        let code = match pin {
            Some(pin) => raw_mode(
                tomoai_core::construction_knowledge::MAX_LIBRARY_BYTES,
                |raw| {
                    tomoai_core::construction_knowledge::local_review::review_legacy_local_cards(
                        raw, pin,
                    )
                },
            ),
            None => emit(
                &json!({"ok":false,"message":"construction-knowledge-review-legacy-local --sha256 SHA ; bounded original legacy JSONL stdin; local metadata diagnostics only, no active import, retrieval, model egress or execution"}),
                2,
            ),
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("construction-knowledge-review-local") {
        let code = if args.len() == 3 && args[1] == "--sha256" {
            raw_mode(
                tomoai_core::construction_knowledge::MAX_LIBRARY_BYTES,
                |raw| {
                    tomoai_core::construction_knowledge::local_review::review_local_cards(
                        raw,
                        args[2].to_str().unwrap_or(""),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"construction-knowledge-review-local --sha256 SHA ; original unverified local JSONL stdin, no active import or model egress"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("construction-knowledge-review") {
        let code = if args.len() == 1 {
            raw_mode(
                tomoai_core::construction_knowledge::MAX_LIBRARY_BYTES,
                |raw| {
                    let index =
                        tomoai_core::construction_knowledge::KnowledgeIndex::ingest_jsonl(raw)?;
                    Ok(
                        json!({"schema":"tomoai.construction-knowledge-review/1","card_count":index.card_count(),"source_count":index.source_count(),"source_content_verified":false,"execution_authorized":false}),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"construction-knowledge-review accepts bounded original JSONL on stdin"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("construction-knowledge-query") {
        use tomoai_core::construction_knowledge::{
            KnowledgeIndex, KnowledgeSession, Lookup, MAX_LIBRARY_BYTES,
        };
        let code = if args.len() == 5 && args[1] == "--library" && args[3] == "--library-sha256" {
            raw_mode(4096, |query| {
                use sha2::{Digest, Sha256};
                let hash = |b: &[u8]| {
                    Sha256::digest(b)
                        .iter()
                        .map(|x| format!("{x:02x}"))
                        .collect::<String>()
                };
                let path = std::path::Path::new(&args[2]);
                let meta = std::fs::symlink_metadata(path).map_err(|_| {
                    Fault::new(ErrorCode::InvalidIntent, "knowledge library unavailable")
                })?;
                if !path.is_absolute() || !meta.is_file() || meta.len() > MAX_LIBRARY_BYTES as u64 {
                    return Err(Fault::new(
                        ErrorCode::InvalidIntent,
                        "explicit bounded regular knowledge JSONL required",
                    ));
                }
                let mut bytes = Vec::new();
                std::fs::File::open(path)
                    .and_then(|f| {
                        f.take((MAX_LIBRARY_BYTES + 1) as u64)
                            .read_to_end(&mut bytes)
                    })
                    .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "knowledge library read"))?;
                if bytes.len() > MAX_LIBRARY_BYTES || hash(&bytes) != args[4].to_str().unwrap_or("")
                {
                    return Err(Fault::new(ErrorCode::Stale, "knowledge byte pin mismatch"));
                }
                let index = KnowledgeIndex::ingest_jsonl(&bytes)?;
                let run = hash(
                    format!(
                        "{}:{}",
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_err(|_| Fault::new(ErrorCode::Unknown, "clock"))?
                            .as_nanos()
                    )
                    .as_bytes(),
                );
                let mut scope = KnowledgeSession::new(&index, &run)?;
                let report = scope.lookup(&Lookup::parse(query)?)?;
                let mut details = Vec::new();
                for hit in report["hits"].as_array().into_iter().flatten() {
                    let h = hit["handle"]
                        .as_str()
                        .ok_or_else(|| Fault::new(ErrorCode::Unknown, "knowledge handle absent"))?;
                    details.push(json!({"handle":h,"card":scope.resolve(h)?}));
                }
                Ok(
                    json!({"lookup":report,"local_card_summaries":details,"provider_calls":0,"execution_authorized":false}),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"construction-knowledge-query --library ABS --library-sha256 SHA ; bounded JSON query stdin; local only"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-web-test") {
        use tomoai_core::agent_loopback::{serve, Config, Research};
        let valid = args.len() >= 12
            && args[1] == "--opencode"
            && args[3] == "--opencode-sha256"
            && args[5] == "--native-cli"
            && args[7] == "--native-sha256"
            && args[9] == "--root"
            && args[11] == "--allow-paid-deepseek";
        if !valid {
            std::process::exit(emit(
                &json!({"ok":false,"message":"agent-web-test --opencode ABS --opencode-sha256 SHA --native-cli ABS --native-sha256 SHA --root NEW --allow-paid-deepseek [--curl ABS --curl-sha256 SHA --allow-public-research [--allow-public-images]]"}),
                2,
            ));
        }
        let research = if args.len() == 12 {
            None
        } else if (args.len() == 17 || args.len() == 18 && args[17] == "--allow-public-images")
            && args[12] == "--curl"
            && args[14] == "--curl-sha256"
            && args[16] == "--allow-public-research"
        {
            Some(Research {
                curl: args[13].clone().into(),
                curl_sha256: args[15].to_str().unwrap_or("").into(),
                allow_public_images: args.len() == 18,
            })
        } else {
            std::process::exit(emit(
                &json!({"ok":false,"message":"invalid trusted research scope"}),
                2,
            ));
        };
        if std::env::var("TOMOAI_OPENCODE_API_KEY").map_or(true, |x| x.trim().is_empty()) {
            std::process::exit(emit(
                &json!({"ok":false,"message":"credential unavailable; no model call"}),
                2,
            ));
        }
        let cli = match std::env::current_exe() {
            Ok(p) => p,
            Err(_) => std::process::exit(2),
        };
        let cfg = Config {
            cli,
            opencode: args[2].clone().into(),
            opencode_sha256: args[4].to_str().unwrap_or("").into(),
            native_cli: args[6].clone().into(),
            native_sha256: args[8].to_str().unwrap_or("").into(),
            root: args[10].clone().into(),
            research,
        };
        if serve(cfg, io::stderr().lock()).is_err() {
            std::process::exit(2);
        }
        return;
    }
    // These local operator-only commands are not exposed as model MCP tools.
    if args.first().and_then(|s| s.to_str()) == Some("agent-wall-associate") {
        use tomoai_core::associated_wall::{seal, NativeWallCli};
        let code = if args.len() == 13
            && args[1] == "--draft-root"
            && args[3] == "--document-id"
            && args[5] == "--incarnation"
            && args[7] == "--native-cli"
            && args[9] == "--native-sha256"
            && args[11] == "--out"
        {
            let run = || -> tomoai_core::types::Result<_> {
                use std::io::Read;
                let root = std::path::Path::new(&args[2]);
                let out = std::path::Path::new(&args[12]);
                if !root.is_absolute() || !out.is_absolute() {
                    return Err(Fault::new(
                        ErrorCode::InvalidIntent,
                        "absolute isolated paths required",
                    ));
                }
                let read = |n: &str, cap: usize| -> tomoai_core::types::Result<Vec<u8>> {
                    let path = root.join(n);
                    let meta = std::fs::symlink_metadata(&path).map_err(|_| {
                        Fault::new(ErrorCode::InvalidIntent, "isolated draft artifact missing")
                    })?;
                    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > cap as u64 {
                        return Err(Fault::new(
                            ErrorCode::InvalidIntent,
                            "invalid draft artifact",
                        ));
                    }
                    let mut bytes = Vec::new();
                    std::fs::File::open(path)
                        .and_then(|f| f.take((cap + 1) as u64).read_to_end(&mut bytes))
                        .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "draft artifact read"))?;
                    if bytes.len() > cap {
                        return Err(Fault::new(ErrorCode::LimitExceeded, "draft artifact size"));
                    }
                    Ok(bytes)
                };
                let parse = |n| {
                    tomoai_core::request::strict_json_bounded(
                        &read(n, 4 * 1024 * 1024)?,
                        4 * 1024 * 1024,
                    )
                    .map_err(|_| {
                        Fault::new(ErrorCode::InvalidIntent, "invalid isolated draft JSON")
                    })
                };
                let candidate = parse("agent-candidate.json")?;
                let receipt = parse("agent-draft-result.json")?;
                if receipt["state"] != "native_wall_blueprint_verified"
                    || receipt["actual_geometry_generated"] != true
                {
                    return Err(Fault::new(
                        ErrorCode::InvalidIntent,
                        "verified native wall draft required",
                    ));
                }
                let checkpoint = read("master.checkpoint.json", 64 * 1024 * 1024)?;
                use sha2::{Digest, Sha256};
                let hash = |b: &[u8]| {
                    Sha256::digest(b)
                        .iter()
                        .map(|x| format!("{x:02x}"))
                        .collect::<String>()
                };
                let canonical = serde_json::to_vec(&candidate)
                    .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "candidate encoding"))?;
                if receipt["checkpoint_sha256"] != hash(&checkpoint)
                    || receipt["binding"]["plan_sha256"] != hash(&canonical)
                {
                    return Err(Fault::new(
                        ErrorCode::Stale,
                        "draft receipt does not bind the current checkpoint and candidate",
                    ));
                }
                let cp = std::str::from_utf8(&checkpoint).map_err(|_| {
                    Fault::new(ErrorCode::InvalidIntent, "checkpoint UTF-8 required")
                })?;
                let native = NativeWallCli {
                    path: args[8].clone().into(),
                    sha256: args[10].to_str().unwrap_or("").into(),
                };
                seal(
                    &candidate,
                    &receipt["native_receipt"],
                    cp,
                    args[4].to_str().unwrap_or(""),
                    args[6].to_str().unwrap_or(""),
                    &native,
                    out,
                )
            };
            match run() {
                Ok(c) => emit(&c, 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"agent-wall-associate --draft-root ABS --document-id UUID --incarnation UUID --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-wall-advance") {
        use tomoai_core::associated_wall::{advance, NativeWallCli, WallAction, WallArchiveClaim};
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            expected: WallArchiveClaim,
            action: WallAction,
        }
        let code = if args.len() == 10
            && args[1] == "--source"
            && args[3] == "--native-cli"
            && args[5] == "--native-sha256"
            && args[7] == "--out"
            && args[9] == "--confirm-isolated-successor"
        {
            raw_mode(16 * 1024, |b| {
                let v = tomoai_core::request::strict_json_bounded(b, 16 * 1024)
                    .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "invalid wall action"))?;
                let r: Request = serde_json::from_value(v)
                    .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "invalid wall action"))?;
                advance(
                    std::path::Path::new(&args[2]),
                    &r.expected,
                    r.action,
                    &NativeWallCli {
                        path: args[4].clone().into(),
                        sha256: args[6].to_str().unwrap_or("").into(),
                    },
                    std::path::Path::new(&args[8]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-wall-advance --source ABS --native-cli ABS --native-sha256 SHA --out NEW --confirm-isolated-successor; stdin {expected,action}"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-review-cad-window-search") {
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--scratch"
            && args[11] == "--confirm-local-cad-review"
        {
            match tomoai_core::agent_cad_binding::prepare_bound_dxf_window_search(
                std::path::Path::new(&args[2]),
                args[4].to_str().unwrap_or(""),
                std::path::Path::new(&args[6]),
                args[8].to_str().unwrap_or(""),
                std::path::Path::new(&args[10]),
                true,
            ) {
                Ok(r) => emit(&r, 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"agent-review-cad-window-search --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --scratch NEW --confirm-local-cad-review"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-review-cad-wall-search") {
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--scratch"
            && args[11] == "--confirm-local-cad-review"
        {
            match tomoai_core::agent_cad_binding::prepare_bound_dxf_wall_search(
                std::path::Path::new(&args[2]),
                args[4].to_str().unwrap_or(""),
                std::path::Path::new(&args[6]),
                args[8].to_str().unwrap_or(""),
                std::path::Path::new(&args[10]),
                true,
            ) {
                Ok(r) => emit(&r, 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"agent-review-cad-wall-search --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --scratch NEW --confirm-local-cad-review"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-plan-local-cad") {
        use tomoai_core::agent_loop::{
            run_local_cad_operator, LocalCadOperatorPaths, MAX_LOCAL_CAD_OPERATOR_INPUT,
        };
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--out"
            && args[11] == "--confirm-isolated-cad-wall-draft"
        {
            raw_mode(MAX_LOCAL_CAD_OPERATOR_INPUT, |raw| {
                run_local_cad_operator(
                    LocalCadOperatorPaths {
                        native: std::path::Path::new(&args[2]),
                        native_sha256: args[4].to_str().unwrap_or(""),
                        source: std::path::Path::new(&args[6]),
                        source_sha256: args[8].to_str().unwrap_or(""),
                        out: std::path::Path::new(&args[10]),
                    },
                    true,
                    raw,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-plan-local-cad --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --out NEW --confirm-isolated-cad-wall-draft; stdin tomoai.local-cad-operator/1 prompt and wall_request"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-resize-isolated-cad-wall") {
        let code = if args.len() == 18
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--previous"
            && args[11] == "--previous-sha256"
            && args[13] == "--to-mm"
            && args[15] == "--out"
            && args[17] == "--confirm-isolated-rebake"
        {
            raw_mode(tomoai_core::cad_wall_draft::MAX_INPUT, |raw| {
                let mm = args[14]
                    .to_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .ok_or_else(|| {
                        Fault::new(ErrorCode::InvalidIntent, "integer thickness in mm required")
                    })?;
                tomoai_core::cad_wall_execute::execute_thickness_successor(
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                    args[8].to_str().unwrap_or(""),
                    std::path::Path::new(&args[10]),
                    args[12].to_str().unwrap_or(""),
                    std::path::Path::new(&args[16]),
                    mm,
                    true,
                    raw,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-resize-isolated-cad-wall --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --previous ABS --previous-sha256 SHA --to-mm INT --out NEW --confirm-isolated-rebake; stdin byte-identical original CAD wall request"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-execute-cad-wall-draft") {
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--out"
            && args[11] == "--confirm-isolated-cad-wall-draft"
        {
            raw_mode(tomoai_core::cad_wall_draft::MAX_INPUT, |raw| {
                tomoai_core::cad_wall_execute::execute_pinned(
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                    args[8].to_str().unwrap_or(""),
                    std::path::Path::new(&args[10]),
                    true,
                    raw,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-execute-cad-wall-draft --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --out NEW --confirm-isolated-cad-wall-draft; stdin named pick and caller dimensions"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-prepare-cad-wall-draft") {
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--scratch"
            && args[11] == "--confirm-local-cad-review"
        {
            raw_mode(tomoai_core::cad_wall_draft::MAX_INPUT, |raw| {
                tomoai_core::cad_wall_draft::prepare_pinned(
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                    args[8].to_str().unwrap_or(""),
                    std::path::Path::new(&args[10]),
                    true,
                    raw,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-prepare-cad-wall-draft --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --scratch NEW --confirm-local-cad-review; stdin named pick, explicit dimensions with basis, and slider range"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-review-cad-wall-band") {
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--scratch"
            && args[11] == "--confirm-local-cad-review"
        {
            raw_mode(2048, |raw| {
                let bad = || {
                    Fault::new(
                        ErrorCode::InvalidIntent,
                        "strict reviewed wall fragment selection required",
                    )
                };
                let v = tomoai_core::request::strict_json_bounded(raw, 2048).map_err(|_| bad())?;
                if !v.is_object() {
                    return Err(bad());
                }
                let pick = serde_json::from_value::<tomoai_core::cad_wall_band::WallBandPick>(v)
                    .map_err(|_| bad())?;
                tomoai_core::agent_cad_binding::prepare_bound_dxf_wall_band(
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                    std::path::Path::new(&args[6]),
                    args[8].to_str().unwrap_or(""),
                    std::path::Path::new(&args[10]),
                    true,
                    &pick,
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-review-cad-wall-band --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --scratch NEW --confirm-local-cad-review; stdin named wall pick JSON"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-review-cad") {
        let code = if args.len() == 12
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--scratch"
            && args[11] == "--confirm-local-cad-review"
        {
            match tomoai_core::agent_cad_binding::prepare_bound_dxf_review(
                std::path::Path::new(&args[2]),
                args[4].to_str().unwrap_or(""),
                std::path::Path::new(&args[6]),
                args[8].to_str().unwrap_or(""),
                std::path::Path::new(&args[10]),
                true,
            ) {
                Ok(r) => emit(&r, 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"agent-review-cad --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --scratch NEW --confirm-local-cad-review"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-inspect-cad") {
        let code = if args.len() == 11
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--source"
            && args[7] == "--source-sha256"
            && args[9] == "--scratch"
        {
            let b = tomoai_core::agent_cad_binding::inspect_bound_dxf(
                std::path::Path::new(&args[2]),
                args[4].to_str().unwrap_or(""),
                std::path::Path::new(&args[6]),
                args[8].to_str().unwrap_or(""),
                std::path::Path::new(&args[10]),
            );
            match b {
                Ok(b) => emit(b.model_summary(), 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"agent-inspect-cad --native-cli ABS --native-sha256 SHA --source ABS --source-sha256 SHA --scratch NEW"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-opencode-build") {
        let c = if args.len() >= 15
            && args[1] == "--opencode"
            && args[3] == "--opencode-sha256"
            && args[5] == "--provider-work"
            && args[7] == "--native-cli"
            && args[9] == "--native-sha256"
            && args[11] == "--out"
            && args[13] == "--allow-public-text"
            && args[14] == "--allow-isolated-draft"
        {
            let mut index = 15;
            let mut paid = false;
            let mut prefer = false;
            if args
                .get(index)
                .is_some_and(|a| a == "--allow-paid-deepseek")
            {
                paid = true;
                index += 1;
            }
            if args
                .get(index)
                .is_some_and(|a| a == "--prefer-paid-deepseek")
            {
                prefer = true;
                index += 1;
            }
            let paid_only = args.get(index).is_some_and(|a| a == "--paid-deepseek-only");
            if paid_only {
                index += 1;
            }
            let assumption_preview = args
                .get(index)
                .is_some_and(|a| a == "--allow-assumption-preview");
            if assumption_preview {
                index += 1;
            }
            let research = if (args.len() == index + 7
                || args.len() == index + 8 && args[index + 7] == "--allow-public-images")
                && args[index] == "--research-root"
                && args[index + 2] == "--curl"
                && args[index + 4] == "--curl-sha256"
                && args[index + 6] == "--allow-public-research"
            {
                Some(index)
            } else {
                None
            };
            if args.len() != index && research.is_none() {
                emit(
                    &json!({"ok":false,"message":"invalid OpenCode agent arguments"}),
                    2,
                )
            } else {
                raw_mode(8192, |b| {
                    let prompt = std::str::from_utf8(b)
                        .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "prompt UTF-8"))?;
                    let native = std::path::Path::new(&args[8]);
                    let out = std::path::Path::new(&args[12]);
                    let pin = args[10].to_str().unwrap_or("");
                    if !native.is_absolute()
                        || !out.is_absolute()
                        || out.exists()
                        || pin.len() != 64
                    {
                        return Err(Fault::new(
                            ErrorCode::InvalidIntent,
                            "pinned native and fresh absolute output required",
                        ));
                    }
                    let mut host = tomoai_core::opencode_provider::OpenCodeCarrier::new(
                        std::path::Path::new(&args[2]),
                        args[4].to_str().unwrap_or(""),
                        std::path::Path::new(&args[6]),
                        std::env::var("TOMOAI_OPENCODE_API_KEY").ok(),
                        true,
                        paid,
                        prefer,
                    )?;
                    if paid_only {
                        host.lock_paid_deepseek()?;
                    }
                    // Research permission is optional scope, not a reclassification of local CAD.
                    let local_cad = matches!(tomoai_core::ask::ask(prompt).outcome,tomoai_core::ask::AskOutcome::GoalIntake{goal,..} if goal.source==tomoai_core::goal::GoalSource::LocalCad);
                    if let Some(i) = research.filter(|_| !local_cad) {
                        host.enable_public_research(
                            prompt,
                            std::path::Path::new(&args[i + 3]),
                            args[i + 5].to_str().unwrap_or(""),
                            std::path::Path::new(&args[i + 1]),
                        )?;
                        if args.len() == i + 8 {
                            host.enable_public_image_payload()?;
                        }
                    }
                    if assumption_preview {
                        host.enable_isolated_assumption_preview(prompt);
                    }
                    Ok(host.run(prompt, Some((native, pin, out))))
                })
            }
        } else {
            emit(
                &json!({"ok":false,"message":"agent-opencode-build --opencode ABS --opencode-sha256 SHA --provider-work NEW --native-cli ABS --native-sha256 SHA --out NEW --allow-public-text --allow-isolated-draft [--allow-paid-deepseek] [--prefer-paid-deepseek] [--paid-deepseek-only] [--allow-assumption-preview] [--research-root ABS --curl ABS --curl-sha256 SHA --allow-public-research [--allow-public-images]]"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("agent-plan") {
        let c = if (args.len() == 7 || args.len() == 8 && args[7] == "--allow-public-text")
            && args[1] == "--model"
            && args[3] == "--curl"
            && args[5] == "--curl-sha256"
        {
            raw_mode(8192, |b| {
                let prompt = std::str::from_utf8(b)
                    .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "prompt must be UTF-8"))?;
                let mut provider = tomoai_core::agent_provider::PublicOpenAiHost::new(
                    args[2].to_str().unwrap_or(""),
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    args.len() == 8,
                    std::env::var("TOMOAI_OPENAI_API_KEY").ok(),
                )?;
                Ok(provider.run(prompt))
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-plan --model EXACT_MODEL --curl ABS --curl-sha256 SHA [--allow-public-text]; prompt via stdin; planning only; requires explicit provider configuration"}),
                2,
            )
        };
        std::process::exit(c);
    }

    if args.first().and_then(|s| s.to_str()) == Some("agent-build") {
        let c = if (args.len() == 15
            || args.len() == 18
                && args[15] == "--research-root"
                && args[17] == "--allow-public-research")
            && args[1] == "--model"
            && args[3] == "--curl"
            && args[5] == "--curl-sha256"
            && args[7] == "--allow-public-text"
            && args[8] == "--native-cli"
            && args[10] == "--native-sha256"
            && args[12] == "--out"
            && args[14] == "--allow-isolated-draft"
        {
            raw_mode(8192, |b| {
                let prompt = std::str::from_utf8(b)
                    .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "prompt must be UTF-8"))?;
                let native = std::path::Path::new(&args[9]);
                let out = std::path::Path::new(&args[13]);
                let pin = args[11].to_str().unwrap_or("");
                if !native.is_absolute() || !out.is_absolute() || out.exists() || pin.len() != 64 {
                    return Err(Fault::new(
                        ErrorCode::InvalidIntent,
                        "fixed native and new absolute output required",
                    ));
                }
                let mut provider = tomoai_core::agent_provider::PublicOpenAiHost::new(
                    args[2].to_str().unwrap_or(""),
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    true,
                    std::env::var("TOMOAI_OPENAI_API_KEY").ok(),
                )?;
                if args.len() == 18 {
                    provider.enable_public_research(prompt, std::path::Path::new(&args[16]))?;
                }
                Ok(provider.run_isolated(prompt, native, pin, out))
            })
        } else {
            emit(
                &json!({"ok":false,"message":"agent-build --model EXACT_MODEL --curl ABS --curl-sha256 SHA --allow-public-text --native-cli ABS --native-sha256 SHA --out NEW --allow-isolated-draft [--research-root ABS --allow-public-research]"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("recover-agent-assembly-local") {
        let code = if args.len() == 2 && args[1] == "--allow-isolated-draft" {
            raw_mode(32768, |raw| {
                tomoai_core::reference_runner::recover_agent_assembly::recover(raw, true)
            })
        } else {
            emit(
                &json!({"ok":false,"message":"recover-agent-assembly-local --allow-isolated-draft; pinned local recovery request via stdin"}),
                2,
            )
        };
        std::process::exit(code);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-document-assembly") {
        let c = if args.len() == 9
            && args[1] == "--checkpoint"
            && args[3] == "--native-cli"
            && args[5] == "--native-sha256"
            && args[7] == "--out"
        {
            raw_mode(tomoai_core::reference_document_assembly::MAX_INPUT, |b| {
                tomoai_core::reference_document_assembly::run(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    std::path::Path::new(&args[8]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-document-assembly --checkpoint ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-reference-section-stack") {
        let c = if args.len() == 11
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--public-photo-dir"
            && args[7] == "--section-root"
            && args[9] == "--diagram-dir"
        {
            raw_mode(
                tomoai_core::reference_section_stack_variant::MAX_INPUT,
                |b| {
                    tomoai_core::reference_section_stack_variant::prepare_section_stack_variant(
                        b,
                        std::path::Path::new(&args[2]),
                        std::path::Path::new(&args[4]),
                        std::path::Path::new(&args[6]),
                        std::path::Path::new(&args[8]),
                        std::path::Path::new(&args[10]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-reference-section-stack --source-root ABS --image ABS --public-photo-dir ABS --section-root ABS --diagram-dir ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-section-stack") {
        let c = if args.len() == 17
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--public-photo-dir"
            && args[7] == "--section-root"
            && args[9] == "--diagram-dir"
            && args[11] == "--native-cli"
            && args[13] == "--native-sha256"
            && args[15] == "--out"
        {
            raw_mode(
                tomoai_core::reference_section_stack_variant::MAX_INPUT,
                |b| {
                    tomoai_core::reference_runner::run_section_stack_variant(
                        b,
                        std::path::Path::new(&args[2]),
                        std::path::Path::new(&args[4]),
                        std::path::Path::new(&args[6]),
                        std::path::Path::new(&args[8]),
                        std::path::Path::new(&args[10]),
                        std::path::Path::new(&args[12]),
                        args[14].to_str().unwrap_or(""),
                        std::path::Path::new(&args[16]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-section-stack --source-root ABS --image ABS --public-photo-dir ABS --section-root ABS --diagram-dir ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-typical-section-concept") {
        let c = if args.len() == 5 && args[1] == "--source-root" && args[3] == "--diagram-dir" {
            raw_mode(tomoai_core::reference_typical_section::MAX_INPUT, |b| {
                tomoai_core::reference_typical_section::prepare_typical_section(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-typical-section-concept --source-root ABS --diagram-dir ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-typical-section-concept") {
        let c = if args.len() == 11
            && args[1] == "--source-root"
            && args[3] == "--diagram-dir"
            && args[5] == "--native-cli"
            && args[7] == "--native-sha256"
            && args[9] == "--out"
        {
            raw_mode(tomoai_core::reference_typical_section::MAX_INPUT, |b| {
                tomoai_core::reference_runner::run_typical_section(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[6]),
                    args[8].to_str().unwrap_or(""),
                    std::path::Path::new(&args[10]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-typical-section-concept --source-root ABS --diagram-dir ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("capture-native-preview-local") {
        let result = if (args.len() == 16 || args.len() == 22)
            && args[1] == "--checkpoint"
            && args[3] == "--checkpoint-sha256"
            && args[5] == "--renderer"
            && args[7] == "--renderer-sha256"
            && args[9] == "--out"
            && args[11] == "--revision"
            && args[13] == "--occurrences"
            && args[15] == "--allow-local-render"
            && (args.len() == 16
                || (args[16] == "--view" && args[18] == "--width" && args[20] == "--height"))
        {
            match (
                args[12].to_str().and_then(|s| s.parse::<u64>().ok()),
                args[14].to_str().and_then(|s| s.parse::<u64>().ok()),
            ) {
                (Some(revision), Some(occurrences)) => {
                    use tomoai_core::native_preview_capture::{
                        capture_local_preview_with_spec, NativePreviewSpec,
                    };
                    let spec = if args.len() == 16 {
                        Ok(NativePreviewSpec::default())
                    } else {
                        match (
                            args[17].to_str(),
                            args[19].to_str().and_then(|s| s.parse::<u32>().ok()),
                            args[21].to_str().and_then(|s| s.parse::<u32>().ok()),
                        ) {
                            (Some(view), Some(w), Some(h)) => NativePreviewSpec::new(view, w, h),
                            _ => Err(tomoai_core::types::Fault::new(
                                tomoai_core::types::ErrorCode::InvalidIntent,
                                "native view and integer raster dimensions required",
                            )),
                        }
                    };
                    spec.and_then(|spec| {
                        capture_local_preview_with_spec(
                            std::path::Path::new(&args[2]),
                            args[4].to_str().unwrap_or(""),
                            std::path::Path::new(&args[6]),
                            args[8].to_str().unwrap_or(""),
                            std::path::Path::new(&args[10]),
                            revision,
                            occurrences,
                            spec,
                            true,
                        )
                    })
                }
                _ => Err(tomoai_core::types::Fault::new(
                    tomoai_core::types::ErrorCode::InvalidIntent,
                    "integer revision and occurrence count required",
                )),
            }
        } else {
            Err(tomoai_core::types::Fault::new(tomoai_core::types::ErrorCode::InvalidIntent,"capture-native-preview-local --checkpoint ABS --checkpoint-sha256 SHA --renderer ABS --renderer-sha256 SHA --out NEW --revision N --occurrences N --allow-local-render [--view 4view|front|top|right|iso|ground --width N --height N]"))
        };
        std::process::exit(match result {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("review-visual-revision-local") {
        let c = if args.len() == 5 && args[1] == "--manifest" && args[3] == "--manifest-sha256" {
            raw_mode(tomoai_core::reference_visual_revision::MAX_INPUT, |b| {
                tomoai_core::reference_visual_revision::review_local_manifest(
                    b,
                    std::path::Path::new(&args[2]),
                    args[4].to_str().unwrap_or(""),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"review-visual-revision-local --manifest ABS --manifest-sha256 SHA"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("compare-reference-views") {
        let c = if args.len() == 3 && args[1] == "--root" {
            raw_mode(tomoai_core::reference_visual_qa::MAX_INPUT, |b| {
                tomoai_core::reference_visual_qa::compare_reference_views(
                    b,
                    std::path::Path::new(&args[2]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"compare-reference-views --root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-reference-depth-concept") {
        let c = if args.len() == 7
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--public-photo-dir"
        {
            raw_mode(tomoai_core::reference_depth_concept::MAX_INPUT, |b| {
                tomoai_core::reference_depth_concept::prepare_reference_depth_concept(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[6]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-reference-depth-concept --source-root ABS --image ABS --public-photo-dir ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-depth-concept") {
        let c = if args.len() == 13
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--public-photo-dir"
            && args[7] == "--native-cli"
            && args[9] == "--native-sha256"
            && args[11] == "--out"
        {
            raw_mode(tomoai_core::reference_depth_concept::MAX_INPUT, |b| {
                tomoai_core::reference_runner::run_reference_depth_concept(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[6]),
                    std::path::Path::new(&args[8]),
                    args[10].to_str().unwrap_or(""),
                    std::path::Path::new(&args[12]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-depth-concept --source-root ABS --image ABS --public-photo-dir ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-reference-grid-concept-repair") {
        let c = if args.len() == 7
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--public-photo-dir"
        {
            raw_mode(tomoai_core::reference_grid_concept_repair::MAX_INPUT, |b| {
                tomoai_core::reference_grid_concept_repair::prepare_grid_concept_repair(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[6]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-reference-grid-concept-repair --source-root ABS --image ABS --public-photo-dir ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-grid-concept-repair") {
        let c = if args.len() == 13
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--public-photo-dir"
            && args[7] == "--native-cli"
            && args[9] == "--native-sha256"
            && args[11] == "--out"
        {
            raw_mode(tomoai_core::reference_grid_concept_repair::MAX_INPUT, |b| {
                tomoai_core::reference_runner::run_grid_concept_repair(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[6]),
                    std::path::Path::new(&args[8]),
                    args[10].to_str().unwrap_or(""),
                    std::path::Path::new(&args[12]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-grid-concept-repair --source-root ABS --image ABS --public-photo-dir ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("review-acquired-floor-ordinals") {
        let c = if args.len() == 3 && args[1] == "--source-root" {
            raw_mode(tomoai_core::reference_floor_ordinals::MAX_INPUT, |b| {
                tomoai_core::reference_floor_ordinals::review_acquired_floor_ordinals(
                    b,
                    std::path::Path::new(&args[2]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"review-acquired-floor-ordinals --source-root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("review-reference-structural-grid") {
        let c = if args.len() == 5 && args[1] == "--source-dir" && args[3] == "--source-root" {
            raw_mode(tomoai_core::reference_structural_grid::MAX_INPUT, |b| {
                tomoai_core::reference_structural_grid::review_structural_grid(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"review-reference-structural-grid --source-dir ABS --source-root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-source-glazing-loggia-family") {
        let c = if args.len() == 3 && args[1] == "--source-root" {
            raw_mode(tomoai_core::reference_loggia_family::MAX_INPUT, |b| {
                tomoai_core::reference_loggia_family::prepare_glazing_loggia_family(
                    b,
                    std::path::Path::new(&args[2]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-source-glazing-loggia-family --source-root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-source-glazing-loggia-family") {
        let c = if args.len() == 9
            && args[1] == "--source-root"
            && args[3] == "--native-cli"
            && args[5] == "--native-sha256"
            && args[7] == "--out"
        {
            raw_mode(tomoai_core::reference_loggia_family::MAX_INPUT, |b| {
                tomoai_core::reference_runner::run_source_glazing_loggia_family(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    args[6].to_str().unwrap_or(""),
                    std::path::Path::new(&args[8]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-source-glazing-loggia-family --source-root ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-reference-input") {
        let c = if args.len() == 3 && args[1] == "--attachment-root" {
            raw_mode(tomoai_core::reference_input::MAX_INPUT, |b| {
                tomoai_core::reference_input::prepare_reference_input(
                    b,
                    std::path::Path::new(&args[2]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-reference-input --attachment-root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("skill") {
        let c = if args.len() == 2 {
            match tomoai_core::reference_skill::load_skill(args[1].to_str().unwrap_or("")) {
                Ok(v) => emit(&v, 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"skill reference-architecture-modeling"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("review-acquired-image-roi") {
        let c = if args.len() == 3 && args[1] == "--source-dir" {
            raw_mode(tomoai_core::reference_image_roi::MAX_ROI_INPUT, |b| {
                tomoai_core::reference_image_roi::review_acquired_image_roi(
                    b,
                    std::path::Path::new(&args[2]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"review-acquired-image-roi --source-dir ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("derive-acquired-image-roi") {
        let c = if args.len() == 5 && args[1] == "--source-dir" && args[3] == "--out" {
            raw_mode(tomoai_core::reference_image_roi::MAX_ROI_INPUT, |b| {
                tomoai_core::reference_image_roi::derive_acquired_image_roi(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"derive-acquired-image-roi --source-dir ABS --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("review-acquired-reference-roles") {
        let c = if args.len() == 3 && args[1] == "--source-root" {
            raw_mode(256 * 1024, |b| {
                tomoai_core::reference_role_selection::review_acquired_reference_roles(
                    b,
                    std::path::Path::new(&args[2]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"review-acquired-reference-roles --source-root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("review-acquired-reference-details") {
        let c = if args.len() == 5 && args[1] == "--source-root" && args[3] == "--image" {
            raw_mode(tomoai_core::acquired_reference_concept::MAX_INPUT, |b| {
                tomoai_core::acquired_reference_concept::review_acquired_reference_details(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"review-acquired-reference-details --source-root ABS --image ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-acquired-reference-concept") {
        let c = if args.len() == 5 && args[1] == "--source-root" && args[3] == "--image" {
            raw_mode(tomoai_core::acquired_reference_concept::MAX_INPUT, |b| {
                tomoai_core::acquired_reference_concept::prepare_acquired_concept(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-acquired-reference-concept --source-root ABS --image ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-acquired-reference-concept") {
        let c = if args.len() == 11
            && args[1] == "--source-root"
            && args[3] == "--image"
            && args[5] == "--native-cli"
            && args[7] == "--native-sha256"
            && args[9] == "--out"
        {
            raw_mode(tomoai_core::acquired_reference_concept::MAX_INPUT, |b| {
                tomoai_core::acquired_reference_concept::run_acquired_concept(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                    std::path::Path::new(&args[6]),
                    args[8].to_str().ok_or_else(|| {
                        Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                    })?,
                    std::path::Path::new(&args[10]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"run-acquired-reference-concept --source-root ABS --image ABS --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("admit-local-reference-source") {
        let c = if args.len() == 5 && args[1] == "--file" && args[3] == "--out" {
            raw_mode(256 * 1024, |b| {
                tomoai_core::public_source_acquisition::admit_local_source(
                    b,
                    std::path::Path::new(&args[2]),
                    std::path::Path::new(&args[4]),
                )
            })
        } else {
            emit(
                &json!({"ok":false,"message":"admit-local-reference-source --file ABS --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("derive-acquired-pdf-text") {
        let c = if args.len() == 7
            && args[1] == "--source-dir"
            && args[3] == "--pdftotext"
            && args[5] == "--sha256"
        {
            match tomoai_core::public_source_acquisition::derive_acquired_pdf_text(
                std::path::Path::new(&args[2]),
                std::path::Path::new(&args[4]),
                args[6].to_str().unwrap_or(""),
            ) {
                Ok(v) => emit(&v, 0),
                Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
            }
        } else {
            emit(
                &json!({"ok":false,"message":"derive-acquired-pdf-text --source-dir ABS --pdftotext ABS --sha256 SHA"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("prepare-acquired-reference-ledger") {
        let c = if args.len() == 3 && args[1] == "--source-root" {
            raw_mode(
                tomoai_core::public_source_acquisition::MAX_ACQUISITION_INPUT,
                |b| {
                    tomoai_core::public_source_acquisition::prepare_acquired_ledger(
                        b,
                        std::path::Path::new(&args[2]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"prepare-acquired-reference-ledger --source-root ABS"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-public-source-acquisition") {
        let c = if args.len() == 9
            && args[1] == "--curl"
            && args[3] == "--curl-sha256"
            && args[5] == "--approve-disclosure-sha256"
            && args[7] == "--out"
        {
            raw_mode(
                tomoai_core::public_source_acquisition::MAX_ACQUISITION_INPUT,
                |b| {
                    tomoai_core::public_source_acquisition::run_source_acquisition(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        args[6].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid approval SHA")
                        })?,
                        std::path::Path::new(&args[8]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-public-source-acquisition --curl ABS --curl-sha256 SHA --approve-disclosure-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-public-source-links") {
        let c = if args.len() == 7
            && args[1] == "--curl"
            && args[3] == "--curl-sha256"
            && args[5] == "--approve-disclosure-sha256"
        {
            raw_mode(
                tomoai_core::reference_public_discovery::MAX_DISCOVERY_INPUT,
                |b| {
                    tomoai_core::reference_public_discovery::run_public_source_links(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        args[6].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid approval SHA")
                        })?,
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-public-source-links --curl ABS --curl-sha256 SHA --approve-disclosure-sha256 SHA"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("acquire-openverse-retained-image-local") {
        let result = (|| -> tomoai_core::types::Result<serde_json::Value> {
            if args.len() != 14
                || args[1] != "--search-dir"
                || args[3] != "--receipt-sha256"
                || args[5] != "--lead-id"
                || args[7] != "--curl"
                || args[9] != "--curl-sha256"
                || args[11] != "--out"
                || args[13] != "--allow-public-image"
            {
                return Err(Fault::new(ErrorCode::InvalidIntent,"acquire-openverse-retained-image-local --search-dir ABS --receipt-sha256 SHA --lead-id N --curl ABS --curl-sha256 SHA --out NEW --allow-public-image"));
            }
            let text = |i: usize| {
                args[i].to_str().ok_or_else(|| {
                    Fault::new(ErrorCode::InvalidIntent, "invalid image selection argument")
                })
            };
            let id = text(6)?
                .parse::<u16>()
                .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "invalid returned lead ID"))?;
            tomoai_core::reference_public_discovery::acquire_retained_openverse_image(
                std::path::Path::new(&args[2]),
                text(4)?,
                id,
                std::path::Path::new(&args[8]),
                text(10)?,
                std::path::Path::new(&args[12]),
            )
        })();
        std::process::exit(match result {
            Ok(v) => emit(&v, 0),
            Err(e) => emit(&json!({"ok":false,"code":e.code,"message":e.message}), 2),
        });
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-openverse-image-discovery") {
        let c = if (args.len() == 7 || (args.len() == 9 && args[7] == "--out"))
            && args[1] == "--curl"
            && args[3] == "--curl-sha256"
            && args[5] == "--approve-disclosure-sha256"
        {
            raw_mode(
                tomoai_core::reference_public_discovery::MAX_DISCOVERY_INPUT,
                |b| {
                    use tomoai_core::reference_public_discovery as discovery;
                    let curl = std::path::Path::new(&args[2]);
                    let pin = args[4].to_str().ok_or_else(|| {
                        Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                    })?;
                    let approve = args[6].to_str().ok_or_else(|| {
                        Fault::new(ErrorCode::InvalidIntent, "invalid approval SHA")
                    })?;
                    if args.len() == 9 {
                        discovery::run_openverse_images_retained(
                            b,
                            curl,
                            pin,
                            approve,
                            std::path::Path::new(&args[8]),
                        )
                    } else {
                        discovery::run_openverse_images(b, curl, pin, approve)
                    }
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-openverse-image-discovery --curl ABS --curl-sha256 SHA --approve-disclosure-sha256 SHA [--out NEW]"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-public-reference-discovery") {
        let c = if args.len() == 7
            && args[1] == "--curl"
            && args[3] == "--curl-sha256"
            && args[5] == "--approve-disclosure-sha256"
        {
            raw_mode(
                tomoai_core::reference_public_discovery::MAX_DISCOVERY_INPUT,
                |b| {
                    tomoai_core::reference_public_discovery::run_public_discovery(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        args[6].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid approval SHA")
                        })?,
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-public-reference-discovery --curl ABS --curl-sha256 SHA --approve-disclosure-sha256 SHA"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-drawing-type-witness") {
        let c = if args.len() == 7
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
        {
            raw_mode(
                tomoai_core::drawing_annotation::MAX_DRAWING_ANNOTATION_BYTES,
                |b| {
                    tomoai_core::reference_runner::run_drawing_type_witness(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        std::path::Path::new(&args[6]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-drawing-type-witness --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-visual-roof-variant") {
        let c = if args.len() == 7
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
        {
            raw_mode(
                tomoai_core::reference_roof_variant::MAX_ROOF_VARIANT_BYTES,
                |b| {
                    tomoai_core::reference_runner::run_visual_roof_variant(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        std::path::Path::new(&args[6]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-visual-roof-variant --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-evidence-reference-concept") {
        let c = if args.len() == 7
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
        {
            raw_mode(
                tomoai_core::evidence_reference_concept::MAX_EVIDENCE_CONCEPT_BYTES,
                |b| {
                    tomoai_core::reference_runner::run_evidence_reference_concept(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        std::path::Path::new(&args[6]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-evidence-reference-concept --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-source-variant") {
        let c = if args.len() == 7
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
        {
            raw_mode(
                tomoai_core::reference_source_variant::MAX_SOURCE_VARIANT_BYTES,
                |b| {
                    tomoai_core::reference_runner::run_source_selected_variant(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary SHA")
                        })?,
                        std::path::Path::new(&args[6]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-source-variant --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-image-concept") {
        let c = if args.len() == 7
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
        {
            raw_mode(
                tomoai_core::reference_session::MAX_REFERENCE_SESSION_BYTES,
                |b| {
                    tomoai_core::reference_runner::run_reference_image_concept(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().unwrap_or(""),
                        std::path::Path::new(&args[6]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-image-concept --native-cli ABS --native-sha256 SHA --out NEW"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.first().and_then(|s| s.to_str()) == Some("run-reference-isolated") {
        let c = if args.len() == 7
            && args[1] == "--native-cli"
            && args[3] == "--native-sha256"
            && args[5] == "--out"
        {
            raw_mode(
                tomoai_core::reference_session::MAX_REFERENCE_SESSION_BYTES,
                |b| {
                    tomoai_core::reference_runner::run_reference_isolated(
                        b,
                        std::path::Path::new(&args[2]),
                        args[4].to_str().ok_or_else(|| {
                            Fault::new(ErrorCode::InvalidIntent, "invalid binary hash")
                        })?,
                        std::path::Path::new(&args[6]),
                    )
                },
            )
        } else {
            emit(
                &json!({"ok":false,"message":"run-reference-isolated --native-cli <absolute> --native-sha256 <sha256> --out <new absolute directory>"}),
                2,
            )
        };
        std::process::exit(c);
    }
    if args.len() > 1 {
        std::process::exit(emit(&bad_request(), 2));
    }
    let code = match args.first().map(|s| s.to_str().unwrap_or("<invalid>")) {
        Some("mcp") => {
            tomoai_core::mcp::serve(io::stdin().lock(), io::stdout().lock()).unwrap_or(1)
        }
        Some("goal") => json_mode(run_goal_request, bad_goal_request),
        Some("move") => json_mode(run_move_request, bad_move_request),
        Some("opening") => json_mode(run_opening_request, bad_opening_request),
        Some("workflow") => json_mode(run_workflow_request, bad_workflow_request),
        Some("report") => json_mode(run_delivery_request, bad_delivery_request),
        Some("review") => json_mode(run_model_review_request, bad_model_review_request),
        Some("estimate-local-facade-planes") => raw_mode(
            tomoai_core::local_facade_planes::MAX_LOCAL_PLANE_BYTES,
            tomoai_core::local_facade_planes::estimate_planes,
        ),
        Some("review-local-reference-perception") => raw_mode(
            tomoai_core::reference_provider::MAX_OBSERVATION_BYTES,
            tomoai_core::reference_provider::review_local_perception,
        ),
        Some("audit-reference-frame-numeric-ledger") => raw_mode(
            12 * 1024 * 1024,
            tomoai_core::reference_numeric_ledger::audit_reference_frame,
        ),
        Some("review-reference-numeric-ledger") => raw_mode(
            tomoai_core::reference_numeric_ledger::MAX_NUMERIC_LEDGER_BYTES,
            tomoai_core::reference_numeric_ledger::review_numeric_ledger,
        ),
        Some("prepare-public-source-links") => raw_mode(
            tomoai_core::reference_public_discovery::MAX_DISCOVERY_INPUT,
            tomoai_core::reference_public_discovery::prepare_public_source_links,
        ),
        Some("prepare-openverse-image-discovery") => raw_mode(
            tomoai_core::reference_public_discovery::MAX_DISCOVERY_INPUT,
            tomoai_core::reference_public_discovery::prepare_openverse_images,
        ),
        Some("prepare-public-reference-discovery") => raw_mode(
            tomoai_core::reference_public_discovery::MAX_DISCOVERY_INPUT,
            tomoai_core::reference_public_discovery::prepare_public_discovery,
        ),
        Some("prepare-reference-source-variant") => raw_mode(
            tomoai_core::reference_source_variant::MAX_SOURCE_VARIANT_BYTES,
            tomoai_core::reference_source_variant::prepare_source_variant,
        ),
        Some("review-local-roof-silhouette") => raw_mode(
            tomoai_core::local_roof_silhouette::MAX_ROOF_SILHOUETTE_BYTES,
            tomoai_core::local_roof_silhouette::review_roof_silhouette,
        ),
        Some("prepare-reference-roof-variant") => raw_mode(
            tomoai_core::reference_roof_variant::MAX_ROOF_VARIANT_BYTES,
            tomoai_core::reference_roof_variant::prepare_roof_variant,
        ),
        Some("review-reference-camera") => raw_mode(
            tomoai_core::reference_session::MAX_REFERENCE_SESSION_BYTES,
            tomoai_core::reference_camera::review_reference_camera,
        ),
        Some("review-drawing-annotations") => raw_mode(
            tomoai_core::drawing_annotation::MAX_DRAWING_ANNOTATION_BYTES,
            tomoai_core::drawing_annotation::review_drawing_annotations,
        ),
        Some("prepare-evidence-reference-concept") => raw_mode(
            tomoai_core::evidence_reference_concept::MAX_EVIDENCE_CONCEPT_BYTES,
            tomoai_core::evidence_reference_concept::prepare_evidence_concept,
        ),
        Some("desktop-session") => raw_mode(
            tomoai_core::desktop_session::MAX_INPUT,
            tomoai_core::desktop_session::review,
        ),
        Some("desktop-plan") => raw_mode(
            tomoai_core::desktop_plan::MAX_INPUT,
            tomoai_core::desktop_plan::review,
        ),
        Some("review-provider-usage") => raw_mode(
            tomoai_core::provider_usage::MAX_INPUT,
            tomoai_core::provider_usage::review,
        ),
        Some("prepare-parametric-wall-blueprint") => raw_mode(
            tomoai_core::parametric_wall_blueprint::MAX_INPUT,
            tomoai_core::parametric_wall_blueprint::prepare,
        ),
        Some("prepare-public-source-acquisition") => raw_mode(
            tomoai_core::public_source_acquisition::MAX_ACQUISITION_INPUT,
            tomoai_core::public_source_acquisition::prepare_source_acquisition,
        ),
        Some("prepare-reference-perception") => raw_mode(
            256 * 1024,
            tomoai_core::reference_provider::prepare_perception,
        ),
        Some("review-reference-perception") => raw_mode(
            tomoai_core::reference_provider::MAX_OBSERVATION_BYTES,
            tomoai_core::reference_provider::review_perception,
        ),
        Some("plan-reference") => raw_mode(
            tomoai_core::reference_session::MAX_REFERENCE_SESSION_BYTES,
            tomoai_core::reference_session::plan_reference_session,
        ),
        Some("review-facade") => raw_mode(
            tomoai_core::facade_observation::MAX_FACADE_BYTES,
            tomoai_core::facade_observation::review_facade,
        ),
        Some("review-roof-grid") => raw_mode(
            tomoai_core::roof_evidence::MAX_ROOF_GRID_BYTES,
            tomoai_core::roof_evidence::review_roof_grid,
        ),
        Some("prepare-assembly") => raw_mode(
            tomoai_core::architectural_assembly::MAX_ASSEMBLY_BYTES,
            tomoai_core::architectural_assembly::prepare_assembly,
        ),
        Some("prepare-isolated") => raw_mode(
            tomoai_core::isolated_draft_request::MAX_PREPARE_BYTES,
            tomoai_core::isolated_draft_request::run_isolated_draft_prepare,
        ),
        Some("native-review") => raw_mode(
            tomoai_core::native_review_view::MAX_NATIVE_REVIEW_BYTES,
            tomoai_core::native_review_view::run_native_review,
        ),
        Some("ask") => raw_mode(MAX_INPUT_BYTES, |b| {
            let input = std::str::from_utf8(b).map_err(|_| {
                Fault::new(ErrorCode::InvalidIntent, "请输入UTF-8建筑愿望或明确操作")
            })?;
            Ok(tomoai_core::ask::ask(input))
        }),
        Some("optimize") => raw_mode(MAX_INPUT_BYTES, |b| {
            let s = std::str::from_utf8(b)
                .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "优化条件必须为UTF-8 JSON"))?;
            let r = tomoai_core::optimization_evidence::parse_optimization(s)?;
            tomoai_core::optimization::optimize_column_grid(&r)
        }),

        // Raw source bytes only: no implicit file, path, URL or geometry access.
        Some("osm-site-review") => raw_mode(
            MAX_INPUT_BYTES,
            tomoai_core::osm_site_request::parse_osm_site_request,
        ),
        Some("osm-inventory") => raw_mode(2 * 1024 * 1024, inventory_osm),
        Some("cad-review") => raw_mode(
            tomoai_core::cad_reference_request::MAX_CAD_REFERENCE_REQUEST_BYTES,
            tomoai_core::cad_reference_request::run_cad_user_review_request,
        ),
        Some("cad-reference") => raw_mode(
            tomoai_core::cad_reference_request::MAX_CAD_REFERENCE_REQUEST_BYTES,
            tomoai_core::cad_reference_request::run_cad_reference_request,
        ),
        Some("dxf-component-draft") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_component_draft::run_draft_request,
        ),
        Some("dxf-source-level-tables") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_level_tables::run_level_table_request,
        ),
        Some("dxf-roof-beam-material") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_roof::run_roof_beam_material_request,
        ),
        Some("dxf-roof-beams") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_roof::run_roof_beams_request,
        ),
        Some("dxf-roof-columns") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_roof::run_roof_columns_request,
        ),
        Some("dxf-source-roof") => {
            raw_mode(1024 * 1024, tomoai_core::dxf_source_roof::run_roof_request)
        }
        Some("dxf-source-wall-hosts") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_wall_hosts::run_wall_request,
        ),
        Some("dxf-source-replacement-case-export") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_progressive_append::run_case_successor_export,
        ),
        Some("dxf-source-replacement-catalog-prepare") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_progressive_append::run_replacement_catalog_prepare,
        ),
        Some("dxf-source-replacement-catalog-apply") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_progressive_append::run_replacement_catalog_apply,
        ),
        Some("dxf-source-replacement-prepare") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_progressive_append::run_replacement_prepare,
        ),
        Some("dxf-source-replacement-apply") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_progressive_append::run_replacement_apply,
        ),
        Some("dxf-progressive-append") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_progressive_append::run_append_request,
        ),
        Some("dxf-reconstruct-case") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_reconstruct_case::run_reconstructed_case_request,
        ),
        Some("dxf-case-vertical-draft") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_case_pipeline::run_case_vertical_draft,
        ),
        Some("dxf-case-registration-resume") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_case_pipeline::resume_case_registration,
        ),
        Some("dxf-case-envelope-plan") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_case_envelope::run_envelope_plan_request,
        ),
        Some("dxf-source-vertical-datums") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_vertical_datums::run_vertical_datum_request,
        ),
        Some("dxf-case-horizontal-plan") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_case_horizontal::run_horizontal_plan_request,
        ),
        Some("dxf-sheet-registration") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_sheet_registration::run_registration_request,
        ),
        Some("dxf-spatial-roi") => raw_mode(
            MAX_INPUT_BYTES,
            tomoai_core::dxf_spatial_roi_candidates::run_request,
        ),
        Some("dxf-register-source-families") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_family_register::run_registered_source_family_request,
        ),
        Some("dxf-source-family-stage-receipt") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_source_family_stage::run_source_family_stage_receipt,
        ),
        Some("dxf-stair-railing-source") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_stair_railing_source::run_source_request,
        ),
        Some("dxf-semantic-inventory") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_semantic_inventory::run_inventory_request,
        ),
        Some("dxf-reference-collection") => raw_mode(
            1024 * 1024,
            tomoai_core::dxf_reference_collection::run_collection_request,
        ),
        Some("cad-diagnostic") => raw_mode(32 * 1024 * 1024, |b| assess_cad_diagnostic(b, None)),
        Some("source-receipt") => raw_mode(MAX_INPUT_BYTES, |b| {
            let s = std::str::from_utf8(b)
                .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "source receipt is not UTF-8"))?;
            let receipt = parse_source_receipt(s)?;
            let status = verify_supplied_bytes(&receipt, None)?;
            Ok(json!({"receipt":receipt,"byteCheck":status,"authority":false}))
        }),
        None | Some("plan") => json_mode(run_request, bad_request),
        _ => emit(&bad_request(), 2),
    };
    std::process::exit(code)
}
