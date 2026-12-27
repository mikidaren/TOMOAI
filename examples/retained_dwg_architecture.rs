//! Operator-only local re-admission of an exact retained first CAD decision.
#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use std::path::Path;
    use tomoai_core::agent_loop::{run_retained_dwg_architecture, RetainedDwgArchitectureRequest};
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 10 || a[9] != "--allow-isolated-execution" {
        eprintln!("usage: retained_dwg_architecture RUN START_SEQUENCE START_SHA FINISH_SHA SOURCE SOURCE_SHA NATIVE NATIVE_SHA NEW_OUT --allow-isolated-execution");
        std::process::exit(2);
    }
    let r = run_retained_dwg_architecture(RetainedDwgArchitectureRequest {
        original_run: Path::new(&a[0]),
        first_started_sequence: a[1].parse().expect("START_SEQUENCE"),
        provider_started_sha256: &a[2],
        provider_finished_sha256: &a[3],
        source: Path::new(&a[4]),
        source_sha256: &a[5],
        native: Path::new(&a[6]),
        native_sha256: &a[7],
        out: Path::new(&a[8]),
        allow_isolated_execution: true,
    });
    match r {
        Ok(v) => {
            println!(
                "{}",
                serde_json::json!({"state":v["state"],"fault":v["fault"],"new_provider_calls":v["new_provider_calls"]})
            );
            if v["state"] != "retained_native_plan_verified" {
                std::process::exit(1);
            }
        }
        Err(e) => {
            eprintln!("{}", serde_json::to_string(&e).expect("fault"));
            std::process::exit(1);
        }
    }
}
#[cfg(target_arch = "wasm32")]
fn main() {}
