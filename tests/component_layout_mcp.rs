//! Real MCP subprocess test; a generic conceptual layout, not an agent benchmark.
use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn rect(o: [i64; 3], s: [i64; 3]) -> Value {
    json!({"origin_mm":o,"size_mm":s})
}
fn request() -> Value {
    let part = |k: &str, role: &str, m: &str, o, s| json!({"key":k,"role":role,"material":m,"rect":rect(o,s),"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Unmeasured test concept."});
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"reading-gallery","evidence":{"kind":"explicit_concept"},"materials":[{"key":"timber","rgb":[180,144,108]},{"key":"paint","rgb":[230,230,227]}],"prototypes":[{"key":"alcove","extent_mm":[2000,1200,2000],"parts":[part("base","floor","timber",[0,0,0],[2000,1200,100]),part("left","wall","paint",[0,0,100],[100,1200,1900]),part("right","wall","paint",[1900,0,100],[100,1200,1900])],"protected_voids":[rect([100,0,100],[1800,1200,1900])]}],"instances":[{"key":"west","prototype":"alcove","group":"reading-deck","origin_mm":[0,0,0]},{"key":"east","prototype":"alcove","group":"reading-deck","origin_mm":[2000,0,0]}]})
}
fn call(id: u32, a: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"tomoai_prepare_component_layout","arguments":a}})
}
#[test]
fn actual_mcp_layout_with_protected_voids_and_separate_provenance() {
    let r = request();
    let mut collision = r.clone();
    collision["instances"][1]["origin_mm"][0] = json!(1999);
    let mut injected = r.clone();
    injected["commands"] = json!([{"type":"box"}]);
    let mut photo = r.clone();
    photo["evidence"] =
        json!({"kind":"declared_photo","source_id":"archive-capture","sha256":"b".repeat(64)});
    photo["prototypes"][0]["parts"][0]["basis"] = json!("reference_image_estimate");
    let mut wrong_units = r.clone();
    wrong_units["units"] = json!("m");
    let mut blocked = r.clone();
    blocked["prototypes"][0]["protected_voids"][0]["origin_mm"][0] = json!(99);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"layout-gate","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        call(3, r),
        call(4, collision),
        call(5, injected),
        call(6, photo),
        call(7, wrong_units),
        call(8, blocked),
    ];
    let mut p = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut input = p.stdin.take().unwrap();
        for f in frames {
            writeln!(input, "{f}").unwrap();
        }
    }
    let out = p.wait_with_output().unwrap();
    assert!(out.status.success());
    let rows = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    let get = |id: u64| rows.iter().find(|r| r["id"] == id).unwrap();
    let catalog = get(2)["result"]["tools"].as_array().unwrap();
    let entry = catalog
        .iter()
        .find(|r| r["name"] == "tomoai_prepare_component_layout")
        .unwrap();
    assert_eq!(entry["inputSchema"]["additionalProperties"], false);
    let planned = &get(3)["result"]["structuredContent"];
    assert_eq!(get(3)["result"]["isError"], false);
    assert_eq!(planned["world_components"].as_array().unwrap().len(), 6);
    assert_eq!(
        planned["document_manifest_template"]["bindings"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(planned["document_manifest_template"]["checkpoint_sha256"].is_null());
    assert_eq!(planned["actual_geometry_generated"], false);
    assert_eq!(get(4)["result"]["isError"], true);
    assert!(get(4)["result"]["structuredContent"]["message"]
        .as_str()
        .unwrap()
        .contains("overlap"));
    assert_eq!(get(5)["result"]["isError"], true);
    assert_eq!(
        get(6)["result"]["structuredContent"]["evidence"]["state"],
        "declared_only"
    );
    assert_eq!(get(7)["result"]["isError"], true);
    assert_eq!(get(8)["result"]["isError"], true);
}
