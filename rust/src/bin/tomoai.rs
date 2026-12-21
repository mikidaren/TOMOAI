use std::io::{self, Read, Write};
use tomoai_core::request::{
    bad_goal_request, bad_move_request, bad_opening_request, bad_request, bad_workflow_request,
    run_goal_request, run_move_request, run_opening_request, run_request, run_workflow_request,
    strict_json, MAX_INPUT_BYTES,
};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next();
    if arg.as_ref().is_some_and(|s| s == "mcp") && args.len() == 0 {
        let code = tomoai_core::mcp::serve(io::stdin().lock(), io::stdout().lock()).unwrap_or(1);
        std::process::exit(code);
    }
    if arg.as_ref().is_some_and(|s| s == "goal") && args.len() == 0 {
        let mut bytes = Vec::new();
        let (result, code) = match io::stdin()
            .take((MAX_INPUT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => match strict_json(&bytes) {
                Ok(v) => run_goal_request(v),
                Err(_) => (bad_goal_request(), 2),
            },
            Err(_) => (bad_goal_request(), 2),
        };
        let mut out = io::stdout().lock();
        if serde_json::to_writer(&mut out, &result).is_err() || writeln!(out).is_err() {
            std::process::exit(1);
        }
        std::process::exit(code);
    }
    if arg.as_ref().is_some_and(|s| s == "move") && args.len() == 0 {
        let mut bytes = Vec::new();
        let (result, code) = match io::stdin()
            .take((MAX_INPUT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => match strict_json(&bytes) {
                Ok(v) => run_move_request(v),
                Err(_) => (bad_move_request(), 2),
            },
            Err(_) => (bad_move_request(), 2),
        };
        let mut out = io::stdout().lock();
        if serde_json::to_writer(&mut out, &result).is_err() || writeln!(out).is_err() {
            std::process::exit(1);
        }
        std::process::exit(code);
    }
    if arg.as_ref().is_some_and(|s| s == "opening") && args.len() == 0 {
        let mut bytes = Vec::new();
        let (result, code) = match io::stdin()
            .take((MAX_INPUT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => match strict_json(&bytes) {
                Ok(v) => run_opening_request(v),
                Err(_) => (bad_opening_request(), 2),
            },
            Err(_) => (bad_opening_request(), 2),
        };
        let mut out = io::stdout().lock();
        if serde_json::to_writer(&mut out, &result).is_err() || writeln!(out).is_err() {
            std::process::exit(1);
        }
        std::process::exit(code);
    }
    if arg.as_ref().is_some_and(|s| s == "workflow") && args.len() == 0 {
        let mut bytes = Vec::new();
        let (result, code) = match io::stdin()
            .take((MAX_INPUT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => match strict_json(&bytes) {
                Ok(v) => run_workflow_request(v),
                Err(_) => (bad_workflow_request(), 2),
            },
            Err(_) => (bad_workflow_request(), 2),
        };
        let mut out = io::stdout().lock();
        if serde_json::to_writer(&mut out, &result).is_err() || writeln!(out).is_err() {
            std::process::exit(1);
        }
        std::process::exit(code);
    }
    let (result, code) = if args.next().is_some() || arg.as_ref().is_some_and(|s| s != "plan") {
        (bad_request(), 2)
    } else {
        let mut bytes = Vec::new();
        match io::stdin()
            .take((MAX_INPUT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => match strict_json(&bytes) {
                Ok(value) => run_request(value),
                Err(_) => (bad_request(), 2),
            },
            Err(_) => (bad_request(), 2),
        }
    };
    let mut out = io::stdout().lock();
    if serde_json::to_writer(&mut out, &result).is_err() || writeln!(out).is_err() {
        std::process::exit(1);
    }
    std::process::exit(code);
}
