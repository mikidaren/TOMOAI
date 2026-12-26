use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn pdf(scan: bool) -> Vec<u8> {
    let stream = if scan {
        b"q 144 0 0 72 72 72 cm /Im0 Do Q\n".to_vec()
    } else {
        b"0.7 w 72 72 m 216 72 l 216 144 l 72 144 l h S\nBT /F1 12 Tf 72 156 Td (Scale 1:100) Tj ET\n".to_vec()
    };
    let page = if scan {
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 216] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
    } else {
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 216] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
    };
    let mut obj4 = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
    obj4.extend(stream);
    obj4.extend(b"endstream");
    let mut obj5 = if scan {
        b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 12 >>\nstream\n".to_vec()
    } else {
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()
    };
    if scan {
        obj5.extend([255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
        obj5.extend(b"\nendstream");
    }
    let objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        page.as_bytes().to_vec(),
        obj4,
        obj5,
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, obj) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend(obj);
        out.extend(b"\nendobj\n");
    }
    let x = out.len();
    out.extend(b"xref\n0 6\n0000000000 65535 f \n");
    for n in offsets {
        out.extend(format!("{n:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n").as_bytes());
    out
}
fn output(mut cmd: Command, input: Option<&[u8]>) -> Vec<u8> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut c = cmd.spawn().unwrap();
    if let Some(b) = input {
        c.stdin.take().unwrap().write_all(b).unwrap();
    }
    let o = c.wait_with_output().unwrap();
    assert!(
        o.status.success(),
        "{} {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    o.stdout
}
#[test]
#[ignore = "requires explicit operator local Poppler and TOMO3D carriers"]
fn actual_pdf_mcp_native_lines_and_scan_render() {
    let tool = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let cairo = tool("TOMOAI_PDF_CAIRO");
    let txt = tool("TOMOAI_PDF_TEXT");
    let native = tool("TOMOAI_PDF_NATIVE");
    let root = std::env::temp_dir().join(format!(
        "tomoai-pdf-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let vector = root.join("vector.pdf");
    let scan = root.join("scan.pdf");
    fs::write(&vector, pdf(false)).unwrap();
    fs::write(&scan, pdf(true)).unwrap();
    let vector_pin = hash(&vector);
    let scan_pin = hash(&scan);
    let cli = env!("CARGO_BIN_EXE_tomoai");
    let cp_pin = hash(&cairo);
    let text_pin = hash(&txt);
    let command = |op: &str, source: &Path, pin: &str| {
        let mut c = Command::new(cli);
        c.arg(op)
            .arg(source)
            .arg(pin)
            .arg("1")
            .arg(&cairo)
            .arg(&cp_pin)
            .arg(&txt)
            .arg(&text_pin);
        c
    };
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_local_pdf_drawing","arguments":{"operation":"inspect","offset":0,"limit":8}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"tomoai_local_pdf_drawing","arguments":{"operation":"prepare_lines","line_ids":[1,2,3,4],"scale_denominator":100}}}),
    ];
    let wire = frames
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let raw = output(
        command("local-pdf-drawing-mcp", &vector, &vector_pin),
        Some(wire.as_bytes()),
    );
    let replies = String::from_utf8(raw)
        .unwrap()
        .lines()
        .map(|x| serde_json::from_str::<Value>(x).unwrap())
        .collect::<Vec<_>>();
    assert!(replies[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["name"] == "tomoai_local_pdf_drawing"));
    let review = &replies[2]["result"]["structuredContent"];
    assert_eq!(review["line_count"], 4);
    assert!(review["text_excerpt"]
        .as_str()
        .unwrap()
        .contains("Scale 1:100"));
    let plan = &replies[3]["result"]["structuredContent"];
    assert_eq!(plan["scale_verified"], false);
    let batch = root.join("native.batch.json");
    fs::write(&batch, serde_json::to_vec(&plan["native_batch"]).unwrap()).unwrap();
    let cp = root.join("native.checkpoint.json");
    let mut n = Command::new(&native);
    n.args(["kernel", "apply", "--commands"])
        .arg(&batch)
        .arg("--checkpoint-out")
        .arg(&cp);
    output(n, None);
    let doc: Value = serde_json::from_slice(&fs::read(&cp).unwrap()).unwrap();
    assert_eq!(doc["revision"], 4);
    assert_eq!(doc["current"].as_array().unwrap().len(), 4);
    for i in doc["current"].as_array().unwrap() {
        assert_eq!(
            doc["snapshots"][i.as_u64().unwrap() as usize]["kind"],
            "line"
        );
    }
    assert_eq!(doc["snapshots"][0]["start"], json!([2.54, 2.54, 0.]));
    let r: Value = serde_json::from_slice(&output(
        command("local-pdf-drawing", &scan, &scan_pin),
        None,
    ))
    .unwrap();
    assert!(r["lines"].as_array().unwrap().is_empty());
    assert_eq!(r["raster_or_image_count"], 1);
    let png = root.join("scan.png");
    let mut r = Command::new(cli);
    r.arg("local-pdf-render")
        .arg(&scan)
        .arg(&scan_pin)
        .arg("1")
        .arg(&cairo)
        .arg(&cp_pin)
        .arg(&png);
    let receipt: Value = serde_json::from_slice(&output(r, None)).unwrap();
    assert_eq!(receipt["image_sha256"], hash(&png));
    assert_eq!(receipt["vision_disclosure_authorized"], false);
    assert_eq!(hash(&vector), vector_pin);
    assert_eq!(hash(&scan), scan_pin);
    println!(
        "Actual local PDF MCP / native curves / scan image: {}",
        root.display()
    );
}

#[test]
#[ignore = "requires explicit local PDF carriers, curl and TOMO3D"]
fn actual_pdf_agent_invokes_mcp_and_native_lines() {
    run_pdf_agent_fixture(false);
}
#[test]
#[ignore = "actual embedded desktop PDF carrier/native selected reference lines"]
fn actual_embedded_pdf_agent_invokes_native_lines() {
    run_pdf_agent_fixture(true);
}
fn run_pdf_agent_fixture(embedded: bool) {
    use std::{
        io::{BufRead, BufReader, Read},
        net::TcpListener,
        time::Duration,
    };
    use tomoai_core::agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
    };
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let cairo = path("TOMOAI_PDF_CAIRO");
    let txt = path("TOMOAI_PDF_TEXT");
    let native = path("TOMOAI_PDF_NATIVE");
    let curl = path("TOMOAI_PDF_CURL");
    let root = std::env::temp_dir().join(format!(
        "tomoai-pdf-agent-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let source = root.join("vector.pdf");
    fs::write(&source, pdf(false)).unwrap();
    let pin = hash(&source);
    let review = tomoai_core::local_pdf_drawing::review_page(
        &source,
        &pin,
        1,
        &cairo,
        &hash(&cairo),
        &txt,
        &hash(&txt),
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for turn in 0..2 {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let mut reader = BufReader::new(&s);
            let mut len = 0;
            loop {
                let mut l = String::new();
                reader.read_line(&mut l).unwrap();
                if l == "\r\n" {
                    break;
                }
                if let Some((k, v)) = l.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap();
                    }
                }
            }
            let mut b = vec![0; len];
            reader.read_exact(&mut b).unwrap();
            let req: Value = serde_json::from_slice(&b).unwrap();
            let frame: Value =
                serde_json::from_str(req["messages"][1]["content"].as_str().unwrap()).unwrap();
            assert_eq!(frame["offers"][0]["tool"], "local_pdf_drawing");
            let decision = if turn == 0 {
                json!({"type":"call","tool":"local_pdf_drawing","arguments":{"operation":"inspect","offset":0,"limit":8}})
            } else {
                let observed = &frame["observations"][0];
                assert_eq!(observed["line_count"], 4);
                let ids = observed["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| l["id"].clone())
                    .collect::<Vec<_>>();
                json!({"type":"call","tool":"local_pdf_drawing","arguments":{"operation":"prepare_lines","line_ids":ids,"scale_denominator":frame["host_declared_scale_denominator"]}})
            };
            drop(reader);
            if req["stream"] == true {
                let chunk = json!({"object":"chat.completion.chunk","id":"pdf-fixture","model":"pdf-fixture","choices":[{"index":0,"delta":{"content":decision.to_string()},"finish_reason":"stop"}]});
                let usage = json!({"object":"chat.completion.chunk","id":"pdf-fixture","model":"pdf-fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
                let b = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",b.len(),b).unwrap();
            } else {
                let body=json!({"object":"chat.completion","id":"fixture","model":"pdf-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            }
        }
    });
    if embedded {
        use tomoai_core::{desktop_agent_embedded::*, desktop_agent_run::DesktopAgentGrant};
        let config = DesktopEmbeddedConfig {
            native: native.clone(),
            native_sha: hash(&native),
            curl: curl.clone(),
            curl_sha: hash(&curl),
            provider: CompatibleProvider::Local { port },
            model: "pdf-fixture".into(),
            pdf: None,
            timeout_seconds: 60,
            max_task_tokens: Some(10000),
            max_output_tokens: Some(1000),
        };
        let grant = DesktopAgentGrant {
            public_text: true,
            public_research: false,
            researched_concept: false,
            isolated_draft: true,
            preview: false,
        };
        let options = DesktopAgentOptions {
            mode: DesktopAgentMode::Quick,
            source_context: None,
            attachments: vec![DesktopAttachment {
                path: source.clone(),
                sha256: pin.clone(),
                kind: DesktopAttachmentKind::PdfPage(DesktopPdfPageOptions {
                    page: 1,
                    scale: Some(100),
                    allow_derived_text: true,
                    cairo: cairo.clone(),
                    cairo_sha: hash(&cairo),
                    text: txt.clone(),
                    text_sha: hash(&txt),
                }),
            }],
            allow_image_vision: false,
        };
        let host_out = root.join("embedded");
        let mut run=EmbeddedDesktopAgentRun::start(&config,&grant,&options,&host_out,"Read my selected PDF drawing and import its four visible boundary reference lines using the supplied nominal scale.").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        let status = loop {
            let v = run.poll();
            if v["state"] != "running" {
                break v;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(30));
        };
        assert_eq!(
            status["state"], "isolated_native_draft_verified",
            "{status}"
        );
        assert_eq!(status["orchestration"], "embedded_tomoai_core");
        assert_eq!(status["geometry_kind"], "pdf_reference_lines");
        assert_eq!(status["three_dimensional_model"], false);
        assert_eq!(status["reported_tokens"], 260);
        assert_eq!(status["occurrence_count"], 4);
        assert_eq!(status["native_revision"], 7);
        assert_eq!(status["append_eligible"], true);
        assert_eq!(status["drawing_review"]["imported_line_count"], 4);
        assert_eq!(status["actual_remote_model_calls"], 0);
        assert_eq!(status["scale_verified"], false);
        assert_eq!(
            status["checkpoint_sha256"],
            hash(&host_out.join(status["checkpoint_leaf"].as_str().unwrap()))
        );
        assert_eq!(hash(&source), pin);
        std::fs::write(
            root.join("embedded-status.json"),
            serde_json::to_vec(&status).unwrap(),
        )
        .unwrap();
        server.join().unwrap();
        println!("Actual desktop embedded PDF: {}", root.display());
        return;
    }
    let cfg = CompatibleConfig::new(CompatibleProvider::Local { port }, "pdf-fixture", None, 60)
        .unwrap()
        .with_non_streaming();
    let mut host =
        CompatibleHost::new(cfg, curl.clone(), hash(&curl), true, CancelToken::default()).unwrap();
    let out = root.join("native");
    let result=host.run_local_pdf_agent("Read my selected PDF drawing and import its four visible boundary reference lines using the supplied nominal scale.",review,true,Some(100),Some((&native,&hash(&native),&out)));
    assert_eq!(
        result["state"], "isolated_native_lines_verified",
        "{result}"
    );
    assert_eq!(result["actual_remote_model_calls"], 0);
    assert_eq!(result["actual_provider_attempts"], 2);
    assert_eq!(result["total_reported_tokens"], 260);
    assert_eq!(result["native_result"]["actual_editable_line_count"], 4);
    let n = &result["native_result"];
    assert_eq!(n["append_eligible"], true, "{n}");
    assert_eq!(n["reference_lines_checkpoint"]["revision"], 4);
    assert_eq!(n["native_checkpoint"]["revision"], 7);
    assert_eq!(n["authored_reference"]["native_geometry_preserved"], true);
    assert_eq!(
        n["authored_reference"]["root_bindings"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let raw: Value =
        serde_json::from_slice(&fs::read(out.join("master.checkpoint.json")).unwrap()).unwrap();
    let authored: Value =
        serde_json::from_slice(&fs::read(out.join("authored/authored.checkpoint.json")).unwrap())
            .unwrap();
    assert_eq!(raw["snapshots"], authored["snapshots"]);
    assert_eq!(raw["current"], authored["current"]);
    assert_eq!(hash(&source), pin);
    server.join().unwrap();
    println!(
        "actual embedded-compatible PDF Agent->MCP->native: {}",
        root.display()
    );
}

#[test]
#[ignore = "requires actual pinned pdfinfo"]
fn actual_pdf_page_count_local_only() {
    let info = PathBuf::from(std::env::var_os("TOMOAI_PDF_INFO").expect("TOMOAI_PDF_INFO"));
    let root = std::env::temp_dir().join(format!(
        "tomoai-pdf-pagecount-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let one = root.join("one.pdf");
    fs::write(&one, pdf(false)).unwrap();
    let count = tomoai_core::local_pdf_drawing::inspect_pdf_page_count(
        &one,
        &hash(&one),
        &info,
        &hash(&info),
    )
    .unwrap();
    assert_eq!(count, 1);
    let objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 216] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 216] >>".to_vec(),
    ];
    let mut b = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(b.len());
        b.extend(format!("{} 0 obj\n", i + 1).as_bytes());
        b.extend(o);
        b.extend(b"\nendobj\n");
    }
    let x = b.len();
    b.extend(b"xref\n0 5\n0000000000 65535 f \n");
    for n in offsets {
        b.extend(format!("{n:010} 00000 n \n").as_bytes());
    }
    b.extend(format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n").as_bytes());
    let two = root.join("two.pdf");
    fs::write(&two, b).unwrap();
    let pin = hash(&two);
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
    c.arg("local-pdf-pages")
        .arg(&two)
        .arg(&pin)
        .arg(&info)
        .arg(hash(&info));
    let receipt: Value = serde_json::from_slice(&output(c, None)).unwrap();
    assert_eq!(receipt["page_count"], 2);
    assert_eq!(receipt["source_sha256"], pin);
    assert_eq!(receipt["provider_calls"], 0);
    assert_eq!(hash(&two), pin);
    println!("actual local PDF page counts 1,2: {}", root.display());
}

#[test]
#[ignore = "actual pinned local PDF parser and embedded scan-only admission"]
fn embedded_scan_page_stops_before_provider() {
    use tomoai_core::{
        agent_provider::compatible::CompatibleProvider, desktop_agent_embedded::*,
        desktop_agent_run::DesktopAgentGrant,
    };
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let cairo = path("TOMOAI_PDF_CAIRO");
    let txt = path("TOMOAI_PDF_TEXT");
    let native = path("TOMOAI_PDF_NATIVE");
    let curl = path("TOMOAI_PDF_CURL");
    let parent = std::env::temp_dir().join(format!(
        "tomoai-pdf-scan-embedded-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&parent).unwrap();
    let source = parent.join("scan.pdf");
    fs::write(&source, pdf(true)).unwrap();
    let pin = hash(&source);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let config = DesktopEmbeddedConfig {
        native_sha: hash(&native),
        native,
        curl_sha: hash(&curl),
        curl,
        provider: CompatibleProvider::Local {
            port: listener.local_addr().unwrap().port(),
        },
        model: "scan-fixture".into(),
        pdf: None,
        timeout_seconds: 60,
        max_task_tokens: Some(10000),
        max_output_tokens: Some(1000),
    };
    let grant = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: false,
    };
    let options = DesktopAgentOptions {
        mode: DesktopAgentMode::Quick,
        source_context: None,
        attachments: vec![DesktopAttachment {
            path: source.clone(),
            sha256: pin.clone(),
            kind: DesktopAttachmentKind::PdfPage(DesktopPdfPageOptions {
                page: 1,
                scale: Some(100),
                allow_derived_text: true,
                cairo_sha: hash(&cairo),
                cairo,
                text_sha: hash(&txt),
                text: txt,
            }),
        }],
        allow_image_vision: false,
    };
    let root = parent.join("run");
    let mut run = EmbeddedDesktopAgentRun::start(
        &config,
        &grant,
        &options,
        &root,
        "Recognize the selected scanned drawing.",
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let status = loop {
        let r = run.poll();
        if r["state"] != "running" {
            break r;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    assert_eq!(
        status["cli_reported_state"], "needs_scan_vision",
        "{status}"
    );
    assert_eq!(status["provider_boundary_attempts"], 0);
    assert_eq!(status["drawing_review"]["line_count"], 0);
    assert!(
        status["drawing_review"]["raster_or_image_count"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(!root.join("draft").exists());
    assert_eq!(hash(&source), pin);
}
