//! Real subprocess transports over actual frozen native artifacts.
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn invoke(mode: &str, input: &[u8]) -> (i32, Vec<Value>) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = c.stdin.take().unwrap().write_all(input) {
        assert!(
            mode == "mcp"
                && input.len() > 65536
                && matches!(
                    e.kind(),
                    std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
                ),
            "unexpected stdin failure: {e}"
        );
    }
    let o = c.wait_with_output().unwrap();
    let rows = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    (o.status.code().unwrap(), rows)
}
fn sha(b: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for x in Sha256::digest(b) {
        write!(&mut s, "{x:02x}").unwrap();
    }
    s
}
fn review(v: &Value) -> Value {
    let (code, out) = invoke("native-review", &serde_json::to_vec(v).unwrap());
    assert_eq!(code, 0, "{out:?}");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0]["live_authoring_authorized"], false);
    assert_eq!(out[0]["automatic_replay_allowed"], false);
    out[0].clone()
}
const CONTEXT: &str = include_str!("../benchmarks/results/hst1-host-context/cli.json");
const COMPONENT: &str =
    include_str!("../benchmarks/results/hst3-component-review/grid.status.json");
#[test]
fn context_and_component_actual_cli_and_mcp_review_are_read_only() {
    let context = json!({"kind":"explicit_context","report":CONTEXT,"report_sha256":sha(CONTEXT.as_bytes()),"revision":1,"entity_ids":["marseille-osm-concept-prism"]});
    let component = json!({"kind":"component","status":COMPONENT,"status_sha256":sha(COMPONENT.as_bytes()),"archive":null,"archive_sha256":null});
    let ctx = review(&context);
    assert_eq!(ctx["facts"]["explicit_entity_count"], 1);
    assert_eq!(ctx["state"], "explicit_kernel_context");
    let component_view = review(&component);
    assert_eq!(component_view["state"], "component_report_only");
    assert_eq!(component_view["facts"]["grid_cells"], 15);
    assert_eq!(component_view["next_review"], "supply_original_archive");
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_review_native_evidence","arguments":context}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_review_native_evidence","arguments":component}}),
    ];
    let msg = frames.iter().map(|x| format!("{x}\n")).collect::<String>();
    let (code, rows) = invoke("mcp", msg.as_bytes());
    assert_eq!(code, 0);
    assert_eq!(rows.len(), 3);
    for (row, want) in [(&rows[1], ctx), (&rows[2], component_view)] {
        assert_eq!(row["result"]["isError"], false);
        assert_eq!(
            serde_json::from_str::<Value>(row["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap(),
            want
        );
    }
    let bad = json!({"kind":"component","status":COMPONENT,"status_sha256":sha(COMPONENT.as_bytes()),"archive":null,"archive_sha256":null,"authoring":true});
    assert_eq!(
        invoke("native-review", &serde_json::to_vec(&bad).unwrap()).0,
        2
    );
}
#[test]
fn actual_durable_native_receipts_are_not_live_edits_or_retries() {
    const TERM: &str = include_str!("../benchmarks/results/hst2-native-status/terminal.json");
    const OK: &str = include_str!("../benchmarks/results/hst2-native-status/committed.json");
    const UNK: &str = include_str!("../benchmarks/results/hst2-native-status/unknown.json");
    let t: Value = serde_json::from_str(TERM).unwrap();
    let b = t["base_bytes"].as_str().unwrap();
    let r = t["request_bytes"].as_str().unwrap();
    #[derive(Serialize)]
    struct Start<'a> {
        schema: &'static str,
        base_bytes: &'a str,
        request_bytes: &'a str,
    }
    let m = serde_json::to_string(&Start {
        schema: "tomo.cli.durable-request-started/1",
        base_bytes: b,
        request_bytes: r,
    })
    .unwrap();
    let request = |s: &str, t: Option<&str>| json!({"kind":"durable","base":b,"request":r,"marker":m,"status":s,"terminal":t,"base_sha256":sha(b.as_bytes()),"request_sha256":sha(r.as_bytes()),"marker_sha256":sha(m.as_bytes()),"status_sha256":sha(s.as_bytes()),"terminal_sha256":t.map(|x|sha(x.as_bytes()))});
    let committed = review(&request(OK, Some(TERM)));
    assert_eq!(committed["state"], "isolated_receipt_consistent");
    assert_eq!(committed["facts"]["changed_entity_count"], 2);
    let unknown = review(&request(UNK, None));
    assert_eq!(unknown["state"], "unknown_no_replay");
    assert_eq!(unknown["next_review"], "query_original_status_only");
    assert_eq!(unknown["automatic_replay_allowed"], false);
}
#[test]
fn actual_large_reviewed_cad_fixture_cli_never_claims_full_drawing() {
    const SOURCE: &str = include_str!("../benchmarks/wish/public-cad-followup/house-plan.dxf");
    const EXACT: &str = include_str!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const AUDIT: &str =
        include_str!("../benchmarks/results/hst4-dxf-source-audit/source-audit.json");
    const DELTA: &str =
        include_str!("../benchmarks/results/hst4-reviewed-v2/native-bundle-delta.json");
    let mut b: Value = serde_json::from_str(DELTA).unwrap();
    let exact: Value = serde_json::from_str(EXACT).unwrap();
    b["source_utf8"] = json!(SOURCE);
    b["source_audit"] = serde_json::from_str(AUDIT).unwrap();
    b["source_records"] = exact["report"]["source_records"].clone();
    let bundle = serde_json::to_string(&b).unwrap();
    assert_eq!(
        sha(bundle.as_bytes()),
        "3a308f3a5a9065e0ad3a3261d5f87bae4785591e746b1f988f33438ab559c285"
    );
    let v = json!({"kind":"reviewed_cad","source_utf8":SOURCE,"exact":EXACT,"audit":AUDIT,"bundle":bundle,"source_sha256":sha(SOURCE.as_bytes()),"exact_sha256":sha(EXACT.as_bytes()),"audit_sha256":sha(AUDIT.as_bytes()),"bundle_sha256":sha(bundle.as_bytes())});
    let out = review(&v);
    assert_eq!(out["state"], "reviewed_partial_cad_binding");
    assert_eq!(out["facts"]["admitted_fragments"], 441);
    assert_eq!(out["facts"]["omitted_source_records"], 67);
    assert_eq!(out["facts"]["omitted_session_segments"], 1);
    assert_eq!(out["next_review"], "inspect_source_omissions");
    assert_eq!(
        out["facts"]["raw_occurrence_import_eligibility_verified"],
        false
    );
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}});
    let initialized = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let frame = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_review_native_evidence","arguments":v}});
    assert!(frame.to_string().len() > 65536);
    let (code, rows) = invoke(
        "mcp",
        format!("{init}\n{initialized}\n{frame}\n").as_bytes(),
    );
    assert_eq!(code, 2);
    assert_eq!(rows.last().unwrap()["error"]["code"], -32600);
    assert_eq!(rows.last().unwrap()["error"]["message"], "Frame too large");
}

