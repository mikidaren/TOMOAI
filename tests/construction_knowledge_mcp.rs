//! Actual separate local stdio processes: no provider, network, or book data.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
const PIN: &str = "034da6e5e64b6605517d4198a927eba25753a83924a8e12e65068ddad39f4323";
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("benchmarks/construction-knowledge/synthetic-knowledge.jsonl")
        .canonicalize()
        .unwrap()
}
struct Harness {
    p: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}
impl Harness {
    fn start(review: bool) -> Self {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
        if review {
            c.arg("construction-knowledge-mcp")
                .arg("--library")
                .arg(fixture())
                .args(["--library-sha256", PIN]);
        } else {
            c.arg("mcp");
        }
        let mut p = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = p.stdin.take().unwrap();
        let stdout = BufReader::new(p.stdout.take().unwrap());
        Self { p, stdin, stdout }
    }
    fn frame(&mut self, v: Value) {
        writeln!(self.stdin, "{}", v).unwrap();
        self.stdin.flush().unwrap();
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.frame(json!({"jsonrpc":"2.0","id":11,"method":method,"params":params}));
        let mut s = String::new();
        assert!(self.stdout.read_line(&mut s).unwrap() > 0);
        serde_json::from_str(&s).unwrap()
    }
    fn init(&mut self) {
        assert!(self.rpc("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}))["result"].is_object());
        self.frame(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":args}))
    }
    fn lookup(&mut self, tag: &str) -> Value {
        self.call("tomoai_lookup_construction_knowledge",json!({"schema":"tomoai.construction-knowledge-query/1","system":"structure","assembly_type":"seated-joint","tags":[tag],"roles":[],"top_k":1}))
    }
}
impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.p.kill();
        let _ = self.p.wait();
    }
}
#[test]
fn real_local_stdio_review_never_exposes_tools_to_normal_mcp_and_pins_handles() {
    let mut m = Harness::start(true);
    let mut n = Harness::start(true);
    m.init();
    n.init();
    let list = m.rpc("tools/list", json!({}));
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 2);
    let a = m.lookup("seat-demo");
    assert_eq!(a["result"]["isError"], false);
    let h = &a["result"]["structuredContent"]["hits"][0]["handle"];
    let r = m.call(
        "tomoai_review_construction_knowledge_card",
        json!({"handle":h}),
    );
    assert_eq!(
        r["result"]["structuredContent"]["card"]["source"]["printed_page"],
        "Fixture sheet A1"
    );
    let b = n.lookup("seat-demo");
    assert_ne!(h, &b["result"]["structuredContent"]["hits"][0]["handle"]);
    assert_eq!(
        n.call(
            "tomoai_review_construction_knowledge_card",
            json!({"handle":h})
        )["result"]["structuredContent"]["code"],
        "stale"
    );
    let mut ordinary = Harness::start(false);
    ordinary.init();
    let l = ordinary.rpc("tools/list", json!({}));
    assert!(!l["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "tomoai_lookup_construction_knowledge"
            || t["name"] == "tomoai_review_construction_knowledge_card"));
    assert_eq!(
        ordinary.call(
            "tomoai_review_construction_knowledge_card",
            json!({"handle":h})
        )["error"]["code"],
        -32602
    );
}
#[test]
fn wrong_pin_has_no_stdio_protocol_output() {
    let o = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("construction-knowledge-mcp")
        .arg("--library")
        .arg(fixture())
        .arg("--library-sha256")
        .arg("0".repeat(64))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("stale"));
}