#[test]
fn actual_native_refusal_does_not_present_an_edit() {
    const TERM: &str =
        include_str!("../benchmarks/results/hst2-native-status/refused-terminal.json");
    const STATUS: &str =
        include_str!("../benchmarks/results/hst2-native-status/refused-status.json");
    let terminal: Value = serde_json::from_str(TERM).unwrap();
    let base = terminal["base_bytes"].as_str().unwrap();
    let request = terminal["request_bytes"].as_str().unwrap();
    #[derive(Serialize)]
    struct Started<'a> {
        schema: &'static str,
        base_bytes: &'a str,
        request_bytes: &'a str,
    }
    let marker = serde_json::to_string(&Started {
        schema: "tomo.cli.durable-request-started/1",
        base_bytes: base,
        request_bytes: request,
    })
    .unwrap();
    assert_eq!(
        sha(marker.as_bytes()),
        "b0cf3db33696f051b7d885139962489911fe8f3b9e6da533f8e67515964a3672"
    );
    assert_eq!(
        sha(TERM.as_bytes()),
        "5b730b972ec8544b3d56a30f215c072a737db76c4af93e6982b260692524407a"
    );
    let r = review(
        &json!({"kind":"durable","base":base,"request":request,"marker":marker,"status":STATUS,"terminal":TERM,
       "base_sha256":sha(base.as_bytes()),"request_sha256":sha(request.as_bytes()),"marker_sha256":sha(marker.as_bytes()),"status_sha256":sha(STATUS.as_bytes()),"terminal_sha256":sha(TERM.as_bytes())}),
    );
    assert_eq!(r["state"], "isolated_refused_receipt");
    assert_eq!(r["next_review"], "inspect_refusal");
    assert_eq!(r["facts"]["changed_entity_count"], 0);
    assert!(r["facts"]["terminal_revision"].is_null());
}
#[test]
#[ignore = "requires actual native component archive"]
fn actual_bound_component_archive_cli_view_does_not_authorize_edit() {
    let p = std::env::var_os("TOMOAI_HST3_COMPONENT_ARCHIVE").expect("actual proof file");
    let archive = std::fs::read_to_string(p).unwrap();
    let digest = sha(archive.as_bytes());
    assert_eq!(
        digest,
        "a6469f02c81a09acb07e9a1e86f7a9c0d097b5a8c507d7859b2e464243b2ae43"
    );
    let r = review(
        &json!({"kind":"component","status":COMPONENT,"status_sha256":sha(COMPONENT.as_bytes()),"archive":archive,"archive_sha256":digest}),
    );
    assert_eq!(r["state"], "isolated_component_identity_bound");
    assert_eq!(r["facts"]["archive_bound"], true);
    assert_eq!(r["next_review"], "inspect_native_prepare");
}
